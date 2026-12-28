//! In-process code search engine powered by ripgrep primitives.
//!
//! Provides fast, parallel recursive code search respecting `.gitignore`,
//! with NUL-byte binary detection, lossy UTF-8 decoding, atomic match budgeting,
//! cross-file diversity sampling, context-line harvesting, and directory radar clustering.

use grep_regex::RegexMatcherBuilder;
use grep_searcher::{BinaryDetection, SearcherBuilder, Sink, SinkContext, SinkMatch};
use ignore::WalkState;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use transcend_protocol::{
    DirectoryRadar, FileCluster, SearchMatch, SearchOptions, SearchRequest, SearchResponse,
};

use crate::traversal::{FileFilter, parent_directory, relative_path, walker};
use crate::{CoreError, CoreResult};

#[cfg(target_arch = "x86_64")]
mod short;

/// Default maximum number of line matches to collect before truncation.
pub const DEFAULT_MAX_MATCHES: usize = 50;
const DEFAULT_MAX_EMPTY_CLUSTERS: usize = 10;

/// Default maximum character length of an extracted line.
pub const DEFAULT_MAX_LINE_LENGTH: usize = 500;

/// Safety cutoff for total match aggregation to prevent unbounded memory on pathological inputs.
pub const MAX_SAFETY_MATCH_LIMIT: usize = 500_000;

/// In-process search scanner with parallel traversal and adaptive compaction.
pub struct SearchScanner;

impl SearchScanner {
    /// Execute multi-threaded search against the filesystem with adaptive budgeting.
    pub fn scan(req: &SearchRequest) -> CoreResult<SearchResponse> {
        let root_str = req.path.as_deref().unwrap_or(".");
        let root_path = Path::new(root_str);

        if !root_path.exists() {
            return Err(CoreError::General(format!(
                "Search path does not exist: {}",
                root_path.display()
            )));
        }

        let default_options = SearchOptions::default();
        let opts = req.options.as_ref().unwrap_or(&default_options);

        let mut builder = RegexMatcherBuilder::new();
        builder
            .case_insensitive(!opts.case_sensitive.unwrap_or(false))
            .multi_line(false);
        let matcher = if opts.literal.unwrap_or(false) {
            builder.fixed_strings(true).build(&req.pattern)
        } else {
            builder
                .build(&req.pattern)
                .or_else(|_| builder.fixed_strings(true).build(&req.pattern))
        }
        .map_err(|e| CoreError::InvalidPattern(e.to_string()))?;

        let filter = FileFilter::new(root_path, opts.file_pattern.as_deref())?;
        let walk = walker(
            root_path,
            opts.include_hidden.unwrap_or(false),
            opts.respect_gitignore.unwrap_or(true),
        )
        .build_parallel();

        if opts.max_matches == Some(0) {
            return Err(CoreError::InvalidInput(
                "max_matches must be at least 1; omit it to use the default of 50".to_string(),
            ));
        }
        if opts.max_per_file == Some(0) {
            return Err(CoreError::InvalidInput(
                "max_per_file must be at least 1; omit it to default to max_matches".to_string(),
            ));
        }

        let max_matches = opts.max_matches.unwrap_or(DEFAULT_MAX_MATCHES);
        let max_per_file = opts.max_per_file.unwrap_or(max_matches).min(max_matches);
        let max_line_length = opts.max_line_length.unwrap_or(DEFAULT_MAX_LINE_LENGTH);
        let context_lines = opts.context_lines.unwrap_or(0);
        if context_lines > 2 {
            return Err(CoreError::InvalidInput(
                "context_lines must be 0, 1 or 2".into(),
            ));
        }

        let total_matches = AtomicUsize::new(0);
        #[cfg(target_arch = "x86_64")]
        let short = short::Plan::select(&req.pattern, opts);
        let results = Mutex::new(RankedResults {
            max_matches,
            max_empty: opts
                .max_empty_clusters
                .unwrap_or(DEFAULT_MAX_EMPTY_CLUSTERS),
            ..Default::default()
        });
        walk.run(|| {
            let matcher = &matcher;
            let filter = &filter;
            let total_matches = &total_matches;
            let results = &results;
            #[cfg(target_arch = "x86_64")]
            let mut scratch = Vec::new();
            let mut searcher = SearcherBuilder::new()
                .binary_detection(BinaryDetection::quit(0x00))
                .bom_sniffing(true)
                .line_number(true)
                .before_context(context_lines)
                .after_context(context_lines)
                .build();

            Box::new(move |entry_result| {
                if total_matches.load(Ordering::Relaxed) >= MAX_SAFETY_MATCH_LIMIT {
                    return WalkState::Quit;
                }
                let entry = match entry_result {
                    Ok(ent) => ent,
                    Err(err) => {
                        tracing::debug!(error = %err, "Error reading directory entry");
                        return WalkState::Continue;
                    }
                };
                if filter.excludes(&entry) {
                    return WalkState::Skip;
                }
                if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                    return WalkState::Continue;
                }

                let path = entry.path();
                let mut collector = ThreadMatchCollector {
                    max_per_file,
                    max_line_length,
                    context_lines,
                    total_matches,
                    matches: Vec::new(),
                    count: 0,
                    before: VecDeque::new(),
                    #[cfg(target_arch = "x86_64")]
                    bulk_offset: None,
                };
                #[cfg(target_arch = "x86_64")]
                let search = if let Some(plan) = short
                    && entry.metadata().is_ok_and(|m| m.len() >= 128 * 1024)
                {
                    plan.search(&mut searcher, matcher, path, &mut collector, &mut scratch)
                } else {
                    searcher.search_path(matcher, path, &mut collector)
                };
                #[cfg(not(target_arch = "x86_64"))]
                let search = searcher.search_path(matcher, path, &mut collector);
                if let Err(err) = search {
                    tracing::debug!(path = %path.display(), error = %err, "Search failed for path");
                }
                if collector.count > 0 {
                    let file = relative_path(root_path, path);
                    results
                        .lock()
                        .unwrap()
                        .insert(file, collector.count, collector.matches);
                }
                WalkState::Continue
            })
        });

