# Shared outline helpers

`preceding_lines` walks backward from the start byte of a syntax node. A reverse LF lookup finds one candidate line at a time, and a trailing CR is removed. Only the candidate line is decoded. Each language adapter decides when it has read enough context. This avoids repeatedly validating the entire source prefix while collecting documentation.

`node_span` initially uses Tree-sitter byte columns. The scanner converts columns for non-ASCII source when gathering the final outline. Byte offsets remain available for exact slicing.
