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

## Shrink-wrap, compatibility, and accessibility

The five remaining originals passed. A shrink-wrapped lazy list with
a relative 0.5 cache inside an unbounded SingleChildScrollView lays out
both endpoint text widgets in order, with finite visible bounds (:150).
The retained viewport's old numeric getters preserve the distinction
between 100 px and a factor of 2 (:174 and :188), and the native legacy
numeric builder still materializes precisely the 100 px cache.

In the 600 px viewport of 100 px rows, both policies keep visible rows
0 through 5 semantically visible. Pixels=100 retains row 6 with a hidden
label and does not mount row 7 (:202). Viewport=2 retains hidden rows 6
through 17 and does not mount row 18 (:238). The native assertions use
the projected semantics tree and also check the mounted element keys,
so a missing offscreen node cannot be mistaken for a hidden one.
All fifteen registrations have paired evidence.
