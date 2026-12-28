//! Terminal Projection & Normalization Engine
//!
//! Transforms raw, noisy terminal byte streams into token-compact, normalized text
//! suitable for LLM context consumption:
//! - Strips ANSI escape sequences and cursor movement controls.
//! - Folds carriage return (`\r`) progress bars into their final visual state.
//! - Enforces byte budgets with safe UTF-8 head/tail slicing.

/// Normalizes terminal output bytes into clean, token-efficient text.
pub struct TerminalProjection;

impl TerminalProjection {
    /// Full normalization pipeline: ANSI strip -> \r line folding -> UTF-8 validation -> head/tail slicing.
    pub fn project(raw_bytes: &[u8], max_bytes: usize) -> (String, bool) {
        if raw_bytes.is_empty() {
            return (String::new(), false);
        }

        // 1. Strip ANSI escape sequences
        let clean_bytes = strip_ansi_escapes::strip(raw_bytes);
        let raw_text = String::from_utf8_lossy(&clean_bytes);

        // 2. Fold carriage returns (\r)
        let folded = Self::fold_carriage_returns(&raw_text);

        // 3. Apply byte budget with head/tail slicing if needed
        if folded.len() <= max_bytes {
            (folded, false)
        } else {
            Self::slice_head_tail(&folded, max_bytes)
        }
    }

    /// Folds lines with carriage returns (`\r`) to emulate terminal terminal-line overwrites.
    /// Emulates cursor rewinds where text after `\r` overwrites previous text on the line.
    pub fn fold_carriage_returns(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut line = Vec::new();
        for (i, raw) in text.split('\n').enumerate() {
            if i != 0 {
                out.push('\n');
            }
            let content = raw.strip_suffix('\r').unwrap_or(raw);
            if !content.contains('\r') {
                out.push_str(if raw.len() == content.len() {
                    content
                } else {
                    content.trim_end_matches(' ')
                });
                continue;
            }
            line.clear();
            for segment in content.split('\r') {
                for (i, c) in segment.chars().enumerate() {
                    if let Some(slot) = line.get_mut(i) {
                        *slot = c;
                    } else {
                        line.push(c);
                    }
                }
            }
            while line.last() == Some(&' ') {
                line.pop();
            }
            out.extend(&line);
        }
        out
    }

    /// Slices text by byte budget preserving head and tail if truncation is necessary.
    pub fn slice_head_tail(text: &str, max_bytes: usize) -> (String, bool) {
        if text.len() <= max_bytes {
            return (text.to_string(), false);
        }

        let marker = |n| format!("\n\n... [Transcend: omitted {n} bytes of middle output] ...\n\n");
        let reserve = marker(text.len()).len();
        if max_bytes < reserve + 8 {
            let start = Self::ceil_char_boundary(text, text.len() - max_bytes);
            return (text[start..].to_owned(), true);
        }
        let budget = max_bytes - reserve;
        let head = Self::floor_char_boundary(text, (budget / 4).min(4096));
        let tail = Self::ceil_char_boundary(text, text.len() - (budget - head));
        let mut output = String::with_capacity(max_bytes);
        output.push_str(&text[..head]);
        output.push_str(&marker(tail - head));
        output.push_str(&text[tail..]);
        (output, true)
    }

    fn floor_char_boundary(s: &str, index: usize) -> usize {
        crate::floor_char_boundary(s, index)
    }

    fn ceil_char_boundary(s: &str, index: usize) -> usize {
        crate::ceil_char_boundary(s, index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_carriage_return_folding() {
        let input = "Progress: [    ] 0%\rProgress: [==  ] 50%\rProgress: [====] 100%\nDone!";
        let folded = TerminalProjection::fold_carriage_returns(input);
        assert_eq!(folded, "Progress: [====] 100%\nDone!");
    }

    #[test]
    fn test_ansi_and_projection() {
        let raw = b"\x1b[32mBuild started\x1b[0m\r\nStep 1\rStep 2\r\nFinished\x1b[0m";
        let (output, truncated) = TerminalProjection::project(raw, 1000);
        assert!(!truncated);
        assert!(output.contains("Build started"));
        assert!(output.contains("Step 2"));
        assert!(!output.contains("\x1b[32m"));
    }

    #[test]
    fn test_head_tail_truncation() {
        let long_text = "HEADER LINE 1\nHEADER LINE 2\n".to_string()
            + &"middle noise line\n".repeat(100)
            + "FOOTER FINAL ERROR\n";

        let (sliced, truncated) = TerminalProjection::slice_head_tail(&long_text, 250);
        assert!(truncated);
        assert!(sliced.contains("HEADER LINE 1"));
        assert!(sliced.contains("FOOTER FINAL ERROR"));
        assert!(sliced.contains("omitted"));
    }

    #[test]
    fn clipped_unicode_and_marker_always_fit() {
        let text = format!("first{}last", "é🧭—".repeat(50));
        for limit in 0..=text.len() {
            let (out, clipped) = TerminalProjection::slice_head_tail(&text, limit);
            assert!(out.len() <= limit);
            assert_eq!(clipped, limit < text.len());
            if limit >= 4 {
                assert!(out.ends_with("last"));
            }
        }
    }
}
