# Markdown headings

The adapter traverses the block syntax tree and collects rows marked `atx_heading`. This keeps lines beginning with a hash in fenced code or indented code out of the heading hierarchy. Heading text, following summaries and byte offsets come from the source. Both spaces and tabs can separate the marker from its title.
