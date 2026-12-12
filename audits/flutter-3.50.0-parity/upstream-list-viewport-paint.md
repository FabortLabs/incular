# Paint windows in ListView and mixed slivers

Three unchanged registrations in `widgets/list_view_viewporting_test.dart`
pass on Flutter at the pinned revision. All three native counterparts
also pass. They inspect actual retained draw commands, not just which
elements were built or how their bounds were computed.

- **Hidden cached children (:454).** In a 200-pixel viewport starting
  at offset 300, all six variable-height children are present in the
  500-pixel cache. Only the two intersecting the paint window emit text.
- **Partially scrolled leading sliver (:486).** After offset 120,
  a 250-pixel adapter occupies the first 130 pixels of the centered
  500-pixel viewport. The next sliver starts at y=180 in view space.
  Nine full 40-pixel rows and one partial row draw their paragraphs.
  The 100-pixel item extent from the reference's ListView constructor
  is not reused: it supplies only its child delegate to SliverList.
- **Horizontal right-to-left (:517).** Four 200-pixel tiles paint:
  two of each alternating color, at x=600, 400, 200, and 0 in
  logical child order. The cached trailing content does not paint.

The native Latin, single-style text fixtures each produce one nonempty
glyph run per painted paragraph.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/list_view_viewporting_test.dart \
  'ListView should not paint hidden children' 'ListView should paint with offset' 'ListView should paint with rtl'
cargo test --locked --offline -j1 -p incular-runtime --test flutter350_list_viewport_paint -- --test-threads=1
```
