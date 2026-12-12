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

The initial Vulkan/wgpu output for the same scene is also
800 × 600. At zero strength, the 50-pixel band matches the reference
cold frame. The current matrix fallback doubles the band: at strength
one, y=98 is opaque, y=99 has alpha 191, and y=100 is transparent.
That is not the nonlinear shader result. No renderer was changed, and
this original was initially kept partial rather than counted as paired. The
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
pinned tests passed before the native implementation below landed.

The retained wgpu filter primitive now matches those band lengths on
both axes and signs, at every tested centerline pixel. At strength
zero the filter emits no isolated stage. Strength-only updates reuse
the source generation instead of repainting it. A second actual GPU
test rotates and crops the source's viewport; the crop and whole
scene agree on every overlapping pixel. These are layer-level
readbacks, not yet a mounted widget or hit-test claim.

## Mounted nonlinear stretch on wgpu

The mounted widget now uses the retained nonlinear paint stage when
the shader path is selected. Android and iOS select it by default;
other targets keep the established transform fallback and may select
the shader explicitly. No Incular renderer was replaced. The focused
rendering run was Linux Vulkan with a required wgpu device; it does
not certify Android or iOS hardware behavior.

The original short-strip scene is now paired at all 480,000 pixels
of its native 800 × 600 capture. The pinned exact cold fixture
produced 50 red rows while its shader was loading. Wgpu constructs
its shader on demand and paints 141 red rows in the first submitted
frame, byte-identical to the warmed pinned 1× capture. The original
is a paired cold-start difference, not a match to the initial golden.

Actual gesture tests tap at 60 px and 30 px in both directions of
both axes. The first tap is visibly inside the stretched ink but does
not fire; the second reaches the same retained detector, exactly as
on the pinned shader path. Changing only strength adds no layout or
source paint. Changing viewport height recalculates the effect from
the new size. A real overscroll pull stretches pixels without moving
the scroll offset; release restores the complete rest frame.
All five focused mounted GPU tests passed, including both desktop
fallback checks.

## Stretch selected by ScrollBehavior

Ordinary scroll views previously used the matrix fallback even when
their explicit indicator would choose the nonlinear filter. Both
paths now use the same platform default and allow explicit opt-in
or out. The neutrality of the default ScrollBehavior is unchanged:
Android and Fuchsia still select glow unless stretch is requested.

Six mounted 800 × 600 scenes used real pointer down, drag, and
release events. The explicitly wrapped CustomScrollView was the
control. Both an ordinary CustomScrollView and a
SingleChildScrollView using the inherited stretch policy produced
exactly the control's 480,000 RGBA pixels, with hard clip or no
clip. The explicitly wrapped single-child variant also matched.
The controller stayed at zero during the clamped pull; release
restored each scene's complete rest frame and stopped emitting the
effect. The viewport owns the nonlinear effect layer outside the scroll
translation, and does not use that shader for hit testing or semantics.
This is Linux Vulkan evidence, not an Android device run or new
upstream registration credit.

### Replacing a live inherited indicator

A neutral pinned Flutter ScrollBehavior switches its standard
stretch and glow decorations while a real finger drag is held.
Both orders clear the retired decoration immediately. Releasing
under the replacement and then returning to the original kind
leaves the complete 800 × 600 rest frame unchanged. The keyed
scrolling child stays mounted and the offset stays zero.

The native replay found two separate faults: a decoration-only
update did not refresh the existing subscription, and refreshing
it without replacing the indicator resurrected a held stretch.
After the first correction, the restoration frame still painted
52 red rows instead of 50. The replacement now retires the old
listener and animation, requests removal of any recorded glow
ink, and leaves the scroll position and keyed child alone. In
both switch directions, the real Vulkan/wgpu rest frame agrees
with its baseline at all 480,000 pixels. Switching only between
shader and matrix preserves the live pull on the same indicator.
This authored lifecycle check adds no upstream registration credit.


## Hit geometry during the matrix fallback

The authored pinned Flutter probe checks a two-pixel-wide real tap
target inside each of a single-child scroller, a sliver viewport and
a two-axis scroller. After the finger releases, the still-visible
matrix stretch displaces the target beyond its original box. A tap
at its painted center reports child-local coordinates (1, 12.5).
A fresh fixture tapped at the resting center reports no action.

The native single-child baseline visibly painted the displaced
target but missed the tap. Native hit testing now reads the actual
committed matrix stage, rather than the next spring sample or the
unscaled scroll offset. Across all three mounted native viewports
the effective child geometry and painted bounds agree, the painted
center receives the tap at the same local coordinates, and the old
center remains inert. The scrollable's own surface and the nonlinear
shader's paint-only hit policy are unchanged. All six pinned cases
and 84 focused native scrollbar, edge and memory tests passed.
Ten required Vulkan WGPU checks also passed, including the nonlinear
shader's stationary hit target and the mixed grid raster comparisons.
This authored fixture adds no upstream registration credit.

The same six controls also compare the labeled target's published
accessibility bounds with the painted rectangle. Flutter's semantic
root is at 3× device scale, so the comparison converts its full
ancestor-transformed bounds back to logical pixels. The mounted
native semantic node follows the same displaced rectangle and exact
size in all three viewport kinds. This is a retained semantics-tree
comparison, not a native screen-reader device test.

A separate stationary-mouse probe observes exactly one enter when the
held touch releases over the matrix-displaced target, and one exit as
the spring restores its resting bounds. Both callbacks retain the same
global mouse point and a target-local point inside the two-pixel
width. No mouse move creates either callback. The native shader
control emits neither event at that point. The pinned probe and 23
focused native mouse and hover tests passed. No production code or
upstream count changed.
