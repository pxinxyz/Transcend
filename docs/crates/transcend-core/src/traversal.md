# Shared traversal

`walker` configures hidden paths independently from Git ignore, global exclude and parent ignore rules. `FileFilter` evaluates a glob on entries that survive traversal. Registering an inclusion glob directly as a walker override would let it re-enable ignored files.

Directory roots remain traversable. For a single file, the parent directory anchors the glob and the basename identifies the result. `relative_path` uses forward slashes and `parent_directory` uses `.` for files at the root.
