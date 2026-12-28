//! AST Code Outline Module
//!
//! Provides language-agnostic semantic symbol extraction using Tree-sitter parsers.

pub mod bash;
pub mod c_cpp;
pub mod csharp;
pub mod dart;
pub mod go;
pub mod java;
pub mod kotlin;
pub mod lua;
pub mod markdown;
pub mod php;
pub mod python;
pub mod ruby;
pub mod rust;
pub mod scanner;
pub mod skeleton;
pub mod sql;
pub mod swift;
pub mod symbol_reader;
pub mod typescript;
pub mod zig;

use transcend_protocol::{OutlineOptions, SourceSpan, Symbol};
use tree_sitter::{Node, Point, Tree};

/// Trait implemented by language-specific AST adapters.
pub trait LanguageOutline: Send + Sync {
    /// Extract canonical semantic symbols from a parsed Tree-sitter syntax tree.
    fn extract(&self, tree: &Tree, source: &[u8], options: &OutlineOptions) -> Vec<Symbol>;
}

/// Convert a Tree-sitter AST node's coordinates into a 1-based `SourceSpan`.
pub fn node_span(node: &Node) -> SourceSpan {
    let start: Point = node.start_position();
    let end: Point = node.end_position();
    SourceSpan {
        start_line: start.row + 1,
        start_col: start.column + 1,
        end_line: end.row + 1,
        end_col: end.column + 1,
        start_byte: node.start_byte(),
        end_byte: node.end_byte(),
    }
}

/// Extract UTF-8 text slice corresponding to a node.
pub fn node_text<'a>(node: &Node, source: &'a [u8]) -> &'a str {
    let range = node.byte_range();
    if range.end <= source.len() {
        std::str::from_utf8(&source[range]).unwrap_or("")
    } else {
        ""
    }
}

/// Clean up whitespace in a signature string (collapse consecutive spaces, remove newlines).
pub fn clean_signature(sig: &str) -> String {
    sig.lines()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn preceding_lines(source: &[u8], offset: usize) -> impl Iterator<Item = &str> {
    let prefix = &source[..offset];
    let mut rest = prefix.strip_suffix(b"\n").unwrap_or(prefix);
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let start = memchr::memrchr(b'\n', rest).map_or(0, |i| i + 1);
        let line = &rest[start..];
        rest = &rest[..start.saturating_sub(1)];
        std::str::from_utf8(line.strip_suffix(b"\r").unwrap_or(line)).ok()
    })
}
