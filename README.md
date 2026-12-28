![Transcend](banner.png)

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-4c566a" alt="License: MIT"></a>
  <a href="https://www.conventionalcommits.org/en/v1.0.0/"><img src="https://img.shields.io/badge/Conventional_Commits-1.0.0-4c566a?logo=conventionalcommits&amp;logoColor=white" alt="Conventional Commits"></a>
  <a href="https://doc.rust-lang.org/edition-guide/rust-2024/index.html"><img src="https://img.shields.io/badge/Rust-2024-4c566a?logo=rust&amp;logoColor=white" alt="Rust 2024"></a>
</p>

Transcend is a Rust MCP server for code analysis and file operations.
MCP means Model Context Protocol.
The server returns structured results for search, syntax analysis, file changes, and terminal sessions.
The [source guide](docs/README.md) links every Rust module to its implementation notes.

## Features

- Search tools find files, text matches, and symbols.
- Reading tools return file ranges, symbol source, and syntax outlines.
- File tools write, patch, and delete paths within the workspace.
- Patch tools check syntax through Tree-sitter before writing supported source files.
- Language server tools resolve definitions, references, types, and diagnostics.
- Terminal tools start commands, stream output, accept input, and manage sessions.
- The Git tool returns structured repository status.

## Windows download

Download `transcend.exe` and `SHA256SUMS.txt` from the [latest GitHub release](https://github.com/pxinxyz/Transcend/releases/latest).
The Windows x86-64 executable is unsigned. Compare the hash returned by PowerShell with the entry in `SHA256SUMS.txt`.

```powershell
Get-FileHash .\transcend.exe -Algorithm SHA256
```

If the hashes match, run `.\transcend.exe --version` and point your MCP client at the executable as shown in [MCP configuration](#mcp-configuration).
If you are upgrading from v2, check the [v3 migration notes](https://github.com/pxinxyz/Transcend/releases/tag/v3.0.0) for request and response changes.

## Build

The build requires a Rust toolchain that supports the 2024 edition.
Run these commands from the repository root:

```sh
cargo build --locked --release -p transcend-cli
```

Cargo writes the executable to `target/release/transcend`.
Windows adds the `.exe` extension.

Add the executable directory to `PATH` before using the commands below.
Start the server without arguments:

```sh
transcend
```

The server uses standard input and standard output for MCP transport.
Logs use standard error.

## MCP configuration

Configure your MCP client to start the executable over `stdio`.
Use the absolute path to the executable.
The client configuration format depends on the client.

Clients that use an `mcpServers` configuration can use this entry on Windows:

```json
{
  "mcpServers": {
    "transcend": {
      "command": "C:\\path\\to\\transcend.exe"
    }
  }
}
```

The server advertises 23 tools.
The server converts tool schemas to the JSON Schema subset used by its transport adapter.

## Tools

| Area | Tools |
| --- | --- |
| Discovery | `find`, `search`, `find_symbol` |
| Reading | `outline`, `read_symbol`, `read_file` |
| File changes | `write_file`, `patch`, `batch_patch`, `delete_path`, `set_workspace` |
| Language servers | `lsp_definition`, `lsp_references`, `lsp_hover`, `lsp_diagnostics`, `lsp_status`, `lsp_install` |
| Execution | `exec`, `terminal_read`, `terminal_write`, `terminal_resize`, `terminal_kill` |
| Git | `git_status` |

The [server router](crates/transcend-server/src/lib.rs) defines the tool interface.
The [protocol crate](crates/transcend-protocol) defines request and response types.

### Search for code as written

Use `options.literal` for text such as `items[0]` that also forms a valid regular expression.
The following `search` request returns adjacent lines even when they match too.

```json
{
  "pattern": "items[0]",
  "path": "src",
  "options": {
    "literal": true,
    "file_pattern": "*.rs",
    "context_lines": 1,
    "max_matches": 20,
    "max_per_file": 3,
    "max_empty_clusters": 0
  }
}
```

Results put files with the most matching lines first.
By default, `search` returns up to 50 matching lines and up to 10 additional files with counts only.
Use `total_files` and `directory_radar` for the full distribution.
If `count_capped` is true, narrow the query for exact counts.
File globs in `search` and `find_symbol` respect the hidden-file and ignore settings.

Large files can use [AVX2 line counting](docs/crates/transcend-core/src/search/short.md) after the requested matches have been collected.
The optimization covers eligible one- and two-byte ASCII patterns without context on x86-64 CPUs with AVX2 and POPCNT.
Other searches continue through the grep matcher. No CPU flags or separate installation are required.

### Patch related lines together

`target_text` accepts non-empty literal text, including Unicode.
For `target_span`, give zero-based UTF-8 byte offsets with an exclusive end.
The [patch guide](docs/crates/transcend-core/src/patch.md) covers coordinates, validation, and failure handling.

`batch_patch` applies each edit to the current buffer for its file.
This dry run adds a conditional in two edits. Tree-sitter checks the completed file once both directives are in place.

```json
{
  "dry_run": true,
  "patches": [
    {
      "path": "flags.c",
      "content": "int a;\nint b;\n",
      "target_text": "int a;",
      "replacement": "#if FEATURE\nint a;\n#else"
    },
    {
      "path": "flags.c",
      "target_text": "int b;",
      "replacement": "int b;\n#endif"
    }
  ]
}
```

The last result for each file reports `ast_validated` and `ast_valid`.
Markdown has a registered grammar. YAML edits skip AST checks and report `ast_validated: false`.
Leave batch-level `validate_ast` unset to keep validation on for code while opting out for a specific file.
Set `validate_ast` to `false` on every edit for that file. An explicit batch setting overrides individual edits.

## Language support

Tree-sitter profiles cover these languages:

- Rust, TypeScript, JavaScript, Python, Go, C, and C++.
- C#, Java, Kotlin, PHP, Ruby, Swift, and Dart.
- Zig, Lua, Bash, SQL, and Markdown.

The [language server registry](crates/transcend-core/src/lsp/registry.rs) defines server discovery and file extensions.
Language server operations require a suitable installed server.
Some operations can use syntax-based fallbacks.
Responses identify the engine that produced the result.

Inspect language server availability:

```sh
transcend lsp status
transcend lsp status rust
```

Install a supported server through an available package manager:

```sh
transcend lsp install rust
```

## Schemas

Export the schemas from the server router:

```sh
transcend export-schemas --out ./schemas
```

The command writes one schema file per advertised tool.
The generated files describe the same tools that the server serves.

## Platform support

The terminal implementation provides Windows and Unix paths.
Windows uses ConPTY and Job Objects for interactive sessions and process ownership.
Unix paths use pseudo-terminals and process groups.

The repository records Windows 10 Pro 22H2 as its verified integration platform.
Linux and macOS integration paths still require execution on those platforms.
The repository does not define hosted CI.

## Workspace

| Crate | Responsibility |
| --- | --- |
| [`transcend-protocol`](crates/transcend-protocol) | Defines requests, responses, and schemas. |
| [`transcend-core`](crates/transcend-core) | Implements search, syntax analysis, file changes, language servers, and terminals. |
| [`transcend-server`](crates/transcend-server) | Exposes the MCP tool router and transport. |
| [`transcend-cli`](crates/transcend-cli) | Starts the server and handles command arguments. |

## Checks

```sh
cargo check --locked --workspace --all-targets
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo fmt --all --check
```

Use release mode when measuring search or traversal performance:

```sh
cargo test --locked --workspace --release
```

The [benchmark directory](benchmarks) contains published model comparisons.
Those reports describe their recorded runs.
They do not establish performance for every repository or workload.

## Contributions

Commits follow [Conventional Commits](conventionalcommits.md).

## License

The [MIT license](LICENSE) covers this project.
