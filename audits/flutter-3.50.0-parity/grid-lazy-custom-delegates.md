# Lazy regular-grid child delegates

These authored checks compare both `GridView.custom` and a regular
`SliverGrid` inside a custom scroll view. Each receives a separate
child delegate. In a single-column, 100-pixel grid with a 600-pixel
viewport:

- No children are requested while building the descriptor. With no
  declared count, first layout calls 0–8 and reports an open end.
  Jumping to 600 calls through the first missing tile, index 12,
  and updates the maximum to 600.
- A declared count of 42 can still end at index 4. Layout requests
  0–4 and publishes zero scroll range. Fixed tile geometry overrides
  the 300-pixel height requested by a child.
- With an application-supplied key lookup, moving tile 1 from the
  first position to the last position in a two-column grid moves the
  same element from (0, 0) to (400, 100) on both constructor paths.

The older constructors requested all 13 children while trying to
prove the uncounted source's length. These regular layouts now pass
the count hint and nullable builder through to rendering. Static
delegates without an app-supplied key lookup keep their regular row
packing. The separate arbitrary geometry callback is not part of this
comparison.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_grid_lazy_custom_delegates -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe grid_lazy_custom_delegates_test.dart
```
