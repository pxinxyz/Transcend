//! In-process file discovery engine powered by ignore traversal.
//!
//! Fast, parallel filesystem traversal respecting `.gitignore`, with glob and name
//! pattern matching, file-type filtering, depth bounding, directory diversity quotas,
//! recency/size sorting, metadata extraction, dynamic exclusions, and extension censuses.

use chrono::{DateTime, SecondsFormat, Utc};
use globset::{GlobBuilder, GlobMatcher, GlobSet, GlobSetBuilder};
use ignore::WalkState;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;
use transcend_protocol::{DirectoryRadar, FindOptions, FindRequest, FindResponse, PathEntry};

use crate::traversal::{parent_directory, relative_path, walker};
use crate::{CoreError, CoreResult};

/// Default maximum number of paths to collect before truncation.
pub const DEFAULT_MAX_FIND_RESULTS: usize = 100;

/// Safety cutoff for total match aggregation.
pub const MAX_SAFETY_FIND_LIMIT: usize = 500_000;

/// In-process file discovery scanner.
pub struct FindScanner;

impl FindScanner {
    /// Execute file discovery traversal against the filesystem.
    pub fn scan(req: &FindRequest) -> CoreResult<FindResponse> {
        let root_str = req.path.as_deref().unwrap_or(".");
        let root_path = Path::new(root_str);

        if !root_path.exists() {
            return Err(CoreError::General(format!(
                "Search path does not exist: {}",
                root_path.display()
            )));
        }

        let default_options = FindOptions::default();
        let opts = req.options.as_ref().unwrap_or(&default_options);

        if opts.max_results == Some(0) || opts.max_per_dir == Some(0) {
            return Err(CoreError::InvalidInput(
                "max_results and max_per_dir must be at least 1 when provided".into(),
            ));
        }
        let max_results = opts.max_results.unwrap_or(DEFAULT_MAX_FIND_RESULTS);
        let case_sensitive = opts.case_sensitive.unwrap_or(false);
        let file_type_filter = opts.file_type.as_deref().unwrap_or("file");
        let extension_filter = opts
            .extension
            .as_deref()
            .map(|e| e.trim_start_matches('.').to_lowercase());

        // 1. Prepare positive pattern matcher if provided
        let pattern_matcher: Option<PatternFilter> = match &req.pattern {
            Some(pat) if !pat.is_empty() && pat != "*" => {
                let case_insensitive = !case_sensitive;
                if pat.contains('*') || pat.contains('?') || pat.contains('[') {
                    match GlobBuilder::new(pat)
                        .case_insensitive(case_insensitive)
                        .literal_separator(false)
                        .build()
                    {
                        Ok(glob) => Some(PatternFilter::Glob(glob.compile_matcher())),
                        Err(_) => {
                            if case_sensitive {
                                Some(PatternFilter::ExactSubstring(pat.clone()))
                            } else {
                                Some(PatternFilter::CaseInsensitiveSubstring(pat.to_lowercase()))
                            }
                        }
                    }
                } else if case_sensitive {
                    Some(PatternFilter::ExactSubstring(pat.clone()))
                } else {
                    Some(PatternFilter::CaseInsensitiveSubstring(pat.to_lowercase()))
                }
            }
            _ => None,
        };

        // 2. Prepare dynamic exclude matcher if provided
        let exclude_matcher: Option<GlobSet> = if let Some(excludes) = &opts.exclude {
            if !excludes.is_empty() {
                let mut builder = GlobSetBuilder::new();
                for pattern in excludes {
                    let glob = GlobBuilder::new(pattern)
                        .case_insensitive(true)
                        .literal_separator(false)
                        .build()
                        .map_err(|e| CoreError::InvalidPattern(e.to_string()))?;
                    builder.add(glob);
                }
                Some(
                    builder
                        .build()
                        .map_err(|e| CoreError::InvalidPattern(e.to_string()))?,
                )
            } else {
                None
            }
        } else {
            None
        };

        // 3. Build file walker
        let include_hidden = opts.include_hidden.unwrap_or(false);
        let respect_gitignore = opts.respect_gitignore.unwrap_or(true);
        let mut walk_builder = walker(root_path, include_hidden, respect_gitignore);
        walk_builder.max_depth(opts.max_depth);
        let total_count = AtomicUsize::new(0);
        let collected = Mutex::new(Discovery::default());
        walk_builder.build_parallel().run(|| {
            let total_count = &total_count;
            let collected = &collected;
            let pattern_matcher = pattern_matcher.as_ref();
            let exclude_matcher = exclude_matcher.as_ref();
            let extension_filter = extension_filter.as_ref();

            Box::new(move |entry_result| {
                if total_count.load(Ordering::Relaxed) >= MAX_SAFETY_FIND_LIMIT {
                    return WalkState::Quit;
                }

                let entry = match entry_result {
                    Ok(ent) => ent,
                    Err(err) => {
                        tracing::debug!(error = %err, "Error reading directory entry");
                        return WalkState::Continue;
                    }
                };

                // Skip root directory itself (depth 0)
                if entry.depth() == 0 {
                    return WalkState::Continue;
                }

                let file_type = entry.file_type();
                let is_dir = file_type.map(|ft| ft.is_dir()).unwrap_or(false);
                let is_file = file_type.map(|ft| ft.is_file()).unwrap_or(false);

                let path = entry.path();
                let file_name = entry.file_name().to_string_lossy();
                let relative_path = relative_path(root_path, path);
                if let Some(matcher) = exclude_matcher
                    && (matcher.is_match(&relative_path) || matcher.is_match(&*file_name))
                {
                    return WalkState::Skip;
                }

                // File type filter
                match file_type_filter {
                    "dir" | "directory" => {
                        if !is_dir {
                            return WalkState::Continue;
                        }
                    }
                    "any" => {
                        if !is_file && !is_dir {
                            return WalkState::Continue;
                        }
                    }
                    _ => {
                        // Default: "file"
                        if !is_file {
                            return WalkState::Continue;
                        }
                    }
                }

                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_lowercase())
                    .unwrap_or_default();

                // Extension filter check
                if let Some(ext_filter) = extension_filter
                    && &ext != ext_filter
                {
                    return WalkState::Continue;
                }

                // Positive pattern filter check
                if let Some(matcher) = pattern_matcher {
                    let matched = match matcher {
                        PatternFilter::Glob(g) => {
                            g.is_match(&*file_name) || g.is_match(&*relative_path)
                        }
                        PatternFilter::ExactSubstring(sub) => {
                            file_name.contains(sub) || relative_path.contains(sub)
                        }
                        PatternFilter::CaseInsensitiveSubstring(sub) => {
                            file_name.to_lowercase().contains(sub)
                                || relative_path.to_lowercase().contains(sub)
                        }
                    };
                    if !matched {
                        return WalkState::Continue;
                    }
                }

                if total_count.fetch_add(1, Ordering::Relaxed) >= MAX_SAFETY_FIND_LIMIT {
                    return WalkState::Quit;
                }

                // Extract metadata: size and modification time
                let metadata = entry.metadata().ok();
                let size_bytes = if is_file {
                    metadata.as_ref().map(|m| m.len()).unwrap_or(0)
                } else {
                    0
                };
                let modified_system = metadata.and_then(|m| m.modified().ok());
                let raw = RawPathEntry {
                    path: relative_path,
                    size_bytes,
                    modified_system,
                };
                let mut results = collected.lock().unwrap();
                if is_file && !ext.is_empty() {
                    *results.extensions.entry(ext).or_default() += 1;
                }
                results
                    .directories
                    .entry(parent_directory(&raw.path).to_owned())
                    .or_default()
                    .push(raw);
                WalkState::Continue
            })
        });

