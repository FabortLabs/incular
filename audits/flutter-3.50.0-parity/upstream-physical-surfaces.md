# Physical surfaces

A non-square PhysicalModel with a circular shape uses an oval
inscribed in its full bounds, not BoxDecoration's shortest-side
circle. At 100×40, paint at (2, 20) and (98, 20) was missing.
The physical model now paints the ellipse using the existing oval
path geometry, matching the authored pinned Flutter recording. Its
fill does not become a hit surface when its child declines the hit.
BoxDecoration's independent circle behavior is unchanged.

Two pinned `widgets/physical_model_test.dart` cases pair: the model
and custom shape both lay out and paint safely when constrained to
zero area (:119, :131). The two exact originals, two authored Flutter
checks, and ten focused native cases passed.

## Changing a physical clip

Pinned :19 and :39 now pair. Changing only the clip mode keeps the
same mounted physical proxy, child element, and child render object
while changing the actual clip commands. A focused native runtime
test also switches antialiasing on and off while typing into the
same nested editor. The old code remounted that editor because
Clip.none removed its wrapper entirely.

PhysicalShape's custom path governs hits independently of whether
painting is clipped. PhysicalModel's implicit oval can clip paint
without limiting hits in the child's rectangular bounds. Both hit
cases also passed the authored pinned Flutter reference. Fourteen
focused native tests passed. This does not compare the two renderers'
shadow algorithms or edge pixels in a save-layer composition.

## Circle tangent and property propagation

The pinned `widgets/basic_test.dart:118,134` cases passed. A real
800×600 native hit test uses the same shortest-side circle centered
at (400,300), blue fill, green shadow, and elevation 2. Only
(100,300) hits the child. The other three probes, (99,300),
(100,299), and (100,301), miss even with the default Clip.none.

The separate native paint check confirms one blue circle with bounds
(100,0)–(700,600), the green shadow, and the change in the shadow
effect when elevation changes from 2 to 4 and then 0. The later
layout-sized clipper comparison below covers :118, which this
precomputed-path test did not fully compare. No shadow pixel
equivalence is claimed. All ten focused native tests passed.

## Zero-elevation overflow

The unchanged `widgets/physical_model_test.dart:70` ran with the
pinned Linux tester and regenerated its 2400 × 1800 golden. A
separate reference probe verifies the actual geometry: the
700 × 500 Row starts at (50, 50), four 602 × 14 surfaces are
centered at y = 293–307, and none introduces a clip or shadow.
The Row reports a nonfatal summary for 1,708 logical pixels of
right overflow. Incular matches that geometry and diagnostic.

The complete Vulkan capture exposed a separate paint issue:
the right-edge diagnostic label was invisible because the
translation and rotation were composed backwards. The label now
centers locally and rotates around the marker's anchor. The real
capture has 12,474 opaque red label pixels where the previous
capture had none; pinned Flutter has 14,030. A non-GPU regression
also checks the four side anchors and the local orientation of
each label. No PhysicalModel border or clip default changed.

The full raster is still different. The fix reduces differing
RGBA pixels from 318,324 to 304,010 of 4,320,000. All but 3,324
remaining differences are in the debug stripe/label band. Outside
it, the regular text differs by one physical pixel at the top
and bottom of certain glyphs. The debug stripe phase and diagnostic
text raster are not claimed equivalent. The original registration
is counted as a compared mismatch, not a match.

`replay-physical-model-overflow-linux.sh` runs this single original,
the authored geometry probe, the production wgpu readback, and the
complete RGBA comparison. It accepts a verified pre-resolved
`INCULAR_REFERENCE_PROBE_PROJECT`. The Flutter tester's embedded
font is extracted from the pinned checkout, not vendored.

### Debug stripes use the paint canvas origin

The marker gradient is positioned in its painting canvas in Flutter,
rather than restarting at the marker rectangle. The authored probe
moves the same overflowing Row from x = 10 to 18 and back. The
sample switches black → yellow → black both for layout movement
and for a paint-only translation. A nested RepaintBoundary resets
the origin and all six corresponding samples remain black.
The old wgpu result was yellow at every position.

The debug brush now accounts for its rectangle's position and the
offset to its repaint boundary. An already retained overflow
indicator refreshes when that phase changes, without remounting
the Row or emitting a duplicate warning. All 12 wgpu samples match
the pinned Flutter control, the original golden was regenerated,
and ten focused native overflow controls passed.

On the original frame this reduces the remaining differing pixels
from 304,010 to 18,538 of 4,320,000. Of those, 9,648 are the two
hard-stop lines on the stripe: the current wgpu gradient LUT blends
between the black and yellow stops on those lines. Label and body
glyph edges also still differ. The case remains a paired mismatch;
the authored movement cases do not increase the upstream count.

The general hard-stop sampler eliminates the intermediate stripe
color from that exact original. Replaying the entire frame again
reduces differing RGBA pixels from 18,538 to 8,628, of which 5,304
are inside the indicator band. The residual body and label glyph
coverage and a few compositing values stay out of the match column.

## Layout-sized shape border clippers

The exact `basic_test.dart:118` and `:134` originals passed
unchanged. `PhysicalShape` now accepts and retains a
`ShapeBorderClipper` rather than requiring the caller to precompute an
absolute path. The original absolute-path constructor input remains
supported. The border is resolved using the measured child size; the
clip, fill and both wgpu shadow masks share the resulting path.
The mounted native control checks the configured circle identity,
blue fill, green shadow and elevation by their actual paint effects.
Flutter exposes the properties on one `RenderPhysicalShape` object,
where Incular exposes the configured outline and retains composed
clip and paint render nodes. That is a paired interface difference.

