# Tool input schemas

`normalize_schema` walks the generated JSON Schema tree, inlines local definitions and simplifies nullable shapes for tool consumers. The walker treats maps of property names separately from schema keywords. A user field named `pattern` must survive even if a validation keyword of the same name is removed.

The tests cover recursive and unresolved references, nested objects, arrays, unions, descriptions and name collisions. When changing the router, compare the schemas returned by `tools/list` with the CLI export.
