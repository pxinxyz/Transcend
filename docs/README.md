# Transcend source guide

Each Rust file has a corresponding guide under `docs/crates`. Open a topic below to read its behavior and implementation notes.

## transcend-cli

- [Command line](crates/transcend-cli/src/main.md) · [`src/main.rs`](../crates/transcend-cli/src/main.rs)

## transcend-server

- [MCP router](crates/transcend-server/src/lib.md) · [`src/lib.rs`](../crates/transcend-server/src/lib.rs)
- [Tool input schemas](crates/transcend-server/src/schema.md) · [`src/schema.rs`](../crates/transcend-server/src/schema.rs)

## transcend-protocol

- [Discovery and edit contracts](crates/transcend-protocol/src/lib.md) · [`src/lib.rs`](../crates/transcend-protocol/src/lib.rs)

## transcend-core

- [Bounded file reads](crates/transcend-core/src/file_ops.md) · [`src/file_ops.rs`](../crates/transcend-core/src/file_ops.rs)
- [File discovery](crates/transcend-core/src/find.md) · [`src/find.rs`](../crates/transcend-core/src/find.rs)
- [Symbol discovery](crates/transcend-core/src/find_symbol.md) · [`src/find_symbol.rs`](../crates/transcend-core/src/find_symbol.rs)
- [Git status](crates/transcend-core/src/git_ops.md) · [`src/git_ops.rs`](../crates/transcend-core/src/git_ops.rs)
- [Native engine](crates/transcend-core/src/lib.md) · [`src/lib.rs`](../crates/transcend-core/src/lib.rs)
- [Symbol positions](crates/transcend-core/src/lsp/bridge.md) · [`src/lsp/bridge.rs`](../crates/transcend-core/src/lsp/bridge.rs)
- [Reference previews](crates/transcend-core/src/lsp/distiller.md) · [`src/lsp/distiller.rs`](../crates/transcend-core/src/lsp/distiller.rs)
- [Heuristic references](crates/transcend-core/src/lsp/fallback.md) · [`src/lsp/fallback.rs`](../crates/transcend-core/src/lsp/fallback.rs)
- [Language server installation](crates/transcend-core/src/lsp/installer.md) · [`src/lsp/installer.rs`](../crates/transcend-core/src/lsp/installer.rs)
- [Language server queries](crates/transcend-core/src/lsp/mod.md) · [`src/lsp/mod.rs`](../crates/transcend-core/src/lsp/mod.rs)
- [Language server pool](crates/transcend-core/src/lsp/pool.md) · [`src/lsp/pool.rs`](../crates/transcend-core/src/lsp/pool.rs)
- [LSP framing and file URIs](crates/transcend-core/src/lsp/protocol.md) · [`src/lsp/protocol.rs`](../crates/transcend-core/src/lsp/protocol.rs)
- [Language server discovery](crates/transcend-core/src/lsp/registry.md) · [`src/lsp/registry.rs`](../crates/transcend-core/src/lsp/registry.rs)
- [Server session](crates/transcend-core/src/lsp/session.md) · [`src/lsp/session.rs`](../crates/transcend-core/src/lsp/session.rs)
- [Bash outline](crates/transcend-core/src/outline/bash.md) · [`src/outline/bash.rs`](../crates/transcend-core/src/outline/bash.rs)
- [C and C++ outline](crates/transcend-core/src/outline/c_cpp.md) · [`src/outline/c_cpp.rs`](../crates/transcend-core/src/outline/c_cpp.rs)
- [C# outline](crates/transcend-core/src/outline/csharp.md) · [`src/outline/csharp.rs`](../crates/transcend-core/src/outline/csharp.rs)
- [Dart outline](crates/transcend-core/src/outline/dart.md) · [`src/outline/dart.rs`](../crates/transcend-core/src/outline/dart.rs)
- [Go outline](crates/transcend-core/src/outline/go.md) · [`src/outline/go.rs`](../crates/transcend-core/src/outline/go.rs)
- [Java outline](crates/transcend-core/src/outline/java.md) · [`src/outline/java.rs`](../crates/transcend-core/src/outline/java.rs)
- [Kotlin outline](crates/transcend-core/src/outline/kotlin.md) · [`src/outline/kotlin.rs`](../crates/transcend-core/src/outline/kotlin.rs)
- [Lua outline](crates/transcend-core/src/outline/lua.md) · [`src/outline/lua.rs`](../crates/transcend-core/src/outline/lua.rs)
- [Markdown headings](crates/transcend-core/src/outline/markdown.md) · [`src/outline/markdown.rs`](../crates/transcend-core/src/outline/markdown.rs)
- [Shared outline helpers](crates/transcend-core/src/outline/mod.md) · [`src/outline/mod.rs`](../crates/transcend-core/src/outline/mod.rs)
- [PHP outline](crates/transcend-core/src/outline/php.md) · [`src/outline/php.rs`](../crates/transcend-core/src/outline/php.rs)
- [Python outline](crates/transcend-core/src/outline/python.md) · [`src/outline/python.rs`](../crates/transcend-core/src/outline/python.rs)
- [Ruby outline](crates/transcend-core/src/outline/ruby.md) · [`src/outline/ruby.rs`](../crates/transcend-core/src/outline/ruby.rs)
- [Rust outline](crates/transcend-core/src/outline/rust.md) · [`src/outline/rust.rs`](../crates/transcend-core/src/outline/rust.rs)
- [Outline scanner](crates/transcend-core/src/outline/scanner.md) · [`src/outline/scanner.rs`](../crates/transcend-core/src/outline/scanner.rs)
- [Skeleton output](crates/transcend-core/src/outline/skeleton.md) · [`src/outline/skeleton.rs`](../crates/transcend-core/src/outline/skeleton.rs)
- [SQL outline](crates/transcend-core/src/outline/sql.md) · [`src/outline/sql.rs`](../crates/transcend-core/src/outline/sql.rs)
- [Swift outline](crates/transcend-core/src/outline/swift.md) · [`src/outline/swift.rs`](../crates/transcend-core/src/outline/swift.rs)
- [Symbol matching](crates/transcend-core/src/outline/symbol_reader.md) · [`src/outline/symbol_reader.rs`](../crates/transcend-core/src/outline/symbol_reader.rs)
- [JavaScript, TypeScript and TSX outline](crates/transcend-core/src/outline/typescript.md) · [`src/outline/typescript.rs`](../crates/transcend-core/src/outline/typescript.rs)
- [Zig outline](crates/transcend-core/src/outline/zig.md) · [`src/outline/zig.rs`](../crates/transcend-core/src/outline/zig.rs)
- [Patching files](crates/transcend-core/src/patch.md) · [`src/patch.rs`](../crates/transcend-core/src/patch.rs)
- [Counting matching lines with AVX2](crates/transcend-core/src/search/short.md) · [`src/search/short.rs`](../crates/transcend-core/src/search/short.rs)
- [Text search](crates/transcend-core/src/search.md) · [`src/search.rs`](../crates/transcend-core/src/search.rs)
- [Cursor ring buffer](crates/transcend-core/src/terminal/buffer.md) · [`src/terminal/buffer.rs`](../crates/transcend-core/src/terminal/buffer.rs)
- [Command execution](crates/transcend-core/src/terminal/mod.md) · [`src/terminal/mod.rs`](../crates/transcend-core/src/terminal/mod.rs)
- [Shell and process ownership](crates/transcend-core/src/terminal/platform.md) · [`src/terminal/platform.rs`](../crates/transcend-core/src/terminal/platform.rs)
- [Output projection](crates/transcend-core/src/terminal/projection.md) · [`src/terminal/projection.rs`](../crates/transcend-core/src/terminal/projection.rs)
- [Terminal registry](crates/transcend-core/src/terminal/registry.md) · [`src/terminal/registry.rs`](../crates/transcend-core/src/terminal/registry.rs)
- [Session reads](crates/transcend-core/src/terminal/session.md) · [`src/terminal/session.rs`](../crates/transcend-core/src/terminal/session.rs)
- [Terminal transport dispatch](crates/transcend-core/src/terminal/transport/mod.md) · [`src/terminal/transport/mod.rs`](../crates/transcend-core/src/terminal/transport/mod.rs)
- [Pipe transport](crates/transcend-core/src/terminal/transport/pipe.md) · [`src/terminal/transport/pipe.rs`](../crates/transcend-core/src/terminal/transport/pipe.rs)
- [Pseudoterminal transport](crates/transcend-core/src/terminal/transport/pty.md) · [`src/terminal/transport/pty.rs`](../crates/transcend-core/src/terminal/transport/pty.rs)
- [Shared traversal](crates/transcend-core/src/traversal.md) · [`src/traversal.rs`](../crates/transcend-core/src/traversal.rs)
- [Discovery regression tests](crates/transcend-core/tests/discovery.md) · [`tests/discovery.rs`](../crates/transcend-core/tests/discovery.rs)
