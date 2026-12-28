# Outline scanner

Directory discovery stops at the first additional eligible file beyond `max_files`. That file sets the truncation flag without entering the parse queue. The scanner avoids multiplying the caller's budget and reports the same basename for a file root as the other discovery tools.

Inline and file-backed responses compute language totals, symbol totals and kind counts from the files that survive budgeting. Skeleton responses carry text and an empty symbol list. When no byte budget is supplied the scanner avoids serializing candidate symbols to measure their sizes. For non-ASCII source it converts the byte columns of retained symbols to one-based character columns.
