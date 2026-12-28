# Symbol positions

The bridge resolves symbol queries through syntax nodes and then scans text when needed. A text lookup checks each occurrence on a line and treats underscore as part of an identifier. Server positions use zero-based UTF-16 units.

`identifier_at` recovers the alphanumeric or underscore token at a given position for a fallback query. A cursor immediately after an identifier can refer to that identifier. Unrelated whitespace and out-of-range positions have no token.
