# Git status

`GitEngine::status` requests porcelain v2 with `--branch -z`. NUL termination preserves tabs, line breaks, Unicode and repeated spaces in paths. Only the fixed metadata fields are split. A rename or copy consumes the following record as the original path. The index and working-tree status codes are evaluated independently.

`parse_porcelain_v2` also accepts newline-delimited fixtures with a tab between the two rename paths. Git's live output uses the unquoted NUL form.
