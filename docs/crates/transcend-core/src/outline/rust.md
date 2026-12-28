# Rust outline

The adapter recognizes outer and inner Rust documentation and can traverse an outer attribute between the docs and the item. The [shared reverse line iterator](mod.md) supplies adjacent lines on demand, preserving the adapter’s own stopping rules and CRLF handling.
