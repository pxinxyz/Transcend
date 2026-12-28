# Language server pool

The map key is the language and workspace root. Callers sharing a cold start receive its result, including failure. A later call can retry a failed spawn. The map lock is released during the handshake.

Closed sessions and unreferenced idle sessions are removed under a single lock. Shutdown happens after releasing it. Spawning slots and sessions in use are exempt from idle eviction.

The pool passes the full path selected by the registry to the child process. Active session enumeration skips closed streams. The reported engine name comes from the selected executable.
