# Mounted Table and paragraph diagnostics

The unchanged `widgets/table_test.dart:709` passed on the pinned
Flutter tester. The native diagnostic originally omitted the table
renderer and paragraph identities. Snapshots now read the actual
RenderTable row/column counts and each paragraph's resolved text,
wrap policy, line cap and renderer identity. These properties are
collected only on inspection, not during normal frames.

All nine mounted cells appear in row-major order with distinct
renderers. With the embedded pinned Flutter test font, both
frameworks put the columns at x = 0, 248 and 524 with widths
248, 276 and 276, and rows at y = 0, 14 and 28 with height 14.
Inspecting the text cells reports wrapping at the box width and
no maximum line count, matching the original settings.

The complete formatted trees still differ: Flutter mounts a nested
RichText element under Text and prints its inherited dependencies
and relayout boundary in a Dart-specific hierarchy. Incular exposes
the paragraph on the existing Text node rather than inventing
another mounted element. This is a compared mismatch, not an exact
diagnostic string match. Eleven focused native diagnostic controls
passed, including a separate pinned-font layout run. Point
`INCULAR_FLUTTER_TEST_FONT_PATH` at the file from
`extract-flutter-test-font.py` to enable the exact geometry assertions.
