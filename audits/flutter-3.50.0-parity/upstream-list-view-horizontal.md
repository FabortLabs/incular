# Horizontal ListView touch, mirroring, and bounce

All four unchanged registrations in `widgets/list_view_horizontal_test.dart`
and the native mounted runtime comparisons passed.

- Lines 31 and 353 lay out from the physical left; lines 153 and 253
  lay out from the right. Line 353 has the same display name as line 153,
  but its actual directionality is RTL with reversal.
- Each physical direction responds to the matching signed drag, ignores
  perpendicular motion, and transitions through painted rows 1–3,
  2–4, and 3–5. Native checks compare actual row bounds and require the
  50-pixel viewport to remain centered vertically.
- After a 522-pixel pull past the trailing edge, only rows 4–5 paint at
  release. One second later the position settles at 940 pixels and rows
  3–5 again paint.
- Both physical-left fixtures actually unmount and remount the list.
  Dragging 280 and then a further 290 pixels paints four partially
  visible rows on each frame.

The event fixture uses distinct touch IDs and the original extra idle
pumps between gestures. It compares actual paint commands, not just
mounted children which may remain in the cache.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_list_view_horizontal -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/list_view_horizontal_test.dart \
  'Drag horizontally with scroll anchor at start (LTR)' 'Drag horizontally with scroll anchor at end (LTR)' \
  'Drag horizontally with scroll anchor at start (RTL)' 'Drag horizontally with scroll anchor at end (LTR)'
```
