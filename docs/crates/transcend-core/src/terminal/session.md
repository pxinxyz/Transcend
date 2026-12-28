# Session reads

Incremental reads use the cursor and raw page size. The truncation flag also reports bytes overwritten before the cursor. A finished command with no continuation session can use the full retained ring for projection, so the end of a long command remains visible. A ring wrap can still discard an early prefix.
