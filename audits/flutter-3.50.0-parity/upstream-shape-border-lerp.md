# Shape border interpolation dispatch

Pinned `painting/shape_border_test.dart:21,33,39,50` passed.
Three registrations pair with the shared ShapeBorder path. Missing
endpoints stay empty; identical Circle and BorderDirectional
instances retain the same allocation without running any hook.
With different custom shapes, both forward hooks are tried first.
The other two hooks receive the inverted time: the reverse receiver
sees 0.75 when the requested progress is 0.25. Either reverse hook
can win, and a successful forward hook prevents further calls.

ShapeDecoration uses this same dispatch. The returned outline
covers exactly 75 of 100 pixels in the runtime test; filling,
clipping and hit testing all use the returned contour rather than
a discrete switch to the original outline. The separate outlined entry
point now accepts and returns typed `Rc<dyn OutlinedBorder>` handles
while sharing the same hook order with general shapes. Both exact
reverse hooks produce the 75-pixel outline at reversed time 0.75.
The native test checks its actual 3-pixel stroke and path. Null and
identical handles are preserved, and a general shape returned by a hook
is a typed error rather than silently falling back to an endpoint.
The exact pinned :50 registration is paired.

Pinned `painting/border_test.dart:18,27` also passed. Native tests
verify all four edge values and actual physical paint coverage
when either symmetric pair is absent. Those two cases remain
partial because Dart's assertions check object identity of
individual sides; Rust stores these small border-side values by copy.
All 17 focused border, shape interpolation and paint tests passed.

## Same-family dynamic interpolation

Distinct `LinearBorder`, `BeveledRectangleBorder`, and
`ContinuousRectangleBorder` values used to select an endpoint through
the dynamic APIs even though concrete interpolation worked. A 2-pixel
top line moving toward a 6-pixel bottom line now draws a 75-pixel top
and 25-pixel bottom, each 3 pixels thick, at the original quarter step
or the corresponding reversed step. The pinned probe checks the painted
segments and the untouched area. Native typed and general dispatch, and
the direct forward hook, emit exactly the two expected edge rectangles.
Actual Vulkan/wgpu readback of the mounted decoration at 2× matches all
48,000 pixels across both directions, with no extra painted line.

Beveled and continuous outlines preserve the intermediate directional
radius and stroke. Their decorations now ask for inherited direction;
the same retained decoration paints the expected paths in LTR, RTL and
back in LTR. Missing endpoints still scale, and unsupported mixed families
still select the endpoint. Both pinned probes and all 37 focused native
widget tests passed. These authored regressions add no registration credit.

## Circle and star contour interpolation

The authored `star_circle_morph_test.dart` compared a 5.5-point star
with an eccentric circle. At progress 0.25 toward the star (or 0.75
back toward the circle), the outline has 5.875 points, a 3-pixel
stroke and squash 0.475. The native implementation previously
fell back to the unchanged circle. It now reproduces the inner
radius, rounding, rotation and both 35-point inner/outer coverage
samples; paint emits the single requested stroke. Near two points,
the two directions instead use their original progress for the
point count: 2.15 and 2.05. Both match.

Two authored pinned checks and 32 focused native shape, parameter,
paint and interpolation checks passed. These are contour samples,
not upstream golden or GPU pixel comparisons, and add no original
registration.

### Stadium and rounded-rectangle paths through a star

The authored `star_stadium_rectangle_morph_test.dart` checks the two
stages between a stadium and a star and all three stages between a
rounded rectangle and a star. The contour passes through circle
geometry. A rounded rectangle first interpolates through a stadium.
The native code retains the original endpoint stroke within its
stage instead of applying a global lerp twice without regard to
the active phase. For a 2-pixel outline and 6-pixel star, the
pinned stadium phases measure 2.5 and 5.5; the rectangle phases
measure 7/3, 4 and 17/3. Reversing the endpoints and time agrees.

Both directions match the pinned 35-point inner and outer coverage
samples for each stage, including asymmetric rectangle corners.
Five authored Flutter cases and 29 focused native tests passed.
The original golden registrations have not been paired.

## Borrowed border and radius identity

Six exact pinned registrations passed: physical Border, BoxBorder, and
OutlinedBorder in `painting/shape_border_test.dart:9,15,27`; physical,
directional, and mixed-capable border radius values in
`painting/border_radius_test.dart:159,417,475`.

Incular's typed borrowed interpolation returns the original reference for
the same shared endpoint and no value for two absent endpoints. Equal but
independently stored inputs still interpolate as owned values. The existing
by-value calls are unchanged. An outlined shape preserves its shared
handle through Incular's general ShapeBorder dispatcher. Tests also
verify scaling from absence and unresolving a mixed radius until LTR or
RTL is supplied. All eight focused native tests passed.

## Compound border layer interpolation

Pinned authored `compound_border_interpolation_test.dart` compares
paint commands and insets, not just the interpolated type. Between a
4→12 px outer rounded border and a 2→6 px inner star, the total inset
is 9 and 15 at 25% and 75% progress, while the painted red stroke is
3 and 5 px. Before the fix the first native sample retained the 6 px
starting inset. Compatible layers now interpolate individually.

When a rectangular bevel and an outer star are incompatible, the
incoming shape supplies the outer contour even before halfway.
At equal contributions in reverse directions the inset remains 10 px
and the red stroke 1 px, but the corner is outside the incoming star
and inside the incoming bevel. The unpaired inner rounded border
also scales instead of disappearing. Two authored Flutter and 14
focused native tests passed; no upstream registration credit.
