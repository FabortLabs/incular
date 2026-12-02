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

## Beveled ShapeDecoration images

All eleven dynamic elevations under the unchanged :229 registration
passed after regenerating the [pinned fixtures](reference-probes/fixtures/shape-shadow/README.md).
The native test replays the exact three input shadows for each nonzero
fixture (offset, spread, blur and color) on the same 100 × 100 beveled
shape and 150 px margins, comparing actual 400 × 400 WGPU readbacks.
Zero elevation is exactly transparent. In the ten nonzero cases the
largest alpha error is 4/255, with 72–3,238 differences in nonzero
coverage depending on the radius. The coverage differences are therefore
limited to low-alpha fringes. The highest elevation changes 22,014
pixels and has summed absolute alpha error 26,415 out of 40,800,000.
The harness enforces the maximum alpha and footprint bounds. This
is one dynamic paired mismatch, not eleven registration credits.
No production code changed in this batch.

## Physical model and path shadows

The model's unchanged :241 original and all eleven expansions of :294
passed against [thirteen locally generated pinned images](reference-probes/fixtures/physical-shadow/README.md).
Flutter uses a centered stroke of twice the elevation in debug shadow
mode for physical models and paths, unlike the debug fill masks used
by BoxDecoration. The native runtime now supports this physical mode:
the retained model switches between one 18 px stroke and its ordinary
blurred shadow without changing its blue surface, layout or child
identity. Both toggles back to hard mode restore the same pixels.

The WGPU hard-model image matches all 160,000 pixels. The ordinary
model differs in 16,928 pixels (maximum channel error 106): its
single-offset Gaussian does not reproduce the directional ambient
and spot lights. The shaped zero-elevation fill differs in 56 pixels
by no more than one channel step. At elevation 24, the normal shadow
differs in 54,999 pixels (maximum channel error 115). The native path
fixture separately confirms that each nonzero shape can use the proper
(2 \times \text{elevation}) debug stroke without changing its green fill.
The normal-mode results are paired mismatches, not equivalent shadows.

All focused BoxDecoration, ShapeDecoration and physical-shadow WGPU
harness tests passed with a required Vulkan backend.
