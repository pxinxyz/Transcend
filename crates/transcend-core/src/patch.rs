//! AST-Guarded Surgical Code Patcher
//!
//! Provides atomic, AST-validated code modifications targeting symbols, spans,
//! or literal text, preventing syntax corruption before touching disk.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use transcend_protocol::{
    BatchPatchRequest, BatchPatchResponse, PatchMode, PatchRequest, PatchResponse,
    PatchSyntaxError, ReadSymbolRequest, SourceSpan,
};
use tree_sitter::{Node, Parser};

use crate::outline::scanner::SupportedLang;
use crate::outline::symbol_reader::SymbolReader;
use crate::{CoreError, CoreResult};

static ATOMIC_PATCH_COUNTER: AtomicU64 = AtomicU64::new(0);

pub struct Patcher;

struct BatchFile {
    original: Vec<u8>,
    current: Vec<u8>,
    in_memory: bool,
    validate: bool,
    last_edit: usize,
}

impl Patcher {
    fn detect_indentation(source: &[u8], byte_pos: usize) -> String {
        let line_start = source[..byte_pos]
            .iter()
            .rposition(|&b| b == b'\n')
            .map(|idx| idx + 1)
            .unwrap_or(0);
        let mut indent = String::new();
        for &b in &source[line_start..byte_pos] {
            if b == b' ' || b == b'\t' {
                indent.push(b as char);
            } else {
                break;
            }
        }
        indent
    }

    fn indent_multiline(text: &str, target_indent: &str) -> String {
        let mut lines = Vec::new();
        for line in text.split('\n') {
            // Blank lines stay blank, and lines already carrying the target indent are
            // left alone so a replacement authored with indentation is not doubled.
            if line.trim().is_empty() || line.starts_with(target_indent) {
                lines.push(line.to_string());
            } else {
                lines.push(format!("{target_indent}{line}"));
            }
        }
        lines.join("\n")
    }

    /// Surgically modify code in-memory, returning the PatchResponse and the modified byte buffer.
    pub fn patch_bytes(
        display_path: &str,
        source: &[u8],
        req: &PatchRequest,
    ) -> CoreResult<(PatchResponse, Vec<u8>)> {
        let (mut result, edited) = Self::splice(display_path, source, req)?;
        if result.success {
            result.message = if req.dry_run == Some(true) {
                "Dry run complete. No changes written to disk."
            } else if req.content.is_some() {
                "Patch applied in memory."
            } else {
                "Patch applied successfully."
            }
            .into();
            Self::preflight(
                Path::new(&req.path),
                &edited,
                req.validate_ast.unwrap_or(true),
                &mut result,
            )?;
        }
        Ok((result, edited))
    }

