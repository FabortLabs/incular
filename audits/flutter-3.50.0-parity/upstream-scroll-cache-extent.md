# Pinned Flutter ScrollCacheExtent

Reference: `packages/flutter/test/widgets/scroll_cache_extent_test.dart`.
Native: `incular-widgets --test flutter350_scroll_cache_extent`.

## Constructor forwarding and materialization

The ten original constructor registrations passed. The typed cache
enum reaches the mounted sliver viewport from CustomScrollView and
all four tested ListView constructors, plus all five GridView
constructors, including independent delegates. The Rust tests use
content, not empty widgets: viewport-relative factor 1 keeps twelve
100 px rows in the 600 px test viewport and its trailing cache, without
materializing the next row. The max-cross-axis grid checks the same
cutoff across all eight columns. The semantics cache clip expands
exactly 600 px above and below the viewport while keeping its width.

ListView and GridView now expose the typed cache builder used by
CustomScrollView. The established numeric builder remains a pixel
adapter; the default remains 250 logical pixels.
