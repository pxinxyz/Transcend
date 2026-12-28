# Patching files

`Patcher::patch_bytes` resolves a target, constructs the edited bytes and diff, and checks the result if a parser is available. `patch` writes the result only for an on-disk request that succeeds outside a dry run.

## Coordinates and text

Text matching is literal, including whitespace and line endings. Use `target_occurrence` to select a zero-based match when several exist. Occurrences may overlap. An empty needle fails without writing. For a pure insertion use `replace` with a zero-width span.

For a text target, line and column numbers start at one. Columns count Unicode scalar values. Byte offsets start at zero and the end offset is exclusive. The three-byte em dash in `a—b` spans bytes `1..4` and columns 2 through 3, with 3 excluded. Explicit offsets that split a character in UTF-8 input are rejected. Symbol targeting requires UTF-8 so the parser and the splice use the same byte positions.

Diff generation splits on newline bytes before decoding whole lines. This preserves CRLF, handles edits ending in multibyte characters, and marks missing final newlines. A single edit anchors the hunk to its target. A batch compares the original and final buffers and emits one hunk per changed file in path order.

## Batch checks

Supply `content` on the first edit of an unsaved file and the same path on subsequent edits. A later edit cannot switch an on-disk file to an unsaved buffer or replace a staged buffer with conflicting content. Later targets resolve against the preceding edits, so byte offsets can shift. Prefer text targets for changes that temporarily leave a declaration or preprocessor branch incomplete.

The engine checks each completed file before starting the write phase. The final successful splice for that path carries the syntax result. Earlier splices carry `ast_validated: false`. A failed target or invalid final file aborts the batch before writes. A dry run returns the combined diff with zero files written.

| Request | Validation |
| --- | --- |
| No explicit setting | Parse each final file with a registered grammar. |
| Every edit for one file sets `validate_ast` to `false` | Skip that file while keeping the default for other files. |
| Explicit batch `validate_ast` | Use the batch setting for all files. |
| No grammar, including YAML | Report the skipped check and keep `ast_validated` false. |

Require both `all_ast_validated` and `all_ast_valid` to conclude that every final file parsed cleanly. Tree-sitter checks syntax. Compilers and application-specific configuration validators still provide separate checks.

## Preview cost

Literal occurrence selection uses a reusable substring finder and advances by one byte after each hit so overlapping occurrences remain selectable. A single splice already supplies the changed byte interval. A batch derives a common prefix and suffix from the initial and final buffers. The renderer aligns both intervals to whole lines, counts the preceding LF bytes and emits up to three context lines per side. It avoids building two complete line tables for a small change in a large file.