    fn splice(
        display_path: &str,
        source: &[u8],
        req: &PatchRequest,
    ) -> CoreResult<(PatchResponse, Vec<u8>)> {
        let reject = |message: String| {
            Ok((
                PatchResponse {
                    file: display_path.to_owned(),
                    message,
                    ..Default::default()
                },
                source.to_vec(),
            ))
        };
        let target_span = if let Some(ref sym_name) = req.target_symbol {
            let Ok(text) = std::str::from_utf8(source) else {
                return reject("Symbol targets require UTF-8 source.".into());
            };
            let read_req = ReadSymbolRequest {
                path: Some(req.path.clone()),
                content: Some(text.to_owned()),
                symbol: sym_name.clone(),
                occurrence: req.target_occurrence,
                ..Default::default()
            };
            let sym_res = SymbolReader::read(&read_req)?;
            let Some(symbol) = sym_res.symbol.filter(|_| sym_res.found) else {
                return reject(
                    sym_res
                        .message
                        .unwrap_or_else(|| format!("Target symbol '{sym_name}' not found in file")),
                );
            };
            symbol.span
        } else if let Some(ref span) = req.target_span {
            span.clone()
        } else if let Some(ref needle) = req.target_text {
            if needle.is_empty() {
                return reject(
                    "target_text must not be empty. Use a zero-width target_span for insertion."
                        .into(),
                );
            }
            let mut found = None;
            let mut count = 0;
            let occurrence = req.target_occurrence.unwrap_or(0);
            let finder = memchr::memmem::Finder::new(needle.as_bytes());
            let mut offset = 0;
            while let Some(relative) = finder.find(&source[offset..]) {
                let index = offset + relative;
                if count == occurrence {
                    found = Some(index);
                    if req.target_occurrence.is_some() {
                        break;
                    }
                }
                count += 1;
                offset = index + 1;
            }
            let Some(start) = found else {
                if count == 0 {
                    return reject(format!("Target text needle '{needle}' not found in file"));
                }
                return reject(format!(
                    "Target occurrence {occurrence} out of range (found {count})"
                ));
            };
            if count > 1 && req.target_occurrence.is_none() {
                return reject(format!(
                    "Found {count} ambiguous occurrences of target text. Specify target_occurrence (0 to {}) to disambiguate.",
                    count - 1
                ));
            }
            Self::compute_source_span(source, start, start + needle.len())
        } else {
            return reject(
                "Must specify one of 'target_symbol', 'target_span', or 'target_text'".into(),
            );
        };

        let mode = req.mode.unwrap_or(PatchMode::Replace);

        let mut start_byte = target_span.start_byte;
        let end_byte = target_span.end_byte;

        if start_byte > end_byte || end_byte > source.len() {
            return Ok((
                PatchResponse {
                    success: false,
                    file: display_path.to_string(),
                    target_span: Some(target_span),
                    ast_valid: false,
                    ast_validated: false,
                    syntax_errors: vec![],
                    diff: None,
                    message: format!(
                        "Invalid byte range ({}..{}) for file of size {} bytes",
                        start_byte,
                        end_byte,
                        source.len()
                    ),
                },
                source.to_vec(),
            ));
        }

        if req.target_span.is_some()
            && let Ok(text) = std::str::from_utf8(source)
            && (!text.is_char_boundary(start_byte) || !text.is_char_boundary(end_byte))
        {
            return reject(format!(
                "Byte range {start_byte}..{end_byte} splits a UTF-8 character."
            ));
        }

        // Calculate splice range and text according to PatchMode
        let (splice_start, splice_end, splice_text) = match mode {
            PatchMode::Replace => {
                // Auto-heal double-indentation:
                let prefix_line_start = source[..start_byte]
                    .iter()
                    .rposition(|&b| b == b'\n')
                    .map(|idx| idx + 1)
                    .unwrap_or(0);
                let line_prefix = &source[prefix_line_start..start_byte];
                if line_prefix.iter().all(|&b| b == b' ' || b == b'\t')
                    && let Ok(indent_str) = std::str::from_utf8(line_prefix)
                    && !indent_str.is_empty()
                    && req.replacement.starts_with(indent_str)
                {
                    start_byte = prefix_line_start;
                }
                (start_byte, end_byte, req.replacement.clone())
            }
            PatchMode::InsertBefore => {
                let text = if !req.replacement.ends_with('\n') {
                    format!("{}\n", req.replacement)
                } else {
                    req.replacement.clone()
                };
                (start_byte, start_byte, text)
            }
            PatchMode::InsertAfter => {
                let text = if !req.replacement.starts_with('\n') {
                    format!("\n{}", req.replacement)
                } else {
                    req.replacement.clone()
                };
                (end_byte, end_byte, text)
            }
            PatchMode::PrependToSymbol => {
                let sym_slice = &source[start_byte..end_byte];
                let base_indent = Self::detect_indentation(source, start_byte);
                let extra_indent = if base_indent.contains('\t') {
                    "\t"
                } else {
                    "    "
                };
                let body_indent = format!("{base_indent}{extra_indent}");

                let insert_pos = if let Some(open_idx) = sym_slice.iter().position(|&b| b == b'{') {
                    let next_pos = start_byte + open_idx + 1;
                    if next_pos < source.len() && source[next_pos] == b'\n' {
                        next_pos + 1
                    } else {
                        next_pos
                    }
                } else if let Some(colon_idx) = sym_slice.iter().position(|&b| b == b':') {
                    let next_pos = start_byte + colon_idx + 1;
                    if next_pos < source.len() && source[next_pos] == b'\n' {
                        next_pos + 1
                    } else {
                        next_pos
                    }
                } else {
                    start_byte
                };

                let indented = Self::indent_multiline(&req.replacement, &body_indent);
                let text = if !indented.ends_with('\n') {
                    format!("{}\n", indented)
                } else {
                    indented
                };
                (insert_pos, insert_pos, text)
            }
            PatchMode::AppendToSymbol => {
                let sym_slice = &source[start_byte..end_byte];
                let base_indent = Self::detect_indentation(source, start_byte);
                let extra_indent = if base_indent.contains('\t') {
                    "\t"
                } else {
                    "    "
                };
                let body_indent = format!("{base_indent}{extra_indent}");

                if let Some(close_idx) = sym_slice.iter().rposition(|&b| b == b'}') {
                    let insert_pos = start_byte + close_idx;
                    let indented = Self::indent_multiline(&req.replacement, &body_indent);
                    let text = if !indented.ends_with('\n') {
                        format!("{}\n", indented)
                    } else {
                        indented
                    };
                    (insert_pos, insert_pos, text)
                } else {
                    // Non-brace language (e.g. Python): insert at end of symbol block
                    let mut insert_pos = end_byte;
                    if insert_pos > start_byte && source[insert_pos - 1] == b'\n' {
                        insert_pos -= 1;
                        if insert_pos > start_byte && source[insert_pos - 1] == b'\r' {
                            insert_pos -= 1;
                        }
                    }
                    let indented = Self::indent_multiline(&req.replacement, &body_indent);
                    let text = format!(
                        "\n{}",
                        if indented.ends_with('\n') {
                            indented
                        } else {
                            format!("{indented}\n")
                        }
                    );
                    (insert_pos, insert_pos, text)
                }
            }
        };

        // 2. In-memory splice
        let mut new_source =
            Vec::with_capacity(source.len() - (splice_end - splice_start) + splice_text.len());
        new_source.extend_from_slice(&source[..splice_start]);
        new_source.extend_from_slice(splice_text.as_bytes());
        new_source.extend_from_slice(&source[splice_end..]);

        let diff = Self::render_diff(
            display_path,
            source,
            &new_source,
            Some((splice_start, splice_end, splice_start + splice_text.len())),
        );
        Ok((
            PatchResponse {
                success: true,
                file: display_path.to_owned(),
                target_span: Some(target_span),
                ast_valid: true,
                diff,
                message: "Edit staged. AST validation applies to the final file.".into(),
                ..Default::default()
            },
            new_source,
        ))
    }

