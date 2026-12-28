# Core dependencies

The workspace exposes `memchr` directly to the core crate for byte searches, line counting and literal occurrence matching. The lockfile already contained the crate transitively. The optional x86-64 vector code uses Rust's architecture intrinsics and runtime feature checks.
