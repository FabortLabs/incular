# Legacy physical-shape debug flag

The original pinned Flutter `foundation/service_extensions_test.dart:1151`
passes the default-off value, read-without-frame, and on/off scheduling
checks. In the pinned framework source, the rendering binding changes
the flag and schedules a frame. The only other behavioral reader is the
global debug-variable reset assertion. Neither physical widget's paint
path consults the flag. Its historical comments about suppressing shadows
do not describe the behavior of this revision.

An authored Flutter test recreates both a real elevated circular
PhysicalModel and a PhysicalShape with a circular ShapeBorder clipper.
It verifies a visible shadow outside the child's square, the red child
at the center, and the absence of a red pixel at the clipped corner.
Whole captured images are byte-identical with the flag off, then on,
then off again. Incular's typed flag likewise leaves the shadow and clip
commands present and unchanged, with no layout or repaint. A change
requests one frame; an unchanged write requests none. It is runtime-local
in debug builds and inert in release builds. The native check verifies
the control's effect, not equality between Flutter and WGPU shadow kernels.

The original registration is partial because it also tests Dart VM
extension transport and process-global state. Neither API changes normal
physical widget defaults or disables their real effects.

```sh
bash audits/flutter-3.50.0-parity/run-service-extension-reference-linux.sh \
  'Service extensions - debugDisablePhysicalShapeLayers'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh \
  probe debug_physical_layer_pixels_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_debug_physical_shape_flag --test flutter350_physical_focus \
  --test flutter350_debug_clip_bypass -- --test-threads=1
```
