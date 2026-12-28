# Native engine

The engine resolves caller paths against the active workspace. File mutations pass through the workspace boundary checks before entering the patcher. Search, symbol search and file discovery share traversal helpers.

The engine tests exercise path resolution, budget handling and output ordering. The concurrent search test explicitly requests room for all count-only clusters. The separate [discovery integration tests](../tests/discovery.md) cover the default limit.

The anchor test accounts for enclosing project markers when the temporary directory is inside a checkout. Starting inside a nested crate must still discover the outermost workspace.

Windows extended UNC paths keep their network share prefix when normalized. Git conflict fixtures include all four modes and all three object IDs before the path.
