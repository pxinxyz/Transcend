# Skeleton output

`SkeletonRenderer` recursively renders the symbol hierarchy as text. Language and depth control the layout. The caller chooses whether to include documentation. The [outline scanner](scanner.md) applies the final byte limit to the rendered text, reserving room for a truncation marker where possible.
