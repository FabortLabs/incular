# ListView vertical drag windows

Both unchanged `widgets/list_view_vertical_test.dart` registrations and
the native paired runtime tests passed. The native tests send timed touch
down, move, and up events to the mounted viewport, assert the controller
offset, and identify the rows from actual paint commands.

- At :23, drags to 300 and 590 paint exactly rows 1–3 and 2–4,
  respectively. Their top edges are -10, 280, and 570 pixels. A
  horizontal gesture leaves the offset and visible rows unchanged.
- At :66, 250 pixels of leading padding initially leaves only rows
  0–1 onstage at 250 and 540 pixels. Dragging 300 pixels scrolls
  the padding out and places rows 0–2 at -50, 240, and 530 pixels.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_list_view_vertical -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/list_view_vertical_test.dart \
  'Drag vertically' 'Drag vertically'
```