    fn preflight(
        path: &Path,
        source: &[u8],
        enabled: bool,
        result: &mut PatchResponse,
    ) -> CoreResult<()> {
        if !enabled {
            result.message.push_str(" AST validation disabled.");
            return Ok(());
        }
        let Some(lang) = SupportedLang::from_path(path) else {
            result
                .message
                .push_str(" AST validation skipped because no grammar is registered.");
            return Ok(());
        };
        let mut parser = Parser::new();
        let parse_error = |message| CoreError::ParseError {
            file: result.file.clone(),
            message,
        };
        parser
            .set_language(&lang.language())
            .map_err(|e| parse_error(e.to_string()))?;
        let tree = parser
            .parse(source, None)
            .ok_or_else(|| parse_error("AST preflight did not complete".into()))?;
        result.ast_validated = true;
        let root = tree.root_node();
        if root.has_error() || root.is_error() {
            Self::collect_syntax_errors(&root, source, &mut result.syntax_errors, 10);
            result.success = false;
            result.ast_valid = false;
            result.message =
                "AST preflight verification failed on the final file. Disk was not modified."
                    .into();
        }
        Ok(())
    }

    pub fn patch(req: &PatchRequest) -> CoreResult<PatchResponse> {
        let (display_path, source) = if let Some(ref content) = req.content {
            (req.path.clone(), content.as_bytes().to_vec())
        } else {
            let p = Path::new(&req.path);
            if !p.exists() {
                return Ok(PatchResponse {
                    success: false,
                    file: req.path.clone(),
                    target_span: None,
                    ast_valid: false,
                    ast_validated: false,
                    syntax_errors: vec![],
                    diff: None,
                    message: format!("File does not exist: {}", p.display()),
                });
            }
            let bytes = fs::read(p).map_err(|e| {
                CoreError::General(format!("Failed to read file {}: {e}", p.display()))
            })?;
            (req.path.clone(), bytes)
        };

        let (res, new_source) = Self::patch_bytes(&display_path, &source, req)?;

        // 5. Atomic Disk Write (if not dry_run and not in-memory)
        if req.dry_run != Some(true) && req.content.is_none() && res.success && res.ast_valid {
            let target_path = Path::new(&req.path);
            let parent = target_path.parent().unwrap_or_else(|| Path::new("."));
            let file_stem = target_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("patch");
            let pid = std::process::id();
            let counter = ATOMIC_PATCH_COUNTER.fetch_add(1, Ordering::Relaxed);
            let tmp_path = parent.join(format!(".{}.transcend_tmp_{}_{}", file_stem, pid, counter));

            let write_res = (|| -> std::io::Result<()> {
                let mut tmp_file = fs::File::create(&tmp_path)?;
                tmp_file.write_all(&new_source)?;
                tmp_file.sync_all()?;
                drop(tmp_file);
                fs::rename(&tmp_path, target_path)?;
                Ok(())
            })();

            if let Err(e) = write_res {
                let _ = fs::remove_file(&tmp_path);
                return Err(CoreError::General(format!(
                    "Failed to atomically write patched file {}: {e}",
                    target_path.display()
                )));
            }
        }

        Ok(res)
    }

    /// Transactionally apply multiple patches across files with AST preflight and rollback guarantees.
    pub fn batch_patch(req: &BatchPatchRequest) -> CoreResult<BatchPatchResponse> {
        if req.patches.is_empty() {
            return Ok(BatchPatchResponse {
                success: true,
                results: vec![],
                total_files_patched: 0,
                all_ast_valid: true,
                // Nothing was submitted, so nothing was parsed. Reporting a successful
                // validation here would be the same vacuous guarantee this field exists to
                // expose.
                all_ast_validated: false,
                syntax_errors: vec![],
                diff: None,
                message: "No patches provided in batch.".to_string(),
            });
        }

        let dry_run = req.dry_run.unwrap_or(false);
        let mut files = BTreeMap::new();
        let mut simulated_results = Vec::with_capacity(req.patches.len());
        let mut accumulated_syntax_errors = Vec::new();
        let mut any_failed = false;

        for (index, patch) in req.patches.iter().enumerate() {
            let path = Path::new(&patch.path);
            let file = match files.entry(path.to_path_buf()) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    let original = match &patch.content {
                        Some(content) => content.as_bytes().to_vec(),
                        None => match fs::read(path) {
                            Ok(bytes) => bytes,
                            Err(err) => {
                                any_failed = true;
                                simulated_results.push(PatchResponse {
                                    file: patch.path.clone(),
                                    message: format!(
                                        "Failed to read file {}: {err}",
                                        path.display()
                                    ),
                                    ..Default::default()
                                });
                                continue;
                            }
                        },
                    };
                    entry.insert(BatchFile {
                        current: original.clone(),
                        original,
                        in_memory: patch.content.is_some(),
                        validate: false,
                        last_edit: index,
                    })
                }
            };