        let total = total_count.into_inner().min(MAX_SAFETY_FIND_LIMIT);
        let results = collected.into_inner().unwrap();
        let rank = |a: &RawPathEntry, b: &RawPathEntry| {
            match opts.sort_by.as_deref() {
                Some("modified") => b.modified_system.cmp(&a.modified_system),
                Some("size") => b.size_bytes.cmp(&a.size_bytes),
                _ => std::cmp::Ordering::Equal,
            }
            .then_with(|| a.path.cmp(&b.path))
        };
        let keep_best = |entries: &mut Vec<RawPathEntry>, limit: usize| {
            if entries.len() > limit {
                entries.select_nth_unstable_by(limit, rank);
                entries.truncate(limit);
            }
        };

        let mut candidates = Vec::new();
        let mut directory_radar = Vec::with_capacity(results.directories.len());
        let per_dir = opts.max_per_dir.unwrap_or(max_results).min(max_results);
        for (directory, mut items) in results.directories {
            directory_radar.push(DirectoryRadar {
                directory,
                file_count: items.len(),
                match_count: items.len(),
            });
            keep_best(&mut items, per_dir);
            candidates.append(&mut items);
        }
        keep_best(&mut candidates, max_results);
        candidates.sort_unstable_by(rank);
        let entries: Vec<_> = candidates
            .into_iter()
            .map(|item| PathEntry {
                path: item.path,
                size_bytes: item.size_bytes,
                modified: item
                    .modified_system
                    .map(|st| DateTime::<Utc>::from(st).to_rfc3339_opts(SecondsFormat::Secs, true)),
            })
            .collect();
        let truncated = entries.len() < total || total == MAX_SAFETY_FIND_LIMIT;
        directory_radar.sort_by(|a, b| {
            b.match_count
                .cmp(&a.match_count)
                .then_with(|| a.directory.cmp(&b.directory))
        });

        Ok(FindResponse {
            total_count: total,
            entries,
            directory_radar,
            extension_breakdown: results.extensions,
            truncated,
        })
    }
}

/// Pattern matching strategy for filenames and paths.
#[derive(Clone)]
enum PatternFilter {
    Glob(GlobMatcher),
    ExactSubstring(String),
    CaseInsensitiveSubstring(String),
}

#[derive(Default)]
struct Discovery {
    directories: HashMap<String, Vec<RawPathEntry>>,
    extensions: BTreeMap<String, usize>,
}

struct RawPathEntry {
    path: String,
    size_bytes: u64,
    modified_system: Option<SystemTime>,
}
