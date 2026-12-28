# Discovery regression tests

Run `cargo test --locked -p transcend-core --test discovery`. The fixtures live under Cargo's build directory. The suite compares ranked selection to a full sort and clip, checks adjacent context against source slices, and verifies hidden and Git-ignored paths for text and symbol search. It also covers the parallel count ceiling and per-directory discovery quotas.

Additional cases compare dense short-pattern results with the regex path at binary boundaries, exercise bounded reads across 64 KiB blocks and validate Unicode columns, fenced Markdown, Dart and C++ documentation. The LSP fixture uses an unregistered extension to exercise position-only fallback and checks repeated, out-of-order reference previews.
