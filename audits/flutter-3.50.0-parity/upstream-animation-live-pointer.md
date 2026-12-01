# Live test pointer indicators

Baseline: Flutter framework `ab2912035e160d9cad6306df307576da6128ebdb`.

| Original registration | Disposition | Evidence |
| --- | --- | --- |
| `animation/live_binding_test.dart:21` | Reference skipped | Pinned source unconditionally sets `skip: true` for a known flake. It is not a native pass or failure. |
| `animation/live_binding_test.dart:80` | Paired raster difference | The unchanged fixture passed on the Linux Flutter tester. Its separately generated 1200×600 sheet was checked against actual WGPU captures from the same 300×300 test surface and 200×200 crop. |

The active case starts a pointer at (130, 120) inside a black tap target and
then adds a second contact outside it and moves the first pointer away.
The overlay records both contacts independently of which widget handled the
event. Flutter's live tester paints each crosshair at the recorded
view-coordinate position: radius 5% of the shortest view side, line width
one-tenth of the radius, and arms reaching twice the radius. Released records
fade on two subsequent paints and are removed. These are test-surface
diagnostics, not production touch decorations.

The opt-in Incular parity harness forwards the same test contacts into a
real mounted Runtime before recording the overlay. The first contact
fires the target callback at (130,120); the second does not. Actual WGPU
pixels follow both contacts, update independently when the first moves
to (180,170), and fade monotonically as alpha goes to 170, 85, and zero.

The independently generated pinned Flutter PNG and WGPU agree on overlay
visibility, bounds within one physical pixel, and the fade at measured
points. In the 200×200 cells, the active, moving, first-release, and
second-release stages differ at 418, 836, 428, and 391 touched pixels
respectively. Incular does not reproduce Flutter's exact stroke
rasterization and compositing. With no active records, neither output
contains an indicator. :80 is therefore a paired difference, not a
byte-identical golden match.

```sh
bash audits/flutter-3.50.0-parity/replay-original-live-pointer-linux.sh
```
