# Full viewport overscroll stretch: matrix and shader differ

The pinned Flutter 3.50.0 `widgets/stretch_effect_test.dart:21` reached
the shader-only case in the reference engine. The upstream Gold image is
not present in the pinned checkout: an untouched run failed on the
missing PNG, so the upstream golden is not certified here. A fresh
capture from the unchanged original reproduced pixel-for-pixel locally on
a second run. Its first frame paints 50 opaque red rows while the
fragment program is still loading.

A separate pinned probe warms that same fragment program and changes
stretch from zero to one on the same mounted subtree. It measures a
full 800 × 600 capture with a 141-row opaque red band, checking both
edges and the middle. This verifies the real shader applies to the
entire viewport even though the red child is only 50 pixels high.

Incular's actual Vulkan/wgpu output for the same scene is also
800 × 600. At zero strength, the 50-pixel band matches the reference
cold frame. The current matrix fallback doubles the band: at strength
one, y=98 is opaque, y=99 has alpha 191, and y=100 is transparent.
That is not the nonlinear shader result. No renderer was changed, and
this original is kept partial rather than counted as paired. The
reference shader flag applies to the pinned Flutter executable only.

The committed Flutter probe is
`reference-probes/test/stretch_filter_viewport_probe_test.dart`; run it
with the pinned Flutter SDK and `flutter test --enable-impeller` in a
prepared Linux probe project. Run the native test with the Vulkan wgpu
backend and `INCULAR_WGPU_REQUIRE_GPU=1`.

## Shader geometry in both directions

The expanded pinned probe now checks every pixel of the viewport
centerline at three strengths for both physical directions of both
axes. The 50-pixel input band becomes 71, 94 and 141 pixels on a
600-pixel vertical axis, and 72, 95 and 144 on an 800-pixel horizontal
axis. Negative strength produces the same length from the opposite
edge. The red-to-transparent edge is a hard transition at the
measured pixel centers. Actual taps at distance 60 are outside the
original hit target even though the shader paints red there; taps at
distance 30 still reach the same retained widget. Both authored
pinned tests passed. Native nonlinear filtering remains open.

The retained wgpu filter primitive now matches those band lengths on
both axes and signs, at every tested centerline pixel. At strength
zero the filter emits no isolated stage. Strength-only updates reuse
the source generation instead of repainting it. A second actual GPU
test rotates and crops the source's viewport; the crop and whole
scene agree on every overlapping pixel. These are layer-level
readbacks, not yet a mounted widget or hit-test claim.
