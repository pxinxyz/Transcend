# Text search

`SearchScanner` uses the in-process grep matcher. Regex syntax is the default, with a literal fallback for patterns that fail to compile. `literal: true` selects fixed strings directly. Both modes honor `case_sensitive`.

Each worker reuses a searcher. Its collector keeps up to the smaller of `max_matches` and `max_per_file` per active file. For context radii zero through two, adjacent matches are also neighbors of each other. A line can finish the context of an earlier hit even after a per-file limit has been reached.

After a file finishes, its count goes to the directory totals. Completed files rank by decreasing count and then ascending path. The shared collector trims the lowest-ranked text first, retaining at most `max_matches` lines and `max_empty_clusters` additional file records. Later files can push earlier ones down the ranking. An evicted line can never move back into the budget.

`total_files` and the directory totals include omitted clusters. `truncated` describes line omission. The separate `count_capped` flag signals the 500,000-line traversal ceiling, including when a single file reaches it. Counts at the ceiling are lower bounds.

On supported x86-64 CPUs a qualifying large file can switch to [short literal counting](search/short.md) once all requested lines for that file are present. The file still participates in ranking and directory totals. The scanner selects a plan once per request and reuses scratch storage per worker.