The authored [Flutter resize probe](reference-probes/test/physical_shape_clipper_resize_test.dart)
moves from 100 × 40 to 40 × 100 with the same child and clipper.
The local circle bounds move from (30,0) to (0,30), preserving a
40 × 40 diameter. The pinned capture contains opaque blue at the
inside sample and zero alpha at the outside sample in both layouts.
Native matches those samples through actual wgpu Vulkan readback.
All four native clip modes also match their complete absolute-path
control images across both sizes and a return resize. Full Flutter
edge-pixel or shadow-raster equivalence is not claimed. Ten retained
native cases and the focused wgpu test passed.

### Equal outlines do not invalidate a retained picture

Pinned `RenderPhysicalShape shape change triggers repaint` passed
unchanged. The [authored Flutter probe](reference-probes/test/equal_physical_shape_clippers_test.dart)
also replaces the circle with a separately allocated but equal circle.
It does not mark the surface for paint; a stadium or a changed text
direction does require a new clip. The native replacement previously
incremented the mounted paint counter from 8 to 10 despite producing
the same commands. Comparing built-in shape values after an identity
fast path now keeps the counter at 8; a stadium still paints a
different outline. Custom shapes without declared value equality
continue to compare by identity. Both pinned cases and 27 focused
native checks passed, including the wgpu resize readback.

### Live custom clippers

The [authored Flutter probe](reference-probes/test/physical_shape_live_reclip_test.dart)
moves a clipped 20-pixel strip from x=0 to x=40 by notifying the
clipper. It inverts the opaque-blue and transparent samples at x=10
and x=50, moves the input target with the paint, and lays out no child
again. `PhysicalShape::from_custom_clipper` now supports the same
notification using one shared path for the clip and its painters.
Native wgpu readback checks all four pixels, the mounted child and
the unchanged layout count. A separate native case replaces the
clipper and changes the color: when the delegate declines reclipping,
both paint and hits keep the existing outline until the box resizes.
The pinned probe and 25 focused native checks passed. This authored
follow-up adds no registration credit.

The elevated live-clip follow-up moves the outline x=8 → 42 → 8
inside a 72 × 52 capture at elevation 4. Both Flutter and wgpu
move a nontransparent shadow-only sample to the current outline
while leaving the old sample transparent. The wgpu frames also
match their complete independent absolute-path controls with
`AntiAliasWithSaveLayer`, proving that neither ambient nor spot
mask stays at the previous position. The two pinned cases and three
focused wgpu tests passed; the shadow kernels are not compared
pixel-for-pixel across renderers.

### Live reclip keeps a focused editor connected

A real pointer tap focuses the editor while its first word is inside
the original clip. A clip notification then moves the hit region
away without remounting the editor, clearing the selected range, or
hiding or replacing the keyboard client. The same Backspace edits
the selected characters in `draft` to leave `dft` in both engines.
The [pinned Flutter probe](reference-probes/test/live_physical_editor_focus_test.dart)
and five focused native cases passed. This checks the framework's
input connection, not a physical IME.

The focus fixture also runs from both sides in LTR and RTL. After an
explicit blur, a tap at the same now-clipped point cannot focus the
editor. Returning the clip to its initial position allows the first
tap on the next frame to reopen input with the same mounted editor.
Both Flutter variants and five focused native checks passed.

### A childless shape must not draw

The [pinned capture](reference-probes/test/physical_shape_without_child_test.dart)
keeps a 60 × 40 elevated physical shape mounted while adding and
removing its child. Flutter keeps the tight layout size throughout
but paints blue and casts a shadow only when the child is present.
The old Incular builder substituted a shrink box for an absent child.
Tight constraints gave that box the full size, and the wgpu capture
incorrectly showed opaque blue at the center.

The optional child now controls whether the surface is painted. The
same retained shape keeps its layout size, but has no hit, fill, or
shadow without a child. All pixels are transparent before addition
and after removal; the center is opaque blue with a real child.
The authored capture does not add an upstream registration.

The original zero-area case and 31 focused native tests passed,
including all four required wgpu captures.

### PhysicalModel also accepts an omitted child

The same pinned capture now checks PhysicalModel. With no child, it
keeps its 60 × 40 tight size and paints nothing. A separate loose
constraint fixture has a 7 × 9 minimum, and that is the size the
childless model takes, rather than its 100 × 40 maximum.

The native builder now accepts this state without a fake child.
Adding and removing the real child keeps the same shape identity;
the actual wgpu capture switches from transparent to blue and back.
The existing constructor still requires a supplied child. Incular's
optional `.transition()` wrapper preserves the absent child rather
than substituting a paintable box. This revisits the already-paired
zero-area original with a genuinely omitted child, and does not add
a registration.

The original, three authored Flutter variants, and 52 focused native
checks passed, including five required wgpu captures.

### Removing a focused child closes its input connection

The [pinned focus probe](reference-probes/test/removed_physical_editor_focus_test.dart)
compares both surface types. Removing the actual editable child
retains the surface, drops the editor's focus, and clears the active
keyboard client exactly once. Input while the editor is absent does
not change its text. Restoring the child leaves it unfocused until
the first tap, which connects the new editor. The native test checks
both the retired and new client IDs. Both Flutter variants and 13
focused native checks passed. This authored framework test does not
add a registration or exercise a device keyboard.
