# Bounded file reads

`FileOps::read_file` probes the first 1,024 bytes for binary content. It scans 64 KiB blocks for LF bytes and counts an unterminated final line exactly once. Blocks outside the requested range need no decoding. Within the range the reader retains at most `max_bytes + 1` raw bytes so it can detect clipping without allocating an entire long line.

The response budget includes line numbers and UTF-8 replacement characters. A partial line that contributes output is included in `end_line`. CRLF bytes are preserved. The reader finishes counting the file even after the output is full. Write and delete operations still use the workspace boundary checks.