            if let Some(content) = &patch.content
                && (!file.in_memory
                    || (content.as_bytes() != file.original && content.as_bytes() != file.current))
            {
                any_failed = true;
                simulated_results.push(PatchResponse {
                    file: patch.path.clone(),
                    message:
                        "Conflicting buffer for this path. Supply content on the first edit only."
                            .into(),
                    ..Default::default()
                });
                continue;
            }
            let (result, edited) = Self::splice(&patch.path, &file.current, patch)?;
            if result.success {
                file.current = edited;
                file.validate |= patch.validate_ast.unwrap_or(true);
                file.last_edit = index;
            } else {
                any_failed = true;
            }
            simulated_results.push(result);
        }

        let mut consolidated_diff = String::new();
        let mut all_validated = !any_failed;
        for (path, file) in &files {
            let result = &mut simulated_results[file.last_edit];
            if result.success {
                result.message = "Final edit staged.".into();
                Self::preflight(
                    path,
                    &file.current,
                    req.validate_ast.unwrap_or(file.validate),
                    result,
                )?;
                all_validated &= result.ast_validated;
                any_failed |= !result.success;
                accumulated_syntax_errors.extend_from_slice(&result.syntax_errors);
            }
            if let Some(diff) =
                Self::generate_file_diff(&path.to_string_lossy(), &file.original, &file.current)
            {
                if !consolidated_diff.is_empty() {
                    consolidated_diff.push('\n');
                }
                consolidated_diff.push_str(&diff);
            }
        }
        let final_diff = (!consolidated_diff.is_empty()).then_some(consolidated_diff);

        if any_failed {
            return Ok(BatchPatchResponse {
                success: false,
                results: simulated_results,
                total_files_patched: 0,
                all_ast_valid: false,
                all_ast_validated: all_validated,
                syntax_errors: accumulated_syntax_errors,
                diff: final_diff,
                message: "Batch patch aborted: one or more patches failed AST preflight validation or target resolution. No files modified on disk.".to_string(),
            });
        }

        if dry_run {
            return Ok(BatchPatchResponse {
                success: true,
                results: simulated_results,
                // A dry run writes nothing, so nothing was patched. Reporting the requested
                // file count here overstated what happened.
                total_files_patched: 0,
                all_ast_valid: true,
                all_ast_validated: all_validated,
                syntax_errors: vec![],
                diff: final_diff,
                message: "Dry run complete. No changes written to disk.".to_string(),
            });
        }

        // Phase 2: Atomic Disk Writes with Rollback Safety
        let mut written_files: Vec<std::path::PathBuf> = Vec::new();
        let mut write_error = None;

        for (target_path, file) in &files {
            // Never persist a buffer the caller supplied in memory. `PatchRequest.content`
            // means "this is my unsaved editor state", not "write this file".
            if file.in_memory {
                continue;
            }

            let parent = target_path.parent().unwrap_or_else(|| Path::new("."));
            let file_stem = target_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("batch_patch");
            let pid = std::process::id();
            let counter = ATOMIC_PATCH_COUNTER.fetch_add(1, Ordering::Relaxed);
            let tmp_path = parent.join(format!(
                ".{}.transcend_batch_tmp_{}_{}",
                file_stem, pid, counter
            ));

            let write_res = (|| -> std::io::Result<()> {
                let mut tmp_file = fs::File::create(&tmp_path)?;
                tmp_file.write_all(&file.current)?;
                tmp_file.sync_all()?;
                drop(tmp_file);
                fs::rename(&tmp_path, target_path)?;
                Ok(())
            })();

            if let Err(e) = write_res {
                let _ = fs::remove_file(&tmp_path);
                write_error = Some(format!("Failed to write {}: {e}", target_path.display()));
                break;
            }

            written_files.push(target_path.clone());
        }

        if let Some(err_msg) = write_error {
            // Rollback all previously modified files!
            for p in &written_files {
                if let Some(file) = files.get(p) {
                    let _ = fs::write(p, &file.original);
                }
            }
            return Ok(BatchPatchResponse {
                success: false,
                results: simulated_results,
                total_files_patched: 0,
                all_ast_valid: false,
                all_ast_validated: false,
                syntax_errors: vec![],
                diff: None,
                message: format!(
                    "Batch patch failed during disk write and was rolled back: {err_msg}"
                ),
            });
        }

        let in_memory_paths: Vec<_> = files
            .iter()
            .filter(|(_, file)| file.in_memory)
            .map(|(path, _)| path.display().to_string())
            .collect();
        let in_memory_note = if in_memory_paths.is_empty() {
            String::new()
        } else {
            format!(
                " {} in-memory buffer(s) were not written to disk: {}.",
                in_memory_paths.len(),
                in_memory_paths.join(", ")
            )
        };

        Ok(BatchPatchResponse {
            success: true,
            results: simulated_results,
            // Only files actually written to disk count as patched.
            total_files_patched: written_files.len(),
            all_ast_valid: true,
            all_ast_validated: all_validated,
            syntax_errors: vec![],
            diff: final_diff,
            message: format!(
                "Successfully applied batch patch across {} file(s).{in_memory_note}",
                written_files.len()
            ),
        })
    }

    /// Compute a unified diff between original bytes and modified bytes of a file.
    pub fn generate_file_diff(
        display_path: &str,
        orig_bytes: &[u8],
        new_bytes: &[u8],
    ) -> Option<String> {
        Self::render_diff(display_path, orig_bytes, new_bytes, None)
    }

    fn render_diff(
        path: &str,
        original: &[u8],
        edited: &[u8],
        splice: Option<(usize, usize, usize)>,
    ) -> Option<String> {
        if original == edited {
            return None;
        }
        let (start_byte, mut old_end, mut new_end) = splice.unwrap_or_else(|| {
            let common = original
                .iter()
                .zip(edited)
                .take_while(|(a, b)| a == b)
                .count();
            let suffix = original[common..]
                .iter()
                .rev()
                .zip(edited[common..].iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            (common, original.len() - suffix, edited.len() - suffix)
        });
        let before = &original[..start_byte];
        let changed_start = memchr::memrchr(b'\n', before).map_or(0, |i| i + 1);
        let context_start = memchr::memrchr_iter(b'\n', before)
            .nth(3)
            .map_or(0, |i| i + 1);
        let start = memchr::memchr_iter(b'\n', &original[..context_start]).count();
        let aligned = |bytes: &[u8], pos: usize| pos == 0 || bytes[pos - 1] == b'\n';
        if !aligned(original, old_end) || !aligned(edited, new_end) {
            let tail = &original[old_end..];
            let skip = memchr::memchr(b'\n', tail).map_or(tail.len(), |i| i + 1);
            old_end += skip;
            new_end += skip;
        }
        let tail = &original[old_end..];
        let after = &tail[..memchr::memchr_iter(b'\n', tail)
            .nth(2)
            .map_or(tail.len(), |i| i + 1)];
        let prior = &original[context_start..changed_start];
        let removed = &original[changed_start..old_end];
        let inserted = &edited[changed_start..new_end];
        let count = |bytes: &[u8]| {
            memchr::memchr_iter(b'\n', bytes).count()
                + usize::from(!bytes.is_empty() && !bytes.ends_with(b"\n"))
        };
        let context = count(prior) + count(after);
        let old_count = context + count(removed);
        let new_count = context + count(inserted);
        let mut diff = format!(
            "--- a/{path}\n+++ b/{path}\n@@ -{},{old_count} +{},{new_count} @@\n",
            start + usize::from(old_count > 0),
            start + usize::from(new_count > 0),
        );
        for (marker, bytes) in [(' ', prior), ('-', removed), ('+', inserted), (' ', after)] {
            for line in bytes.split_inclusive(|&byte| byte == b'\n') {
                diff.push(marker);
                diff.push_str(&String::from_utf8_lossy(line));
                if !line.ends_with(b"\n") {
                    diff.push_str("\n\\ No newline at end of file\n");
                }
            }
        }
        Some(diff)
    }

    fn collect_syntax_errors(
        node: &Node,
        source: &[u8],
        errors: &mut Vec<PatchSyntaxError>,
        max_errors: usize,
    ) {
        if errors.len() >= max_errors {
            return;
        }

        if node.is_error() {
            let start = node.start_position();
            let end_byte = node.end_byte().min(source.len());
            let start_byte = node.start_byte().min(end_byte);
            let snippet = String::from_utf8_lossy(&source[start_byte..end_byte]).to_string();
            let clean = snippet.trim();
            let token_desc = if clean.is_empty() {
                None
            } else {
                Some(clean.chars().take(40).collect())
            };

            errors.push(PatchSyntaxError {
                line: start.row + 1,
                column: start.column + 1,
                message: format!(
                    "Syntax error near '{}'",
                    token_desc.as_deref().unwrap_or("unexpected token")
                ),
                unexpected_token: token_desc,
            });
            return;
        }

        if node.is_missing() {
            let start = node.start_position();
            errors.push(PatchSyntaxError {
                line: start.row + 1,
                column: start.column + 1,
                message: format!("Missing syntax token: '{}'", node.kind()),
                unexpected_token: Some(node.kind().to_string()),
            });
            return;
        }

        if node.has_error() {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                Self::collect_syntax_errors(&child, source, errors, max_errors);
                if errors.len() >= max_errors {
                    break;
                }
            }
        }
    }

    fn compute_source_span(source: &[u8], start_byte: usize, end_byte: usize) -> SourceSpan {
        let position = |offset: usize| {
            let prefix = &source[..offset];
            let line = memchr::memchr_iter(b'\n', prefix).count() + 1;
            let tail = prefix
                .rsplit(|&byte| byte == b'\n')
                .next()
                .unwrap_or_default();
            (line, String::from_utf8_lossy(tail).chars().count() + 1)
        };
        let (start_line, start_col) = position(start_byte);
        let (end_line, end_col) = position(end_byte);
        SourceSpan {
            start_line,
            start_col,
            end_line,
            end_col,
            start_byte,
            end_byte,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use transcend_protocol::PatchRequest;

    /// A scratch directory under the build tree. `AGENTS.md` forbids tests from writing
    /// outside the build directory or depending on the process cwd.
    fn scratch_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("patch-tests")
            .join(tag);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create scratch dir");
        dir
    }

    fn in_memory_patch(path: &str, content: &str) -> PatchRequest {
        PatchRequest {
            path: path.to_string(),
            target_symbol: Some("main".to_string()),
            replacement: "fn main() { REPLACED }".to_string(),
            content: Some(content.to_string()),
            ..Default::default()
        }
    }

    fn replace(path: &str, from: &str, to: &str) -> PatchRequest {
        PatchRequest {
            path: path.into(),
            target_text: Some(from.into()),
            replacement: to.into(),
            ..Default::default()
        }
    }

    #[test]
    fn literal_spans_and_diffs_handle_utf8_and_crlf() {
        let source = "α\r\n価格 —\r\nlast";
        let req = replace("guide.md", "価格 —", "Cost 🦀");
        let (res, bytes) = Patcher::patch_bytes(&req.path, source.as_bytes(), &req).unwrap();
        assert!(res.success && res.ast_validated);
        assert_eq!(bytes, "α\r\nCost 🦀\r\nlast".as_bytes());
        let span = res.target_span.unwrap();
        assert_eq!((span.start_line, span.start_col), (2, 1));
        assert_eq!((span.end_line, span.end_col), (2, 5));
        assert_eq!(&source[span.start_byte..span.end_byte], "価格 —");
        let diff = res.diff.unwrap();
        assert!(diff.contains(" α\r\n-価格 —\r\n+Cost 🦀\r\n last"));
        assert!(diff.ends_with("\\ No newline at end of file\n"));

        let req = replace("notes.txt", "—\r\n", "");
        let (res, _) = Patcher::patch_bytes(&req.path, source.as_bytes(), &req).unwrap();
        let span = res.target_span.unwrap();
        assert_eq!((span.start_line, span.start_col), (2, 4));
        assert_eq!((span.end_line, span.end_col), (3, 1));
    }

    #[test]
    fn empty_text_and_split_utf8_spans_fail_without_writing() {
        let path = scratch_dir("bad-spans").join("sample.txt");
        fs::write(&path, "a—b").unwrap();
        let path = path.to_str().unwrap();
        let res = Patcher::patch(&replace(path, "", "x")).unwrap();
        assert!(!res.success && res.message.contains("target_text"));
        for (start, end) in [(1, 2), (2, 4), (3, 3)] {
            let res = Patcher::patch(&PatchRequest {
                path: path.into(),
                target_span: Some(Patcher::compute_source_span("a—b".as_bytes(), start, end)),
                replacement: "other".into(),
                ..Default::default()
            })
            .unwrap();
            assert!(!res.success && res.message.contains("UTF-8"));
        }
        assert_eq!(fs::read_to_string(path).unwrap(), "a—b");
    }

    #[test]
    fn repeated_unicode_targets_keep_overlapping_occurrences() {
        let source = "———".as_bytes();
        let mut req = replace("notes.txt", "——", "é");
        let (res, _) = Patcher::patch_bytes(&req.path, source, &req).unwrap();
        assert!(!res.success && res.message.contains("2 ambiguous"));
        req.target_occurrence = Some(1);
        let (res, bytes) = Patcher::patch_bytes(&req.path, source, &req).unwrap();
        assert!(res.success);
        assert_eq!(bytes, "—é".as_bytes());
        req.target_occurrence = Some(2);
        let (res, _) = Patcher::patch_bytes(&req.path, source, &req).unwrap();
        assert!(!res.success && res.message.contains("out of range"));
    }

    #[test]
    fn batch_validates_completed_conditionals_and_reports_unparsed_files() {
        let dir = scratch_dir("conditional");
        let code = dir.join("flags.c");
        let markdown = dir.join("guide.md");
        let config = dir.join("config.yaml");
        fs::write(&code, "int a = 1;\nint b = 2;\n").unwrap();
        fs::write(&markdown, "# Options\n\nBefore —\n").unwrap();
        fs::write(&config, "label: Before —\n").unwrap();
        let mut batch = BatchPatchRequest {
            patches: vec![
                replace(
                    code.to_str().unwrap(),
                    "int a = 1;",
                    "#if FLAG\nint a = 1;\n#else",
                ),
                replace(markdown.to_str().unwrap(), "Before —", "After —"),
                replace(config.to_str().unwrap(), "Before —", "After —"),
                replace(code.to_str().unwrap(), "int b = 2;", "int a = 2;\n#endif"),
            ],
            ..Default::default()
        };
        let res = Patcher::batch_patch(&batch).unwrap();
        assert!(res.success && res.all_ast_valid, "{res:?}");
        assert!(!res.all_ast_validated);
        assert_eq!(res.total_files_patched, 3);
        assert!(!res.results[0].ast_validated);
        assert!(res.results[1].ast_validated);
        assert!(!res.results[2].ast_validated && res.results[2].message.contains("no grammar"));
        assert!(res.results[3].ast_validated);
        assert_eq!(
            fs::read_to_string(&code).unwrap(),
            "#if FLAG\nint a = 1;\n#else\nint a = 2;\n#endif\n"
        );
        assert_eq!(
            fs::read_to_string(&markdown).unwrap(),
            "# Options\n\nAfter —\n"
        );
        assert_eq!(fs::read_to_string(&config).unwrap(), "label: After —\n");

        batch.patches = vec![
            replace(config.to_str().unwrap(), "After", "Uncommitted"),
            replace(code.to_str().unwrap(), "FLAG", "OTHER"),
            replace(code.to_str().unwrap(), "#endif", ""),
        ];
        let failed = Patcher::batch_patch(&batch).unwrap();
        assert!(!failed.success && !failed.syntax_errors.is_empty());
        assert_eq!(failed.total_files_patched, 0);
        assert!(failed.diff.unwrap().contains("-#endif"));
        assert_eq!(fs::read_to_string(&config).unwrap(), "label: After —\n");
        assert_eq!(
            fs::read_to_string(&code).unwrap(),
            "#if FLAG\nint a = 1;\n#else\nint a = 2;\n#endif\n"
        );
    }

    #[test]
    fn validation_override_is_scoped_to_the_requested_file() {
        let mut batch = BatchPatchRequest {
            patches: vec![
                PatchRequest {
                    content: Some("title".into()),
                    validate_ast: Some(false),
                    ..replace("guide.md", "title", "heading")
                },
                PatchRequest {
                    content: Some("fn f() {}".into()),
                    ..replace("code.rs", "f()", "g()")
                },
            ],
            ..Default::default()
        };
        let res = Patcher::batch_patch(&batch).unwrap();
        assert!(res.success && !res.all_ast_validated);
        assert!(!res.results[0].ast_validated && res.results[1].ast_validated);
        batch.validate_ast = Some(true);
        let res = Patcher::batch_patch(&batch).unwrap();
        assert!(res.success && res.all_ast_validated);
        batch.validate_ast = Some(false);
        let res = Patcher::batch_patch(&batch).unwrap();
        assert!(res.success && res.results.iter().all(|r| !r.ast_validated));
    }

    #[test]
    fn later_buffer_cannot_redirect_an_on_disk_batch() {
        let path = scratch_dir("mixed-source").join("source.txt");
        fs::write(&path, "on disk").unwrap();
        let path = path.to_str().unwrap();
        let res = Patcher::batch_patch(&BatchPatchRequest {
            patches: vec![
                replace(path, "on disk", "next"),
                PatchRequest {
                    content: Some("unsaved next".into()),
                    ..replace(path, "next", "edited")
                },
            ],
            ..Default::default()
        })
        .unwrap();
        assert!(!res.success && res.results[1].message.contains("Conflicting buffer"));
        assert_eq!(fs::read_to_string(path).unwrap(), "on disk");
    }

    /// Regression: `batch_patch` used to write a caller-supplied in-memory buffer to disk
    /// while each inner result reported "No changes written to disk". `PatchRequest.content`
    /// means "this is unsaved editor state", so the batch path must not persist it -- and
    /// must not create a file that did not previously exist.
    #[test]
    fn batch_patch_does_not_write_in_memory_content_to_disk() {
        let dir = scratch_dir("batch-inmemory");
        let path = dir.join("unsaved.rs");
        assert!(!path.exists(), "fixture must start absent");

        let batch = BatchPatchRequest {
            patches: vec![in_memory_patch(
                &path.to_string_lossy(),
                "fn main() { ORIGINAL_IN_MEMORY }",
            )],
            ..Default::default()
        };

        let res = Patcher::batch_patch(&batch).expect("batch_patch should succeed");
        assert!(res.success, "patch itself should validate: {}", res.message);

        assert!(
            !path.exists(),
            "in-memory content was written to disk at {} -- it must not be",
            path.display()
        );
        assert_eq!(
            res.total_files_patched, 0,
            "nothing was written, so nothing was patched"
        );
        assert!(
            res.message.contains("not written to disk"),
            "response must disclose that the buffer was not persisted: {}",
            res.message
        );
    }

    /// The same content supplied WITHOUT `content` should still be written normally, so the
    /// guard above does not disable real batch patching.
    #[test]
    fn batch_patch_still_writes_when_content_is_absent() {
        let dir = scratch_dir("batch-ondisk");
        let path = dir.join("on_disk.rs");
        std::fs::write(&path, "fn main() { ORIGINAL_ON_DISK }").expect("seed fixture");

        let batch = BatchPatchRequest {
            patches: vec![PatchRequest {
                path: path.to_string_lossy().to_string(),
                target_symbol: Some("main".to_string()),
                replacement: "fn main() { REPLACED }".to_string(),
                content: None,
                ..Default::default()
            }],
            ..Default::default()
        };

        let res = Patcher::batch_patch(&batch).expect("batch_patch should succeed");
        assert!(res.success, "{}", res.message);
        assert_eq!(res.total_files_patched, 1);
        let written = std::fs::read_to_string(&path).expect("read back");
        assert!(
            written.contains("REPLACED"),
            "on-disk source should have been patched, got: {written}"
        );
    }

    /// A skipped AST preflight must not be reported as a performed one.
    ///
    /// Validation needs both `validate_ast` and a registered grammar, so for `.json` (and
    /// `.toml`, `.txt`, ...) nothing is parsed. `ast_valid` is then true because no errors were
    /// *found*, not because the syntax was verified, and `syntax_errors` is empty either way --
    /// so `ast_validated` is the only thing that distinguishes the two. Before it existed, a
    /// caller gating a follow-up on `ast_valid` received a guarantee that was never
    /// established: a syntax-breaking edit to a `.json` file reported `ast_valid: true`.
    #[test]
    fn ast_preflight_that_did_not_run_is_reported_as_unvalidated() {
        let dir = scratch_dir("no-grammar");
        let path = dir.join("data.json");
        std::fs::write(&path, "{\"a\":1}").expect("seed fixture");

        let res = Patcher::patch(&PatchRequest {
            path: path.to_string_lossy().to_string(),
            target_text: Some("1".to_string()),
            replacement: "(((((".to_string(),
            validate_ast: Some(true),
            dry_run: Some(true),
            ..Default::default()
        })
        .expect("patch should succeed");

        assert!(res.success, "{}", res.message);
        assert!(
            !res.ast_validated,
            "no grammar exists for .json, so no parse happened and ast_validated must be false"
        );
        assert!(
            res.ast_valid,
            "ast_valid stays true because nothing was found -- which is exactly why \
             ast_validated has to be read alongside it"
        );
        assert!(res.syntax_errors.is_empty());

        // The positive case: a Rust file IS parsed, so the guarantee is real.
        let rust_path = dir.join("real.rs");
        std::fs::write(&rust_path, "pub fn alpha() -> u32 { 1 }\n").expect("seed fixture");
        let ok = Patcher::patch(&PatchRequest {
            path: rust_path.to_string_lossy().to_string(),
            target_symbol: Some("alpha".to_string()),
            replacement: "pub fn alpha() -> u32 { 2 }".to_string(),
            validate_ast: Some(true),
            dry_run: Some(true),
            ..Default::default()
        })
        .expect("patch should succeed");
        assert!(ok.success, "{}", ok.message);
        assert!(
            ok.ast_validated,
            "a Rust file has a grammar, so the preflight ran"
        );
        assert!(ok.ast_valid, "and it found no errors");

        // Validation switched off explicitly: no parse, no guarantee.
        let off = Patcher::patch(&PatchRequest {
            path: rust_path.to_string_lossy().to_string(),
            target_symbol: Some("alpha".to_string()),
            replacement: "pub fn alpha() -> u32 { 3 }".to_string(),
            validate_ast: Some(false),
            dry_run: Some(true),
            ..Default::default()
        })
        .expect("patch should succeed");
        assert!(
            !off.ast_validated,
            "validate_ast: false means no parse, even for a supported language"
        );
    }

    /// A dry run writes nothing, so it must not claim files were patched.
    #[test]
    fn batch_patch_dry_run_reports_zero_files_patched() {
        let dir = scratch_dir("batch-dryrun");
        let path = dir.join("dry.rs");
        std::fs::write(&path, "fn main() { ORIGINAL }").expect("seed fixture");

        let batch = BatchPatchRequest {
            patches: vec![PatchRequest {
                path: path.to_string_lossy().to_string(),
                target_symbol: Some("main".to_string()),
                replacement: "fn main() { DRY }".to_string(),
                content: None,
                ..Default::default()
            }],
            dry_run: Some(true),
            ..Default::default()
        };

        let res = Patcher::batch_patch(&batch).expect("dry run should succeed");
        assert!(res.success, "{}", res.message);
        assert_eq!(res.total_files_patched, 0, "a dry run patches nothing");
        let after = std::fs::read_to_string(&path).expect("read back");
        assert!(
            after.contains("ORIGINAL"),
            "dry run must not modify the file, got: {after}"
        );
    }
}
