# Reference previews

Location records preserve the order supplied by the server. Preview requests are grouped by file after applying the caller's result limit. Each requested file is read once per response and its lines are visited in ascending order, filling the corresponding result slots. Multiple references can share the same line. Missing source leaves an empty preview.
