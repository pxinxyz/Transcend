# Shell and process ownership

Shell resolution produces a program and argument list. A bare interactive shell can start directly in a PTY. Compound commands use the shell so pipelines and shell syntax work. Windows uses a Job Object for process ownership. Unix uses process groups and descendant cleanup. Tests for one operating system do not cover the other.