        Ok(results
            .into_inner()
            .unwrap()
            .finish(total_matches.into_inner().min(MAX_SAFETY_MATCH_LIMIT)))
    }
}

#[derive(Eq, PartialEq, Ord, PartialOrd)]
struct FileRank {
    count: Reverse<usize>,
    path: String,
    ordinal: usize,
}

#[derive(Default)]
struct RankedResults {
    max_matches: usize,
    max_empty: usize,
    retained: usize,
    total_files: usize,
    with_text: BTreeMap<FileRank, Vec<SearchMatch>>,
    empty: BTreeSet<FileRank>,
    directories: HashMap<String, (usize, usize)>,
}

impl RankedResults {
    fn insert(&mut self, path: String, count: usize, matches: Vec<SearchMatch>) {
        let directory = parent_directory(&path);
        let stats = self.directories.entry(directory.to_owned()).or_default();
        stats.0 += 1;
        stats.1 += count;
        self.total_files += 1;
        let rank = FileRank {
            count: Reverse(count),
            path,
            ordinal: self.total_files,
        };
        self.retained += matches.len();
        self.with_text.insert(rank, matches);

        while self.retained > self.max_matches {
            let mut tail = self.with_text.last_entry().unwrap();
            let excess = self.retained - self.max_matches;
            let len = tail.get().len();
            if len > excess {
                tail.get_mut().truncate(len - excess);
                self.retained -= excess;
            } else {
                self.retained -= len;
                let (rank, _) = tail.remove_entry();
                if self.max_empty != 0 {
                    self.empty.insert(rank);
                    if self.empty.len() > self.max_empty {
                        self.empty.pop_last();
                    }
                }
            }
        }
    }

