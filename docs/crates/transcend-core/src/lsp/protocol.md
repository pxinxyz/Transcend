# LSP framing and file URIs

The reader retains incomplete frames. It advances an offset over consecutive messages and compacts the consumed prefix on the next feed. Header matching ignores ASCII case. Invalid, repeated or overflowing content lengths produce an error.

File URIs percent-encode UTF-8 bytes, including literal percent, space, hash and question-mark characters. Decoding collects bytes before converting to text. Absolute Unix paths, Windows drives and UNC authorities preserve their roots. Malformed percent escapes remain literal.
