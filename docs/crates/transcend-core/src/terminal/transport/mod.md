# Terminal transport dispatch

`ActiveTransport` delegates writes, process state, exit codes and termination to the [pipe](pipe.md) or [pseudoterminal](pty.md) backend. Only a PTY has a resizable terminal. Both append raw bytes to the common [cursor buffer](../buffer.md), which lets the session apply the same projection to either transport.
