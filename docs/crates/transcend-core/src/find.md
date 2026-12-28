# File discovery

`FindScanner` evaluates exclusions before filtering by entry type. An excluded directory prunes the subtree even in a files-only request. The scanner groups metadata by parent and counts extensions before clipping the response.

Discovery keeps the best candidates within each directory, then applies the global limit with the same comparison. Size and modification time rank descending with an ascending path tie-break. The default order is ascending path. Only returned timestamps are formatted.

`max_results` and `max_per_dir` must be positive. At the 500,000-entry safety ceiling the result is marked truncated.
