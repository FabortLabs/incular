# SliverPrototypeExtentList: lazy rows, resizing and hidden prototype

All seven original registrations in
`widgets/sliver_prototype_item_extent_test.dart` ran unchanged on pinned
Flutter 3.50.0. The native suite mounts the retained list and checks
paint commands, layout bounds, and touch-driven scrolling. It does not
count a cache-only row as visible.

- **:49 and :76, counted builders.** With 20 and 8 rows, the 600 px
  viewport paints exactly six rows of height 100 at offsets 0 through
  500. The builder visits only nearby cache indices and never exceeds
  the declared count.
- **:101 and :127, scrolling.** Starting at zero, the 800×600 viewport
  initially paints six vertical or eight horizontal 100 px rows. The
  mounted tests send the original 200 px touch motion at 5,000 px/s and
  settle on the exact 1,400 px (rows 14–19) or 1,200 px (rows 12–19)
  trailing extent. Bounds agree on both axes.
- **:153, retained update.** When the same list changes its prototype
  height from 60 to 120 and back to 60, it paints 10, 5 and 10 rows.
  The exact maximum scroll offsets are 0, 600 and 0.
- **:179, shared declaration.** A locally keyed widget can be supplied as
  both prototype and first row. Previously Incular rejected it as a
  duplicate sibling key. The prototype's own key now lives outside the
  row key scope. The shared widget is mounted and laid out twice, but
  only the visible row paints. Ordinary duplicate keys within the row
  scope and global-key uniqueness rules are unchanged.
- **:211, paint transform.** Flutter's sliver adaptor returns a zero
  matrix for a child with no painted placement (the prototype or a
  kept-alive row parked outside cache). Incular previously returned
  identity for the laid-out prototype. Both the full paint matrix and
  the direct child transform now zero, without removing its measured
  size. A cached laid-out row still has its ordinary offset; a relative
  transform from the prototype to itself still returns identity.

The public Rust `builder` accepts a known count or a nullable row source
and installs the standard sliver delegate wrappers. `list` accepts
explicit children, and `delegate` uses the existing typed wrapping and
key-remapping controls. The original counted, unwrapped `new` remains
source-compatible. A separate native control checks the first `None`
ends the sequence without probing farther, and that the explicit list
has the same mounted layout and scroll extent.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/sliver_prototype_item_extent_test.dart \
  'SliverPrototypeExtentList.builder test' 'SliverPrototypeExtentList.builder test' \
  'SliverPrototypeExtentList vertical scrolling basics' \
  'SliverPrototypeExtentList horizontal scrolling basics' \
  'SliverPrototypeExtentList change the prototype item'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/sliver_prototype_item_extent_test.dart \
  'SliverPrototypeExtentList first item is also the prototype' \
  'SliverPrototypeExtentList prototypeItem paint transform is zero.'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_sliver_prototype_extent_list --test flutter350_prototype_extent \
  --test flutter350_fixed_keep_alive --test flutter_sliver_keep_alive_parity \
  --test flutter_fitted_box_geometry_parity --test flutter_transform_pivot_geometry_parity \
  -- --test-threads=1
```
