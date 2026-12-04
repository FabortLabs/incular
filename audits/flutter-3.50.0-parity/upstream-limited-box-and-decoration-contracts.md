# LimitedBox axis limits and BoxDecoration blend contracts

Pinned Flutter 3.50.0 `ab2912035e`; unchanged Incular production `c647cb85`.

LimitedBox geometry matches the exact width-only and height-only
unbounded-axis cases (:59, :75). Both unbounded axes and the two
childless layouts also match, including the meaningful fields in the
[retained diagnostic comparison](#retained-constraint-diagnostics).
See `flutter_limited_box_geometry_parity`.

Two original BoxDecoration registrations passed. Self-interpolation
(:63) was rechecked on the same decoration instance with an explicit
filled Multiply blend in both frameworks. Flutter preserves it,
Incular loses it at the midpoint (the distinct-endpoint and distinct
blend controls pass). Original equality (:187) can only be partially
compared with the Rust blend enum; the scoped distinct modes remain
distinguishable in the interpolation controls. A separate pinned
fixture also verifies an image-only decoration with a background blend
fails Flutter debug validation while Rust accepts it. Color plus image
plus blend, image alone, and empty-fill controls agree. This is public
value/validation behavior, not a raster claim. See
`flutter350_box_decoration_contracts` and
`box_decoration_contracts_test.dart`.

## BoxDecoration clip and hit geometry

Pinned original registrations at `painting/box_decoration_test.dart:154,166,177`
and all their sample points match. On a 100×20 box the circular clip is
centered at (50,10) with radius 10, not an ellipse covering the full box.
The hit test includes the top and left tangencies inside the box; the
rounded clip excludes the sampled corners. A separate Rust control
compares translated, scaled-down elliptical corner geometry for clipping
and hits. All 11 focused Rust tests and all three named Flutter originals
passed on Linux. These are geometry checks, not painted pixel comparisons.

## Container decoration and child clips

The typed builder previously dropped an explicit plain fill. The same
40×40 declaration via the fluent constructor painted it. The Rust regression
failed for the builder before the fix; afterward both constructors emit the
same full-size fill with no child. A pinned, authored Flutter sample checks
the center pixel with that decoration and no child.

The clip regression additionally showed a 100×60 circular Container clipping
its child to a 100×60 rectangle, and a child clip wrapping the 110×110 outer
box including its margin and blurred decoration shadow. With the repair, an
explicit BoxDecoration clips only its padded child. The 100×60 case has a
centered 60×60 circle; the retained shadow command precedes the 50×50 child
clip even when there is a 30-pixel outer margin. Without opt-in clipping,
the child still paints outside the circular outline. The simpler Incular shorthand without a
BoxDecoration retains its outer clipping behavior.

The pinned authored probe passes at both selected circle pixels with and
without clipping. Exact original Flutter registrations at
widgets/container_test.dart:608 and :621 now pair: the opt-out mounts no
ClipPath and emits no clip, while the explicit hard-edge opt-in mounts one
ClipPath. The render layer still takes the analytic rounded-rectangle path
for the decoration. A separate mounted ClipPath keeps the same render
identity while its delegate switches between rectangle, rounded rectangle,
oval, and an arbitrary path, then back to rectangle. Thirty-three selected
native decoration, clipper, and hit-test checks passed.

See the WGPU comparisons below for both actual clip isolation and
measured boundary differences on the original :767 golden.

## BoxDecoration blend equality and validation repair

The exact equality registration at `painting/box_decoration_test.dart:187`
now pairs transparent-color decorations using the actual Color and
Difference blend modes. The image-only validity and self-interpolation
regressions were reproduced in Rust, then fixed. An image does not make a
background blend valid without a fill or gradient. Interpolating a
decoration with itself preserves the blend; distinct instances with the
same value still interpolate normally. The blend is absent at the
midpoint for those distinct instances.

The original identity registration (:63) remains partial: the Rust
value-returning API preserves the full value on self-interpolation but
does not provide Flutter's nullable inputs or return the identical object.
All 18 focused Rust tests, two exact pinned originals, and four authored
Flutter value/validation cases passed. No raster claim.

## Container decoration hit testing

All four tap results from pinned `widgets/container_test.dart:666` now
match: a background decoration, a foreground decoration, and a color
each activate an enclosing default gesture detector; a padded, centered,
rotated layout-only Container does not. Prior Rust failed to activate a
foreground decoration and a shape-only circle at its center.

Decoration hit testing now checks local geometry after children get the
first chance to accept a hit. The separate circle probes hit the center
but not the side of the box for an empty decoration. A painted child can
still take a side tap unless child clipping is explicitly enabled. The
rounded corner control rejects the top-left point. The exact Flutter
registration, three authored Flutter probes, and 33 focused Rust tests
passed. The new behavior is not a raster comparison.

## Childless and zero-area Container layout

Flutter drops the Align when a childless Container has no tight explicit
constraint. This was verified structurally against the mounted Incular tree;
an extra control verifies that tight explicit sizing still keeps the Align.
The childless width-only probe now reports 40×60 in loose 100×60 bounds,
where Incular previously reported 40×0. Bounded axes fill available space;
an unbounded axis keeps its parent's finite minimum. The exact vertical
ListView case completes successfully with a 100×0 child, and the two
zero-area decoration cases also complete at 0×0.

All four exact original Flutter cases at `widgets/container_test.dart:558,
730,792,806`, all four authored Flutter samples, and 24 focused Rust tests
passed. The original zero-area assertions only check size and successful
layout, not rendered text in an empty area.

## Container transform alignment

The original `widgets/container_test.dart:567` pairs all four unchanged
layout corners of the 100×100 Container placed at (100,100). Authored
comparisons also measure the transformed child at scale 0.5: (150,125)
for center-right, (100,125) for RTL center-end, and (100,100) with no pivot.
The child stays laid out at 100×100 and paints in a 50×50 box. The retained
Rust control changes Directionality while mounted. All 18 focused Rust
tests, the exact Flutter original, and five authored Flutter probes passed.

## Directional decoration reference baseline

Both pinned originals at `box_decoration_test.dart:85,134` passed.
The directional radius original includes both clip drawing and corner
hit-test samples. The directional gradient original only observes the
drawn rectangle, so a separate authored raster probe pins the actual
color direction on a retained `DecoratedBox`. Red dominates the left
sample and blue the right in fresh LTR. Switching only to RTL at the
same 100×40 rectangle keeps those colors. A resize to 120×40 or a new
RTL painter swaps them. This is a retained shader-cache behavior in
Flutter 3.50.0, not a general rule for directional gradient resolution.
No equivalent mounted Incular gradient or radius behavior is claimed yet.

## Directional corner painting and hits

Pinned `box_decoration_test.dart:85` now pairs. A top-start radius of
100 maps to the left in LTR and right in RTL on the same 1000×1000
rectangle. Both implementations exclude the sample 10 pixels from
the rounded corner and include its square-corner counterpart. The
retained Rust test reuses the original widget, flips direction and
flips back, then checks paint commands and actual tap delivery through
both DecoratedBox and Container. A separate control resolves mixed
physical and logical radii after interpolation. Fifteen focused Rust
checks passed. The directional gradient baseline remains separate.

## Aligned linear gradients

Pinned `box_decoration_test.dart:134` now pairs. Incular renders the same
1000×1000 square-corner fill, resolving RTL center-start to (1000,500)
and bottom-end to (0,1000). Gradient stops keep their identity; direct
resolution also checks a translated rectangle.

Both authored Flutter raster probes passed: a direction-only change
keeps the sampled gradient colors until resize or remount, but logical
corner radii do update immediately. Incular verifies the same sequence
through retained display-list geometry and CPU sampling of the emitted
brush, including combined radii in DecoratedBox and Container. Changing
the decoration value also resets the retained shader. Ten focused
Rust tests and the top-level no-default-features check passed. This
does not compare Incular raster pixels or relative gradients other
than linear gradients.

## Application-defined box borders

Pinned `painting/box_decoration_test.dart:69` and `:79` passed. Both
check that BoxDecoration delegates to a custom BoxBorder subtype and
preserves its type and interpolated or scaled numeric value. Incular's
BoxBorder is a concrete alias of Border. Built-in border arithmetic,
ShapeBorder paths, or a separately painted custom outline cannot
preserve a user-defined BoxBorder value through BoxDecoration.
These cases are reference-only.

## Optional LimitedBox child and parent minimums

The original childless cases at `rendering/limited_box_test.dart:92,129` now
run with a real absent child, including through the typed builder. The
retained box is 10×0 at (395,300) with an unbounded height and 10×600
at (395,0) when it inherits a tight height. Adding and removing a child
updates the geometry without replacing the keyed box. Their native
diagnostic presentation is compared separately below.

The extra pinned `limited_box_parent_minimum_test.dart` probe compares a
parent minimum (150×250) that exceeds both configured caps (100×200).
Flutter preserves the minimum on both unbounded axes, with or without a
child. Incular originally attempted to build inverted constraints and
panicked; now the minimum takes precedence and both variants lay out
at (325,175) with size 150×250.

## Retained constraint diagnostics

Three unchanged `rendering/limited_box_test.dart` originals (:13,
:92, :129) and `widgets/overflow_box_test.dart:93` passed. The mounted
inspector now distinguishes the bounds the parent specified, a bound
inherited from its own parent, and the child's actual incoming
constraints. It shows an explicit Infinity separately from an
inherited bound, LimitedBox's 100×200 caps even when they do not apply,
and the constrained child's additional 300×400 bounds before they
are clamped to 100×200. The measured sizes and offsets are read from the
same retained nodes, including absent children and the inherited
600-pixel tight height. An OverflowBox update replaces the declared
values, fit, and alignment without changing the old snapshot.

The four originals are paired mismatches in diagnostic presentation:
the native inspector is an element tree with render properties, not a
byte-for-byte Dart RenderObject dump or a detached widget's
`debugFillProperties` list. All 15 focused layout and inspector tests
passed. The new reporting only runs when an inspector asks for it.

## WGPU readback of Container clipping and shadows

An authored pinned Flutter probe now compares all 6,000 pixels of a
100×60 undecorated green child over white. The unclipped child fills
the full box; hard clipping exposes the inscribed circle and adds no
border. In the initial WGPU captures, both the shape clip and the
explicit tessellated ClipPath included eight additional edge samples:
x=31 and 68 on rows 6 and 53, and x=26 and 73 on rows 11 and 48.
The fixed scan below now matches all 6,000 pixels with either clip.

A second 110×110 fixture compares every pixel with child clipping on
and off. Both Flutter and native WGPU preserve all exterior shadow
and fill pixels. This holds with the sharp shadow used by the Flutter
golden binding and with production blur enabled. The center red and
the sharp exterior blue are exact on both renderers; the sampled
blurred exterior remains translucent and blue. This compares the
shadow isolation behavior, not full binary identity between different
blur implementations. The exact original comparison follows below.

### Original 800×600 Container golden

Ran the unchanged `widgets/container_test.dart:767` on pinned Flutter
with `--update-goldens`, then again without it. The original viewport
gives the padded Container a tight 740×540 box; the declared 50×50
child does not make this the same as the earlier 110×110 control.
The [generated reference](reference-probes/fixtures/container.clipBehaviour.with.shadow.png)
was compared against the entire WGPU Vulkan readback with the same
debug shadow-mask switch. On Incular, toggling the child clip changes
**zero of 480,000 pixels**, and there is no border or clipped shadow.

Across implementations, **479,559 pixels are exact** and 441 differ.
Every difference lies within 0.71 device pixels of one of the eight
rounded antialias arcs; no straight edge, solid interior, or exterior
region differs. The maximum difference is 51 in a premultiplied channel
and total absolute premultiplied channel error is 16,618. Unpremultiplied
RGB can differ by 255 at nearly transparent points, so it is not used
as the perceptible-error bound. The regression asserts exact equality
outside the arcs and bounds the remaining corner difference. This is a
paired raster mismatch, not an unperformed comparison and not an
exact golden match. All three focused WGPU Container tests passed.

### Hard oval clips at fractional positions

A direct pinned [Canvas probe](reference-probes/test/hard_oval_clip_scanlines_test.dart)
captures five ovals using both a hard Path clip and an equivalent hard
RRect clip. Each pair is identical, all alpha values are binary, and
each covered row is one span. The saved
[scanlines](reference-probes/fixtures/hard-oval-clip/scanlines.json)
store row, inclusive start, and exclusive end in physical pixels.

Compared with the mathematical ellipse tested at pixel centers, Flutter
excludes 8 samples for the original 60 px circle, 25 after shifting it
right by a quarter pixel, and 14 after shifting it down by half a pixel.
The fractional ellipse and small circle each exclude 5. No pinned
scene covers a sample outside its mathematical oval. A fixed inward
bias is not a general match: in the fractionally shifted and small
circles, equally distant samples can have different coverage; in the
half-pixel vertical shift, some included samples are closer to the
curve than excluded ones. The difference is not a painted border.

This reference capture alone adds no native parity credit. The
existing Vulkan original already establishes the eight-sample
mismatch, and neither original registration disposition changes.

```sh
INCULAR_HARD_OVAL_SCAN_OUTPUT=/tmp/scanlines.json \
  bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe hard_oval_clip_scanlines_test.dart
```

A strict mounted Vulkan comparison now reproduces the mismatch with
both the native Path clip and the dedicated native oval clip (the
reference RRect is geometrically equivalent). The exact differing
pixel counts for Path/oval are 8/8, 11/23, 10/20, 4/3, and 5/5 in
fixture order. The two prior renderer paths therefore differed even
from each other at some fractional placements.

### Matching the reference's hard oval edges

The fixed scan builds monotone chords from the four quarter conics,
quantizes the inputs to 26.6, and advances intersections in 16.16.
Tangent controls are kept in order before quantization, including
when a rounding error would otherwise move a half-pixel join to a
different row. This follows the pinned Skia
[conic edge builder](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkEdgeBuilder.cpp)
and [quadratic scan edge](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkEdge.cpp).
WGPU receives compact row intervals and computes the binary result
from the current left and right chord. It does not upload a mask
texture or tessellate a new clip per oval.

All 28 mounted Vulkan readbacks match the pinned spans, including
1× and 2× transforms, the dedicated oval and Path forms, and circular
RRect clips. The previous eight-pixel exemption is removed from the
mounted Container control. The change is limited to contained,
axis-aligned hard clips with positive axis scales. Rotated or reflected
placements, curves clipped before scanning, destination-reading effects,
and antialiasing retain their previous paths. This does not add an
original registration credit or establish performance timing.

### Ovals that cross the viewport or an integer parent clip

The next pinned [Canvas probe](reference-probes/test/hard_oval_clip_trim_test.dart)
cuts the oval at each of the four viewport edges, clips it by a smaller
integer parent rectangle, and also checks a near-boundary fraction
and a wholly outside oval. Flutter's Path and RRect controls again
agree. The [trimmed spans](reference-probes/fixtures/hard-oval-clip/trimmed-scanlines.json)
remain binary, including at the intersections.

For a rectangular receiving clip the relevant conic quarters are
trimmed before the fixed scan. The vertically clipped endpoints are
recomputed on the curve; on a horizontal side the outside pieces
become vertical boundaries. Clamping only the completed raster to
the parent can use different chords near the edges. The choice uses
the reference's conservative integer bounds, so a near-boundary
fraction does not force a trim unnecessarily. See the pinned
[monotone edge clipper](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkEdgeClipper.cpp).

The new cases share the exact-pixel native regression. The trimmed
branch is limited to the receiving surface or an integer rectangular
parent, not an arbitrary stencil parent or a cropped offscreen
effect. No original registration was added.
All 66 native captures across the contained and trimmed checks match
exactly on both Vulkan and GL, without path tessellation or stencil
depth increases in the strict oval test. The four neighboring Vulkan
Container checks also pass.

### Reflections without a change in physical oval bounds

The pinned [reflection probe](reference-probes/test/hard_oval_clip_reflection_test.dart)
keeps the physical oval fixed while reflecting either or both local
axes. Across the four fractional and small-oval controls, both the
Path and RRect produce exactly the unreflected spans. WGPU therefore
uses the same device-space scan for contained reflected ovals.
Trimming a reflected oval before scanning still uses the previous
fallback; this change does not promote any upstream registration.
Together with the previous controls the strict test compares 132 full
native frames on Vulkan and GL at 1× and 2×; all are exact. The
neighboring Vulkan Container tests also pass.

### Hard oval clips with rotation and shear

The pinned [affine Canvas probe](reference-probes/test/hard_oval_clip_affine_test.dart)
records a rotated circle, rotated ellipse, shear, reflected shear,
and a small rotated oval. The Path and RRect controls agree. WGPU
transforms the quarter-conic controls before subdivision, splits
the quadratic pieces at their vertical extrema, then uses the
same fixed-point crossing convention. This avoids guessing the
curved edge from an axis-aligned bounding box or shrinking its radius.

The direct Canvas regression checks all pixels in eleven native
frames, including the circular RRect form, without tessellating
their clip path. The existing axis-aligned, trimmed and reflected
controls stay exact. These are contained hard clips; partially
visible affine bounds and antialiasing use a different path.
