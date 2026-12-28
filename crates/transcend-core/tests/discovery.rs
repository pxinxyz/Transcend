use std::fs;
use std::path::{Path, PathBuf};
use transcend_core::{Engine, NativeEngine, search::MAX_SAFETY_MATCH_LIMIT};
use transcend_protocol::{
    FindOptions, FindRequest, FindSymbolRequest, SearchOptions, SearchRequest,
};

struct Fixture(PathBuf);

impl Fixture {
    fn new(name: &str) -> Self {
        let dir =
            Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{}-{name}", std::process::id()));
        fs::create_dir_all(dir.join(".git")).unwrap();
        Self(dir)
    }

    fn path(&self) -> Option<String> {
        Some(self.0.to_string_lossy().into_owned())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn globs_narrow_both_text_and_symbol_searches() {
    let root = Fixture::new("globs");
    fs::write(root.0.join(".gitignore"), "ignored.rs\n").unwrap();
    fs::create_dir(root.0.join("nested")).unwrap();
    for file in ["visible.rs", "ignored.rs", ".hidden.rs", "nested/inner.rs"] {
        fs::write(root.0.join(file), "pub fn marker() {}\n").unwrap();
    }
    let engine = NativeEngine::new();
    let single = Some(root.0.join("visible.rs").to_string_lossy().into_owned());
    for (path, pattern, hidden, ignored, expected) in [
        (root.path(), "*.rs", false, false, 2),
        (root.path(), "*.rs", true, false, 3),
        (root.path(), "*.rs", false, true, 3),
        (root.path(), "*.rs", true, true, 4),
        (root.path(), "nested/*.rs", false, false, 1),
        (root.path(), "!nested/", false, false, 1),
        (single.clone(), "*.py", false, false, 0),
        (single, "visible.rs", false, false, 1),
    ] {
        let text = engine
            .search(&SearchRequest {
                pattern: "marker".into(),
                path: path.clone(),
                options: Some(SearchOptions {
                    file_pattern: Some(pattern.into()),
                    include_hidden: Some(hidden),
                    respect_gitignore: Some(!ignored),
                    ..Default::default()
                }),
            })
            .unwrap();
        let symbols = engine
            .find_symbol(&FindSymbolRequest {
                name: "marker".into(),
                path,
                file_pattern: Some(pattern.into()),
                include_hidden: Some(hidden),
                include_ignored: Some(ignored),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(text.total_files, expected, "{pattern} {text:?}");
        assert_eq!(symbols.total_found, expected, "{pattern} {symbols:?}");
        assert!(
            text.files
                .iter()
                .map(|f| &f.file)
                .eq(symbols.symbols.iter().map(|s| &s.file))
        );
    }
}

#[test]
fn adjacent_and_overlapping_context_survives_line_budgets() {
    let root = Fixture::new("overlap");
    let lines = [
        "é", "hit1", "hit2", "middle", "hit3", "a", "b", "c", "d", "e", "hit4",
    ];
    fs::write(root.0.join("text.txt"), lines.join("\r\n")).unwrap();
    let engine = NativeEngine::new();
    for radius in 0..=2 {
        for limit in 1..=4 {
            let result = engine
                .search(&SearchRequest {
                    pattern: "hit".into(),
                    path: root.path(),
                    options: Some(SearchOptions {
                        context_lines: Some(radius),
                        max_per_file: Some(limit),
                        ..Default::default()
                    }),
                })
                .unwrap();
            assert_eq!(result.total_matches, 4);
            assert_eq!(result.files[0].matches.len(), limit);
            for hit in &result.files[0].matches {
                let i = hit.line_number - 1;
                assert_eq!(hit.line_text, lines[i]);
                assert_eq!(hit.context_before, &lines[i.saturating_sub(radius)..i]);
                assert_eq!(
                    hit.context_after,
                    &lines[i + 1..lines.len().min(i + 1 + radius)]
                );
            }
        }
    }
}

#[test]
fn ranked_search_matches_a_full_sort_then_clip() {
    let root = Fixture::new("rank");
    for i in 0..60 {
        let dir = root.0.join(format!("dir{}", i % 6));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{i}.txt")), "match\n".repeat(i % 9 + 1)).unwrap();
    }
    let engine = NativeEngine::new();
    let query = |max_matches, max_per_file, max_empty_clusters| {
        engine
            .search(&SearchRequest {
                pattern: "match".into(),
                path: root.path(),
                options: Some(SearchOptions {
                    max_matches: Some(max_matches),
                    max_per_file,
                    max_empty_clusters,
                    ..Default::default()
                }),
            })
            .unwrap()
    };
    let full = query(1000, None, None);
    assert_eq!(full.files.len(), 60);
    assert!(!full.truncated);
    for (budget, per_file, empty) in [
        (1, 1, None),
        (11, 3, Some(0)),
        (30, 5, Some(2)),
        (400, 3, None),
    ] {
        let clipped = query(budget, Some(per_file), empty);
        assert_eq!(clipped.total_files, full.total_files);
        assert_eq!(clipped.total_matches, full.total_matches);
        assert_eq!(clipped.directory_radar, full.directory_radar);
        let mut expected = full.files.clone();
        let mut remaining = budget;
        let mut empty_left = empty.unwrap_or(10);
        expected.retain_mut(|file| {
            file.matches.truncate(remaining.min(per_file));
            remaining -= file.matches.len();
            file.matches_truncated = file.match_count > file.matches.len();
            if file.matches.is_empty() {
                if empty_left == 0 {
                    return false;
                }
                empty_left -= 1;
            }
            true
        });
        assert_eq!(clipped.files, expected);
        assert!(clipped.truncated);
    }
}

#[test]
fn count_ceiling_holds_inside_files_and_across_workers() {
    let root = Fixture::new("ceiling");
    for i in 0..4 {
        fs::write(
            root.0.join(format!("{i}.txt")),
            "x\n".repeat(MAX_SAFETY_MATCH_LIMIT / 3),
        )
        .unwrap();
    }
    let result = NativeEngine::new()
        .search(&SearchRequest {
            path: root.path(),
            pattern: "x".into(),
            options: Some(SearchOptions {
                max_matches: Some(1),
                ..Default::default()
            }),
        })
        .unwrap();
    assert!(result.count_capped && result.truncated);
    assert_eq!(result.total_matches, MAX_SAFETY_MATCH_LIMIT);
    assert_eq!(result.directory_radar[0].match_count, result.total_matches);
    assert_eq!(
        result.files.iter().map(|f| f.match_count).sum::<usize>(),
        result.total_matches
    );
}

#[test]
fn find_prunes_excluded_directories_and_ranks_before_quotas() {
    let root = Fixture::new("find");
    for (dir, sizes) in [("a", [1, 3, 9]), ("b", [9, 8, 9]), ("vendor", [12, 13, 14])] {
        fs::create_dir(root.0.join(dir)).unwrap();
        for (i, size) in sizes.into_iter().enumerate() {
            fs::write(root.0.join(format!("{dir}/{i}.rs")), vec![b'x'; size]).unwrap();
        }
    }
    let engine = NativeEngine::new();
    let find = |max_results, max_per_dir| {
        engine.find(&FindRequest {
            path: root.path(),
            options: Some(FindOptions {
                max_results: Some(max_results),
                max_per_dir: Some(max_per_dir),
                sort_by: Some("size".into()),
                exclude: Some(vec!["vendor".into()]),
                ..Default::default()
            }),
            ..Default::default()
        })
    };
    assert!(find(0, 1).is_err());
    assert!(find(1, 0).is_err());
    let result = find(3, 2).unwrap();
    assert_eq!(result.total_count, 6);
    assert_eq!(result.extension_breakdown["rs"], 6);
    assert_eq!(result.directory_radar.len(), 2);
    assert!(
        result
            .entries
            .iter()
            .map(|e| e.path.as_str())
            .eq(["a/2.rs", "b/0.rs", "b/2.rs"])
    );
}

#[test]
fn bounded_reads_count_lines_across_blocks_and_decode_only_the_requested_range() {
    let root = Fixture::new("read");
    let file = root.0.join("log.txt");
    let mut bytes = vec![b'x'; 65535];
    bytes.extend_from_slice(b"\nsecond\r\n");
    bytes.extend_from_slice("—é\n".as_bytes());
    bytes.extend_from_slice(&vec![b'Z'; 140000]);
    bytes.extend_from_slice(b"\n\xffbad");
    fs::write(&file, bytes).unwrap();
    let engine = NativeEngine::new();
    let read = |start, end, cap| {
        let result = engine
            .read_file(&transcend_protocol::ReadFileRequest {
                path: file.to_string_lossy().into_owned(),
                start_line: Some(start),
                end_line: end,
                max_bytes: Some(cap),
                ..Default::default()
            })
            .unwrap();
        assert!(result.success);
        assert_eq!(result.total_lines, 5);
        assert!(result.content.len() <= cap);
        result
    };
    let piece = read(2, None, 11);
    assert_eq!(piece.content, "second\r\n—");
    assert_eq!(piece.end_line, 3);
    assert!(piece.truncated);
    assert_eq!(read(3, None, 2).content, "");
    assert_eq!(read(3, Some(3), 6).content, "—é\n");
    assert!(!read(3, Some(3), 6).truncated);
    assert_eq!(read(4, None, 3).content, "ZZZ");
    assert_eq!(read(5, None, 6).content, "�bad");
    assert!(read(1, None, 0).truncated);
}

#[test]
fn outline_reports_returned_kinds_characters_and_markdown_headings() {
    let engine = NativeEngine::new();
    let scan = |path: &str, content: &str, max| {
        engine
            .outline(&transcend_protocol::OutlineRequest {
                path: Some(path.to_owned()),
                content: Some(content.to_owned()),
                options: Some(transcend_protocol::OutlineOptions {
                    max_symbols: Some(max),
                    ..Default::default()
                }),
            })
            .unwrap()
    };
    let result = scan(
        "input.md",
        "# café\r\n~~~rust\r\n# example\r\n~~~\r\n## true\r\n",
        10,
    );
    assert_eq!(result.summary.total_symbols, 2);
    let heading = &result.files[0].symbols[0];
    assert_eq!(heading.span.end_col, 7);
    assert_eq!(heading.children[0].name, "true");
    let src = "/* 🧭 */ pub fn café() {} pub fn other() {}";
    let result = scan("input.rs", src, 1);
    assert!(result.truncated);
    assert_eq!(result.summary.total_symbols, 1);
    assert_eq!(result.summary.kind_breakdown.values().sum::<usize>(), 1);
    let span = &result.files[0].symbols[0].span;
    assert_eq!(span.start_col, src[..span.start_byte].chars().count() + 1);
    assert_eq!(span.end_col, src[..span.end_byte].chars().count() + 1);
}

#[tokio::test]
async fn coordinate_only_references_use_the_identifier_and_preserve_preview_order() {
    use transcend_core::lsp::{distiller::LspDistiller, protocol::path_to_uri};
    let root = Fixture::new("references");
    let file = root.0.join("a # café.zzz");
    fs::write(&file, "🧭 widget here\nother\n  widget again\n").unwrap();
    let engine = NativeEngine::new();
    let request = transcend_protocol::LspReferencesRequest {
        path: file.to_string_lossy().into_owned(),
        line: Some(1),
        character: Some(4),
        include_declaration: Some(true),
        ..Default::default()
    };
    let result = engine.lsp_references(&request).await.unwrap();
    assert_eq!(result.total_found, 2);
    assert!(
        result
            .references
            .iter()
            .all(|r| r.line_text.contains("widget"))
    );
    assert!(
        engine
            .lsp_references(&transcend_protocol::LspReferencesRequest {
                character: Some(1),
                ..request
            })
            .await
            .is_err()
    );
    let items: Vec<_> = [2, 0, 2]
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "uri":path_to_uri(&file), "range":{"start":{"line":row,"character":0}}
            })
        })
        .collect();
    let (refs, _, _) =
        LspDistiller::distill_references(&serde_json::Value::Array(items), &root.0, 3);
    assert_eq!(
        refs.iter()
            .map(|r| r.line_text.as_str())
            .collect::<Vec<_>>(),
        ["widget again", "🧭 widget here", "widget again"]
    );
}

