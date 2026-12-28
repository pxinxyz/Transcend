# Language server discovery

The registry searches PATH entries and local toolchain directories. It returns an absolute executable path so a session can change its working directory without losing the executable. On Windows each directory is checked for PATHEXT candidates before an extensionless file. This allows a native or command shim to take precedence over a neighboring Unix launcher.
