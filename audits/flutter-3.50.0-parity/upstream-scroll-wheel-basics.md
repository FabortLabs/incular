# Scrollable wheel basics and zero area

Five original `widgets/scrollable_test.dart` cases passed on Flutter
`ab2912035e160d9cad6306df307576da6128ebdb` and in
`crates/incular-widgets/tests/flutter350_scroll_wheel_basics.rs`:

- Fuchsia mouse input moves from 0 to 20 and clamps to 0 on the next
  -30-pixel signal.
- Never-scrollable physics leave the overflowing Fuchsia viewport at
  0, even though its laid-out content has a positive scroll extent.
- A reversed vertical viewport interprets a -20-pixel sample as a
  positive 20-pixel logical offset.
- Resizing the same SingleChildScrollView from height 200 to 300
  collapses its scroll interval and resets its position from 100 to 0.
  A subsequent zero-delta mouse event is safe and leaves it there.
- A zero-size Scrollable viewport builder returns a placeholder
  that lays out and paints at exactly zero size without an error.

The first four native cases send discrete metadata-bearing wheel
signals through the retained pointer-signal path, not controller
wheel stand-ins. The programmatic jump only establishes the same
starting position as the original resize regression.
