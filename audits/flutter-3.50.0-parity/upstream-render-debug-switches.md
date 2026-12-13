# Rendering debug flags and opacity placement

The five selected original Linux tests in `rendering/debug_test.dart`
passed unchanged at the pinned Flutter revision.

- **:203, paired.** Flutter lays out a 20×20 black box under a repaint
  boundary and a half-opaque group, then paints at (40, 40) with debug
  opacity disabled. The retained opacity layer reports that offset.
  Incular's equivalent mounted subtree emits a real black draw; its
  composed retained picture occupies exactly (40, 40, 20, 20). Calling
  the bypass before its first frame does not introduce an opacity push.
  Restoring opacity retains the same layer and location with the normal
  128/255 group. Incular stores positioning as a separate retained
  transform rather than as a property on the opacity node.
- **:224, :230, :236 and :242, paired.** For each actual setting
  individually, the runtime's guard rejects layout profiling and the
  clip, physical-shape and opacity diagnostic switches using the same
  caller-supplied reason. It succeeds with defaults and after reset;
  a typed variant also identifies the active flags. Resetting one
  setting does not hide another. The guard has no render or scheduling
  side effects. Existing retained scene comparisons confirm the real
  clip and opacity bypasses and that physical shapes retain paint in
  pinned Flutter and Incular.
- The flag at **:224** generates actual nested TRACE spans on layout
  traversal, with widget name, render identity, constraints and cache
  status. The native test observes a real layout after resize, then a
  cached traversal with unchanged constraints. Profiling does not
  invalidate layout or request a frame. It stops collecting on reset.
- Incular deliberately keeps these settings per runtime: a second view
  neither emits layout spans nor fails the assertion when only the first
  has enabled a switch. The guard covers installed render options rather
  than claiming unrelated Flutter-only settings. Native trace subscribers
  replace Flutter's Dart timeline; release builds do not enable these
  debug switches.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream rendering/debug_test.dart \
  'debugDisableOpacity keeps things in the right spot' \
  'debugAssertAllRenderVarsUnset warns when debugProfileLayoutsEnabled set' \
  'debugAssertAllRenderVarsUnset warns when debugDisableClipLayers set' \
  'debugAssertAllRenderVarsUnset warns when debugDisablePhysicalShapeLayers set' \
  'debugAssertAllRenderVarsUnset warns when debugDisableOpacityLayers set'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_debug_opacity --test flutter350_debug_clip_bypass \
  --test flutter350_debug_physical_shape_flag --test flutter350_render_debug_guard \
  --test flutter350_render_layout_profile -- --test-threads=1
```
