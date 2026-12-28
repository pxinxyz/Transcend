# Heuristic references

The fallback scans whole-word matches for a symbol. If it located a declaration to exclude, it requests one extra matching line before applying the final limit. The result reports the size of the returned list and preserves the truncation signal. Line end columns count decoded characters. A declaration and call on the same line remain a single line-level match.
