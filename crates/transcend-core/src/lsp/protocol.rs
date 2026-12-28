//! LSP Framing Codec & JSON-RPC 2.0 Types
//!
//! Handles encoding and decoding of standard LSP header-framed messages
//! (`Content-Length: <n>\r\n\r\n<payload>`) over asynchronous stdio streams.

use serde_json::Value;

/// Format a JSON payload with standard LSP HTTP-like headers.
pub fn format_lsp_message(value: &Value) -> Result<Vec<u8>, serde_json::Error> {
    let json_bytes = serde_json::to_vec(value)?;
    let header = format!("Content-Length: {}\r\n\r\n", json_bytes.len());
    let mut out = Vec::with_capacity(header.len() + json_bytes.len());
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(&json_bytes);
    Ok(out)
}

/// Buffer for reading framed LSP messages from a byte stream.
#[derive(Default, Debug)]
pub struct LspMessageReader {
    buffer: Vec<u8>,
    start: usize,
}

impl LspMessageReader {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed chunk of raw bytes into the reader buffer.
    pub fn feed(&mut self, chunk: &[u8]) {
        if self.start > 0 {
            self.buffer.drain(..self.start);
            self.start = 0;
        }
        self.buffer.extend_from_slice(chunk);
    }

    /// Attempt to parse the next complete JSON-RPC message from the buffer.
    /// Returns `Some(Value)` if a complete message is available, or `None` if more data is needed.
    pub fn next_message(&mut self) -> Result<Option<Value>, String> {
        let header_end_delim = b"\r\n\r\n";
        let buffer = &self.buffer[self.start..];
        let Some(header_end_idx) = memchr::memmem::find(buffer, header_end_delim) else {
            return Ok(None);
        };

        let header_str = std::str::from_utf8(&buffer[..header_end_idx])
            .map_err(|e| format!("Invalid UTF-8 in LSP headers: {e}"))?;

        let mut content_length: Option<usize> = None;
        for line in header_str.lines() {
            let line = line.trim();
            if let Some((name, val)) = line.split_once(':')
                && name.eq_ignore_ascii_case("Content-Length")
            {
                if content_length.is_some() {
                    return Err("Duplicate LSP Content-Length".into());
                }
                content_length = val.trim().parse::<usize>().ok();
            }
        }

        let Some(len) = content_length else {
            return Err(format!("LSP headers missing Content-Length: {header_str}"));
        };

        let body_start = header_end_idx + 4;
        let body_end = body_start
            .checked_add(len)
            .ok_or("LSP message size overflow")?;

        if buffer.len() < body_end {
            // Incomplete body, wait for more data
            return Ok(None);
        }

        let body_bytes = &buffer[body_start..body_end];
        let message: Value = serde_json::from_slice(body_bytes)
            .map_err(|e| format!("Failed to parse JSON-RPC body: {e}"))?;

        self.start += body_end;

        Ok(Some(message))
    }
}

/// Helper to build a JSON-RPC 2.0 Request.
pub fn make_request(id: u64, method: &str, params: Value) -> Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params
    })
}

/// Helper to build a JSON-RPC 2.0 Notification.
pub fn make_notification(method: &str, params: Value) -> Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "method": method,
        "params": params
    })
}

/// Convert an absolute file path to a file:// URI.
pub fn path_to_uri(path: &std::path::Path) -> String {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let clean = crate::clean_path(&canonical);
    let path = clean.to_string_lossy();
    #[cfg(windows)]
    let path = path.replace('\\', "/");
    let mut out = String::from("file:");
    if !path.starts_with("//") {
        out.push_str(if path.starts_with('/') { "//" } else { "///" });
    }
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/:".contains(&byte) {
            out.push(byte as char);
        } else {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            out.push('%');
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 15) as usize] as char);
        }
    }
    out
}

pub fn uri_to_path(uri: &str) -> std::path::PathBuf {
    let Some(raw) = uri.strip_prefix("file://") else {
        return crate::clean_path(std::path::Path::new(uri));
    };
    let raw = raw.split(['?', '#']).next().unwrap_or_default();
    let raw = if raw.starts_with("localhost/") {
        &raw["localhost".len()..]
    } else {
        raw
    };
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    if !raw.starts_with('/') {
        decoded.extend_from_slice(b"//");
    }
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(digits) = bytes.get(i + 1..i + 3)
            && let Some(high) = (digits[0] as char).to_digit(16)
            && let Some(low) = (digits[1] as char).to_digit(16)
        {
            decoded.push((high * 16 + low) as u8);
            i += 3;
        } else {
            decoded.push(bytes[i]);
            i += 1;
        }
    }
    let path = String::from_utf8_lossy(&decoded);
    #[cfg(windows)]
    let path = if matches!(
        decoded.as_slice(),
        [b'/', b'a'..=b'z' | b'A'..=b'Z', b':', ..]
    ) {
        &path[1..]
    } else {
        &path
    }
    .replace('/', "\\");
    crate::clean_path(std::path::Path::new(&*path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_and_parse_lsp_message() {
        let msg = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "processId": 1234
            }
        });

        let formatted = format_lsp_message(&msg).expect("format should succeed");
        assert!(formatted.starts_with(b"Content-Length: "));

        let mut reader = LspMessageReader::new();
        // Feed in two chunks to test stream buffering
        let split_idx = formatted.len() / 2;
        reader.feed(&formatted[..split_idx]);
        assert_eq!(reader.next_message().unwrap(), None);

        reader.feed(&formatted[split_idx..]);
        let parsed = reader
            .next_message()
            .unwrap()
            .expect("should parse message");
        assert_eq!(parsed["id"], 1);
        assert_eq!(parsed["method"], "initialize");
        assert_eq!(parsed["params"]["processId"], 1234);

        // Buffer should now be empty
        assert_eq!(reader.next_message().unwrap(), None);
    }

    #[test]
    fn test_uri_path_roundtrip() {
        #[cfg(windows)]
        let path = std::path::Path::new(r"C:\Projects\Test\café #5%20.rs");
        #[cfg(not(windows))]
        let path = std::path::Path::new("/tmp/Test/café #5%20.rs");
        let uri = path_to_uri(path);
        assert!(uri.starts_with("file:///"));
        assert!(uri.ends_with("/caf%C3%A9%20%235%2520.rs"));
        assert_eq!(uri_to_path(&uri), path);
        assert_eq!(uri_to_path(&uri.replace("%C3%A9", "é")), path);
        assert_eq!(
            uri_to_path("file://host/share/a%20b.rs")
                .file_name()
                .unwrap(),
            "a b.rs"
        );
    }

    #[test]
    fn adjacent_frames_and_impossible_lengths() {
        let mut reader = LspMessageReader::new();
        let message = b"content-length: 2\r\n\r\n{}";
        reader.feed(&message.repeat(64));
        reader.feed(&message[..3]);
        for _ in 0..64 {
            assert_eq!(reader.next_message().unwrap(), Some(serde_json::json!({})));
        }
        assert_eq!(reader.next_message().unwrap(), None);
        reader.feed(&message[3..]);
        assert!(reader.next_message().unwrap().is_some());
        reader.feed(format!("Content-Length: {}\r\n\r\n", usize::MAX).as_bytes());
        assert!(reader.next_message().is_err());
    }
}