    fn finish(self, total: usize) -> SearchResponse {
        let files = self
            .with_text
            .into_iter()
            .chain(self.empty.into_iter().map(|rank| (rank, Vec::new())))
            .map(|(rank, matches)| FileCluster {
                file: rank.path,
                match_count: rank.count.0,
                matches_truncated: matches.len() < rank.count.0,
                matches,
            })
            .collect();
        let mut directory_radar: Vec<_> = self
            .directories
            .into_iter()
            .map(|(directory, (file_count, match_count))| DirectoryRadar {
                directory,
                file_count,
                match_count,
            })
            .collect();
        directory_radar.sort_unstable_by(|a, b| {
            b.match_count
                .cmp(&a.match_count)
                .then_with(|| a.directory.cmp(&b.directory))
        });
        SearchResponse {
            total_matches: total,
            total_files: self.total_files,
            files,
            directory_radar,
            truncated: self.retained < total,
            count_capped: total >= MAX_SAFETY_MATCH_LIMIT,
        }
    }
}

/// Lossy line decoder with Unicode-safe character truncation.
fn format_line(raw_bytes: &[u8], max_len: usize) -> String {
    let lossy = String::from_utf8_lossy(raw_bytes);
    let trimmed = lossy.trim_end_matches(['\r', '\n']);
    if trimmed.len() <= max_len {
        return trimmed.to_owned();
    }
    let char_count = trimmed.chars().count();
    if char_count > max_len {
        let truncated: String = trimmed.chars().take(max_len).collect();
        let omitted = char_count - max_len;
        format!("{}... [truncated {} chars]", truncated, omitted)
    } else {
        trimmed.to_string()
    }
}

struct ThreadMatchCollector<'a> {
    max_per_file: usize,
    max_line_length: usize,
    context_lines: usize,
    total_matches: &'a AtomicUsize,
    matches: Vec<SearchMatch>,
    count: usize,
    before: VecDeque<(usize, String)>,
    #[cfg(target_arch = "x86_64")]
    bulk_offset: Option<u64>,
}

impl ThreadMatchCollector<'_> {
    fn record(&mut self, line_number: usize, bytes: &[u8], matched: bool) {
        let keep = self.matches.len() < self.max_per_file;
        let retain_match = matched && keep;
        if self.context_lines == 0 {
            if retain_match {
                self.matches.push(SearchMatch {
                    line_number,
                    line_text: format_line(bytes, self.max_line_length),
                    context_before: Vec::new(),
                    context_after: Vec::new(),
                });
            }
            return;
        }
        if !keep
            && self
                .matches
                .last()
                .is_none_or(|m| line_number - m.line_number > self.context_lines)
        {
            return;
        }

        let line_text = format_line(bytes, self.max_line_length);
        for previous in self.matches.iter_mut().rev() {
            if line_number - previous.line_number > self.context_lines {
                break;
            }
            previous.context_after.push(line_text.clone());
        }
        if !keep {
            return;
        }
        while self
            .before
            .front()
            .is_some_and(|(n, _)| line_number - n > self.context_lines)
        {
            self.before.pop_front();
        }
        if retain_match {
            self.matches.push(SearchMatch {
                line_number,
                line_text: line_text.clone(),
                context_before: self.before.iter().map(|(_, text)| text.clone()).collect(),
                context_after: Vec::new(),
            });
        }
        self.before.push_back((line_number, line_text));
    }
}

impl Sink for ThreadMatchCollector<'_> {
    type Error = std::io::Error;

    fn matched(
        &mut self,
        _searcher: &grep_searcher::Searcher,
        mat: &SinkMatch<'_>,
    ) -> Result<bool, Self::Error> {
        let admitted = self.total_matches.fetch_add(1, Ordering::Relaxed) < MAX_SAFETY_MATCH_LIMIT;
        self.record(
            mat.line_number().unwrap_or(0) as usize,
            mat.bytes(),
            admitted,
        );
        if admitted {
            self.count += 1;
            #[cfg(target_arch = "x86_64")]
            if self.bulk_offset.is_some()
                && self.count == self.max_per_file
                && mat.bytes().ends_with(b"\n")
            {
                self.bulk_offset = Some(mat.absolute_byte_offset() + mat.bytes().len() as u64);
                return Ok(false);
            }
        }
        Ok(admitted)
    }

    fn context(
        &mut self,
        _searcher: &grep_searcher::Searcher,
        ctx: &SinkContext<'_>,
    ) -> Result<bool, Self::Error> {
        self.record(ctx.line_number().unwrap_or(0) as usize, ctx.bytes(), false);
        Ok(true)
    }
}
