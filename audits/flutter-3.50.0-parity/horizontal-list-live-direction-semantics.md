# Changing a retained horizontal list from LTR to RTL

This is an authored comparison, not an upstream registration. Both sides
keep the same keyed list, attached controller position, and semantic
node when only ambient text direction changes. At the trailing offset
of 940 pixels, the rendered left edges of rows 3–5 change from
`[-70, 220, 510]` to `[580, 290, 0]`.

**Intentional difference:** the pinned Flutter revision leaves its old
`scrollRight` swipe action published after the direction-only change.
That action no longer moves the viewport. Changing pixels to 939 and
then back to 940 republishes the proper `scrollLeft` action. Its handler
moves the offset to 300.

Incular keeps the correct accessibility action available immediately.
The same AccessKit node withdraws its old `ScrollLeft` arrow and
advertises `ScrollRight`, using AccessKit's viewport-motion convention
rather than Flutter's content-swipe names. Dispatch rejects the stale
request; the new projected action really moves the viewport from
940 to 300 with no intervening position change. We retain this behavior
instead of reproducing the pinned stale action.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_horizontal_list_live_direction_semantics -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe horizontal_list_live_direction_semantics_test.dart
```
