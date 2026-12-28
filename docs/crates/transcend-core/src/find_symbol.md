# Symbol discovery

The textual candidate pass uses the [shared file filter](traversal.md). `include_ignored` enables Git-ignored files independently of `include_hidden`. A positive glob only narrows the resulting set, including for explicit file roots.

Tree-sitter checks candidate definitions before ranking exact results ahead of partial matches. The reported path uses the same relative format as text search.