#[test]
fn dense_short_search_matches_regex_including_binary_cutoff() {
    let root = Fixture::new("counts");
    let file = root.0.join("dense.txt");
    let engine = NativeEngine::new();
    let search = |pattern: &str| {
        engine
            .search(&SearchRequest {
                pattern: pattern.to_owned(),
                path: Some(file.to_string_lossy().into_owned()),
                options: Some(SearchOptions {
                    max_matches: Some(2),
                    ..Default::default()
                }),
            })
            .unwrap()
    };
    let data = b"fn fn\nnone\r\nFN\n".repeat(20000);
    for cut in [None, Some(120000), Some(65537), Some(159999)] {
        let mut input = data.clone();
        if let Some(index) = cut {
            input[index] = 0;
        }
        fs::write(&file, input).unwrap();
        assert_eq!(
            serde_json::to_value(search("fn")).unwrap(),
            serde_json::to_value(search("(?:fn)")).unwrap()
        );
    }
}

#[test]
fn outline_extracts_top_level_dart_and_cpp_docs() {
    let engine = NativeEngine::new();
    for (path, content) in [
        ("input.dart", "/// summary\r\nint demo() => 42;\r\n"),
        ("input.dart", "/// summary\nint get demo => 42;\n"),
        ("input.cpp", "/// summary\r\nint demo() { return 42; }\r\n"),
    ] {
        let response = engine
            .outline(&transcend_protocol::OutlineRequest {
                path: Some(path.to_owned()),
                content: Some(content.to_owned()),
                options: None,
            })
            .unwrap();
        let sym = &response.files[0].symbols[0];
        assert_eq!(sym.name, "demo");
        assert_eq!(sym.doc_comment.as_deref(), Some("summary"));
        assert_eq!(sym.span.start_line, 2);
    }
}
