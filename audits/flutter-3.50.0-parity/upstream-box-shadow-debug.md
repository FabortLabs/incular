# BoxDecoration shadow debug toggle

The unchanged `widgets/shadow_test.dart:182` test passed after
[generating the two pinned images](reference-probes/fixtures/box-shadow/README.md)
locally. Contrary to its name, Flutter's debug switch does not remove
BoxDecoration shadows: it removes their blur filter, keeping the
offset, spread, geometry, color and blend.

Incular now exposes that behavior for BoxDecoration per mounted runtime
in debug builds. Only box-shadow painters subscribe to the switch.
On one retained mount, the native test verifies zero blur stages with
the flag set, three blur stages after clearing it, and pixel-identity
with the first hard-shadow frame when the flag is restored. The child
element and layout bounds do not change.

The `box_shadow_debug_golden` harness passed with actual WGPU Vulkan
readback. Hard shadows match all 40,000 RGBA pixels. The blurred image
has no coverage differences, but 3,110 pixels differ by at most 2/255
in alpha, so this is a paired mismatch rather than pixel-exact parity.
The test enforces identical support, exact hard shadows and the
measured two-step alpha bound. The switch does not claim to control
ShapeDecoration or physical-layer shadows.
