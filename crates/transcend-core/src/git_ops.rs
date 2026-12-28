//! In-Process Native Git Status Inspector
//!
//! Parses `git status --porcelain=v2 --branch` into strongly typed, token-compact JSON data contracts.

use std::path::Path;
use std::process::Command;

use transcend_protocol::{GitFileEntry, GitFileStatus, GitStatusResponse};

use crate::{CoreError, CoreResult};

pub struct GitEngine;

impl GitEngine {
    /// Inspect git status for a repository at the specified directory.
    pub fn status(target_dir: &Path) -> CoreResult<GitStatusResponse> {
        let output = match Command::new("git")
            .arg("status")
            .arg("--porcelain=v2")
            .arg("--branch")
            .arg("-z")
            .current_dir(target_dir)
            .output()
        {
            Ok(out) => out,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(GitStatusResponse {
                    is_git_repo: false,
                    branch: String::new(),
                    upstream: None,
                    ahead: 0,
                    behind: 0,
                    staged: Vec::new(),
                    unstaged: Vec::new(),
                    untracked: Vec::new(),
                    conflicted: Vec::new(),
                    is_clean: true,
                });
            }
            Err(e) => {
                return Err(CoreError::General(format!(
                    "Failed to execute git command in {}: {e}",
                    target_dir.display()
                )));
            }
        };

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr.contains("not a git repository") {
                return Ok(GitStatusResponse {
                    is_git_repo: false,
                    branch: String::new(),
                    upstream: None,
                    ahead: 0,
                    behind: 0,
                    staged: Vec::new(),
                    unstaged: Vec::new(),
                    untracked: Vec::new(),
                    conflicted: Vec::new(),
                    is_clean: true,
                });
            }
            return Err(CoreError::General(format!(
                "git status failed with exit code {}: {}",
                output.status.code().unwrap_or(-1),
                stderr.trim()
            )));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        Self::parse_porcelain_v2(&stdout)
    }

    /// Parse raw `git status --porcelain=v2 --branch` output.
    pub fn parse_porcelain_v2(output: &str) -> CoreResult<GitStatusResponse> {
        let mut branch = String::new();
        let mut upstream = None;
        let mut ahead = 0;
        let mut behind = 0;
        let mut staged = Vec::new();
        let mut unstaged = Vec::new();
        let mut untracked = Vec::new();
        let mut conflicted = Vec::new();

        let nul = output.contains('\0');
        let mut records = output.split(if nul { '\0' } else { '\n' });
        while let Some(line) = records.next() {
            let line = if nul {
                line
            } else {
                line.strip_suffix('\r').unwrap_or(line)
            };
            if let Some(rest) = line.strip_prefix("# branch.") {
                if let Some(b) = rest.strip_prefix("head ") {
                    branch = b.to_string();
                } else if let Some(u) = rest.strip_prefix("upstream ") {
                    upstream = Some(u.to_string());
                } else if let Some(ab) = rest.strip_prefix("ab ") {
                    // format: +<ahead> -<behind>
                    for part in ab.split_whitespace() {
                        if let Some(a) = part.strip_prefix('+') {
                            ahead = a.parse().unwrap_or(0);
                        } else if let Some(b) = part.strip_prefix('-') {
                            behind = b.parse().unwrap_or(0);
                        }
                    }
                }
                continue;
            }

            let Some((kind, rest)) = line.split_once(' ') else {
                continue;
            };
            let (path, original_path) = match kind {
                "1" => (rest.splitn(8, ' ').nth(7), None),
                "2" => {
                    let Some(names) = rest.splitn(9, ' ').nth(8) else {
                        continue;
                    };
                    if nul {
                        (Some(names), records.next())
                    } else if let Some((path, original)) = names.split_once('\t') {
                        (Some(path), Some(original))
                    } else {
                        (Some(names), None)
                    }
                }
                "u" => {
                    if let Some(path) = rest.splitn(10, ' ').nth(9).filter(|p| !p.is_empty()) {
                        conflicted.push(path.to_owned());
                    }
                    continue;
                }
                "?" if !rest.is_empty() => {
                    untracked.push(rest.to_owned());
                    continue;
                }
                _ => continue,
            };
            let Some(path) = path.filter(|p| !p.is_empty()) else {
                continue;
            };
            for (code, entries) in rest.chars().zip([&mut staged, &mut unstaged]) {
                if let Some(status) = Self::char_to_status(code) {
                    entries.push(GitFileEntry {
                        path: path.to_owned(),
                        status,
                        original_path: original_path.map(str::to_owned),
                    });
                }
            }
        }

        let is_clean = staged.is_empty()
            && unstaged.is_empty()
            && untracked.is_empty()
            && conflicted.is_empty();

        Ok(GitStatusResponse {
            is_git_repo: true,
            branch,
            upstream,
            ahead,
            behind,
            staged,
            unstaged,
            untracked,
            conflicted,
            is_clean,
        })
    }

    fn char_to_status(c: char) -> Option<GitFileStatus> {
        match c {
            'M' => Some(GitFileStatus::Modified),
            'A' => Some(GitFileStatus::Added),
            'D' => Some(GitFileStatus::Deleted),
            'R' => Some(GitFileStatus::Renamed),
            'T' => Some(GitFileStatus::TypeChanged),
            'C' => Some(GitFileStatus::Renamed),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nul_records_preserve_whitespace_and_rename_pairs() {
        let status = GitEngine::parse_porcelain_v2(concat!(
            "# branch.head main\0",
            "1 MM N... a b c d e  spaced  file \0",
            "2 RM N... a b c d e R100 new\tfile.rs\0? old\nfile.rs\0",
            "u UU N... a b c d e f g two words.rs\0",
            "?  café \0",
        ))
        .unwrap();
        assert_eq!(status.branch, "main");
        assert_eq!(status.staged[0].path, " spaced  file ");
        assert_eq!(status.unstaged[1].path, "new\tfile.rs");
        assert_eq!(
            status.staged[1].original_path.as_deref(),
            Some("? old\nfile.rs")
        );
        assert_eq!(status.conflicted, ["two words.rs"]);
        assert_eq!(status.untracked, [" café "]);
    }
}
