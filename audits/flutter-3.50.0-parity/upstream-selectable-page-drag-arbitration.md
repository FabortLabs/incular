# SelectableRegion versus parent PageView touch drags

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `widgets/selectable_region_test.dart:516`, `:573`, and `:649`. All four original variants passed: horizontal iOS and vertical Android, Fuchsia, and iOS.

The mounted Incular probes double-tap “ghi” and drag to “pqr”; the selected range becomes 8–23 while the page stays exactly 0. A later ordinary swipe goes to page 1, including vertical drags with horizontal jitter. Previously the parent prevented the region from extending the selected word on every tested platform. An ordinary text touch keeps a parent scroll pending until movement, while a second native touch can enter the arena as a horizontal word-selection drag before the parent. The runtime extends only if the selection contestant wins. Web-specific selection routing is unchanged.

The focused Rust suites passed: 46 inline-selection, 15 selection-handle and PageView competition, and 9 PageView gesture tests. No full workspace tests were run.
