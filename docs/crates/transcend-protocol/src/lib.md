# Discovery and edit contracts

`SearchOptions.literal` is an optional boolean. Absent or false keeps regex matching and the existing invalid-regex fallback. Rust callers constructing exhaustive option literals need to supply the field or use `..Default::default()`.

`PatchRequest.target_text` accepts non-empty literal text. `target_span` uses UTF-8 byte offsets. For `BatchPatchRequest`, an explicit `validate_ast` applies to every file. When omitted, any edit requesting or defaulting to validation enables it for that file. The last staged result for a file carries the final parse status.
