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
- **:224, :230 and :236, reference passed and native comparison open.**
  Flutter's process-wide `debugAssertAllRenderVarsUnset` raises an error
  for enabled layout profiling, clip-layer bypass or the physical-shape
  diagnostic flag. Native render options are not represented by this
  global preflight guard. This does not establish equivalent diagnostics
  or paint for any of those three flags.
- **:242, partial.** Flutter catches the global opacity bypass flag with
  the same guard. The native test enables bypass in only one of two
  simultaneous views: the other retains the default group opacity and
  normal bounds. This verifies an isolation alternative, not the global
  warning.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream rendering/debug_test.dart \
  'debugDisableOpacity keeps things in the right spot' \
  'debugAssertAllRenderVarsUnset warns when debugProfileLayoutsEnabled set' \
  'debugAssertAllRenderVarsUnset warns when debugDisableClipLayers set' \
  'debugAssertAllRenderVarsUnset warns when debugDisablePhysicalShapeLayers set' \
  'debugAssertAllRenderVarsUnset warns when debugDisableOpacityLayers set'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_debug_opacity -- --test-threads=1
```
