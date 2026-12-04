# Flutter 3.50.0 Canvas saveLayer

This is a pinned reference probe, not native parity evidence or an original
upstream registration. Eight complete 16 × 16 straight-RGBA frames are stored
in order in `reference-probes/fixtures/canvas-save-layer/save-layer.rgba`.
The probe independently asserts decisive pixels before writing the fixture.

| Frame | Observed Flutter behavior |
| --- | --- |
| 0 | Red and green overlap inside the group. The outer alpha 128 applies once, including at the green overlap. |
| 1 | A 4 × 4 bounds hint constrains the translucent source-over group. A later white draw outside the hint remains visible after restore. |
| 2 | The same bounds also constrain an otherwise default, opaque source-over group. |
| 3 | Source blend replaces the full existing destination; red stays opaque and everything else becomes transparent. |
| 4 | With a previous hard clip, restoring an empty Source layer clears only that clip. |
| 5 | Source blend ignores the narrower bounds hint; red extends outside it and the rest of the existing clip clears. |
| 6 | Two nested alpha-128 layers apply once each. Red over blue becomes RGBA (64, 0, 191, 255). |
| 7 | A half-alpha green SourceIn color filter applies to the isolated group, not to the outer blue paint. |

Native Canvas does not yet expose a corresponding save-layer command.
Existing retained opacity, filtering, and blend groups should be reused
without adopting the wrong bounds behavior or applying alpha per child.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
INCULAR_CANVAS_SAVE_LAYER_OUTPUT=/existing/output/directory \
  bash "$r" probe canvas_save_layer_test.dart
```
