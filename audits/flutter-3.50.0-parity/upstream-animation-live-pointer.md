# Live test pointer indicators

Baseline: Flutter framework `ab2912035e160d9cad6306df307576da6128ebdb`.

| Original registration | Disposition | Evidence |
| --- | --- | --- |
| `animation/live_binding_test.dart:21` | Reference skipped | Pinned source unconditionally sets `skip: true` for a known flake. It is not a native pass or failure. |
| `animation/live_binding_test.dart:80` | Reference passed, Incular open | The unchanged fixture passed with its shipped `LiveBinding.press.animation.2.png` on the Linux Flutter tester. It checks both event routing and real overlay pixels with a 300×300 test surface. |

The active case starts a pointer at (130, 120) inside a black tap target and
then adds a second contact outside it and moves the first pointer away.
The overlay records both contacts independently of which widget handled the
event. Flutter's live tester paints each crosshair at the recorded
view-coordinate position: radius 5% of the shortest view side, line width
one-tenth of the radius, and arms reaching twice the radius. Released records
fade on two subsequent paints and are removed. These are test-surface
diagnostics, not production touch decorations.

The native animation-sheet test exercises actual capture and readback, but
does not hook pointer records into a live test view; ordinary native pointer
routing or drawing a synthetic crosshair does not demonstrate parity.
Neither registration adds paired credit.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  animation/live_binding_test.dart \
  'Should show event indicator for pointer events with setSurfaceSize'
```
