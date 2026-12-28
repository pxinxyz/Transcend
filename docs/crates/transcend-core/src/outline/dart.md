# Dart outline

The adapter follows the signature field for top-level functions, getters, setters and external declarations. It keeps the complete declaration span and distinguishes methods by their nesting. The [shared reverse line iterator](mod.md) supplies adjacent lines on demand, preserving the adapter’s own stopping rules and CRLF handling.
