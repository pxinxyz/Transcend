# Pseudoterminal transport

The waiter forwards the exit code supplied by `portable-pty` through the existing atomic status field. The regression runs a shell that exits with code seven. Cursor query handling, carriage return input and asynchronous disposal retain their existing behavior.
