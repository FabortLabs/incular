# SliverResizingHeader measurement and pinning

All eight selected registrations in
`widgets/sliver_resizing_header_test.dart` passed unchanged on pinned
Flutter 3.50.0. The native comparisons mount the viewport, observe
its measured bounds and paint stream, and send touch sequences where
the original scrolls by drag.

- **:12.** The 800×600 viewport pins a 300-pixel header and shrinks it
  to 100 at offset 200. Both axes and both directions keep the physical
  leading edge fixed; returning to zero restores the original rectangle.
  Visible row bounds agree with the actual remaining paint space.
- **:173 and :244.** With no minimum, the 300-pixel header paints one
  pixel at offset 299 and paints nothing at 300. This holds both when
  the maximum is supplied by a prototype and when the child's own dry
  size determines it. The native retained node may remain in cache
  with size zero; it emits no header paint.
- **:204.** Two 100-pixel prototypes keep the same 800×100 pinned
  rectangle at offsets 0, 100 and 0.
- **:277.** The measured construction clamps requested child heights
  of 50 and 350 to 100 and 300, respectively. The supplemental pinned
  and native 150-pixel control stays at 150, rather than being forced
  up to the maximum. The maximum still determines logical scroll
  extent; the measured child determines actual paint size.
- **:301.** Touch drags reach both ends of the 100–300 range, then
  both ends of the replacement 150–200 range without remounting
  the header. A separate live cross-axis comparison measures a
  prototype at widths 800, 600 and 400, yielding heights 200, 150
  and 100 in Flutter and Incular.
- **:351.** Nested touch motion reaches heights 300, 150 and 100,
  with the body still at zero after the first 150-pixel drag. The
  shared overlap handle publishes a permanent 100-pixel obstruction.
- **:401 remains partial.** The measured version preserves its
  semantics node across the 100-pixel pin threshold and moves out
  of the scrolling pane only when its paint lasts beyond its layout
  extent. Flutter additionally asserts a separately tagged render
  wrapper; the Rust semantics representation does not add that
  wrapper. The original partial status is unchanged.

The new `SliverResizingHeader::from_prototypes` accepts either optional
prototype independently and measures the actual child dry for a missing
maximum. Prototype slots have independent identities, aren't painted
or hit-tested, and aren't counted as list items. A dry-size refresh
also tracks a child rebuilt in place from 300 to 500 to 180 without
moving the viewport; it can still shrink to one pixel at offset 179.
The existing explicit numeric constructor and Incular's floating, snap and stretch options
stay available.

All 125 selected native checks passed.

The skipped nested viewport pane check reproduces independently on
the unchanged base commit; it tests accessibility reveal rectangles,
not resizing-header measurement. It remains a separate correction.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/sliver_resizing_header_test.dart \
  'SliverResizingHeader basics' \
  'SliverResizingHeader default minExtent is 0' \
  'SliverResizingHeader with identical min/max prototypes is effectively a pinned header' \
  'SliverResizingHeader default maxExtent matches the child'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/sliver_resizing_header_test.dart \
  'SliverResizingHeader overrides initial out of bounds child size' \
  'SliverResizingHeader update prototypes' \
  'SliverResizingHeader maxScrollObstructionExtent' \
  'SliverResizingHeader: presence of RenderViewport.excludeFromScrolling tag when pinned'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe resizing_header_measurement_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_sliver_resizing_header --test flutter350_sliver_prototype_extent_list \
  --test flutter350_nested_scroll_view --test flutter350_semantics_tags \
  -- --test-threads=1 --skip nested_shrink_wrapped_viewport_panes_stay_aligned_during_semantic_reveals
cargo test --locked --offline -j1 -p incular-widgets \
  --test resizing_headers --test snap_headers -- --test-threads=1
```
