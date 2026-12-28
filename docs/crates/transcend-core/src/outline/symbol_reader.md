# Symbol matching

Matching first applies the requested symbol kind. Exact matches compare the plain, qualified and alternate spellings. Case-insensitive matching lowercases a qualified name or alias once and reuses that value for the original and normalized query. Partial and token-based matches remain separate.

Surrounding context uses saturating arithmetic and clamps the end to the available lines even when a caller supplies a very large radius.
