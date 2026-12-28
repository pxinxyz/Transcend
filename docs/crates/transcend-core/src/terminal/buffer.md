# Cursor ring buffer

The ring retains the most recent bytes, with a default capacity of 2 MiB. A monotonically increasing write cursor measures the raw stream even after the physical buffer wraps. A read returns the next raw cursor, whether more data was available and the number of bytes already overwritten. Continue with the returned cursor because ANSI filtering and Unicode decoding can change output length.
