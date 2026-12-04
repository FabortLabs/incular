# Focus, corner geometry, curves, text style, and previews

Pinned Flutter 3.50.0 `ab2912035e`, unchanged Incular `c647cb85`.
Durable regression and control paths are identified below.

## Focus

`focus_manager_test.dart:1752` expects a freshly mounted autofocus
target to take focus after the previous target detaches. It does in
Flutter; Incular's mounted replacement reports neither primary focus
nor a runtime target. :1801 first-of-three autofocus matches.
At :633, the public Rust host-equivalent comparison finds the unattached
node claiming primary focus early and an empty intervening frame
consuming its intent, so attaching it later does not adopt it. This is
partial because the explicit attached-but-not-parented Flutter phase
has no Rust host equivalent. :1233 blocked focus emits no per-node
notification and remains unfocused; labelled partial because the
original asserts a widget onFocusChange hook. Target:
`flutter_focus_upstream_parity`.

## Rounded corners and image fitting

The elliptical midpoint cases `border_radius_test.dart:165,423` match
all four per-corner values. Non-null quarter-lerp at :146/398 matches
12.5; nullable endpoints and missing arithmetic API are not claimed.
Custom `Radius.lerp(10×2,2×10,1.5)` holds (-2,14) on Flutter but
(0,14) on Rust. This is public value semantics, not a negative-radius
paint test. Targets `flutter350_corner_radius_contracts` and
`corner_radius_extrapolation_reference_test.dart`.

A separate real Windows wgpu paint check finds that a public 24×8
elliptical BorderRadius emits the same raster as a radius-24 circular
box. Flutter's ellipse is white, Incular is black, at (1,10), (62,10),
(1,53), (62,53); square and circle controls match.
`to_corner_radii` drops the Y axis. See
`flutter350_elliptical_border_radius_raster` and its pinned reference.
This is DPR 1 solid fill, not all radius clipping or all devices.

Official `box_fit_test.dart:9` is a partial mismatch. Public ordinary
Image paint gives full source and overflowing destination in two
FitWidth/FitHeight cases, versus Flutter's centered source crop
and exact bounded destination. All six positive size pairs match
through Incular's RTL-mirrored Image route; it uses the separate
BoxPainter helper. Negative and zero raw helper inputs are not
exercised through public decoded images. This is draw-command
geometry, not an additional GPU pixel run. Some old Incular tests
explicitly expect overflow; the audit does not resolve such policy
conflicts by changing production. Target `flutter_box_fit_paint_parity`.

## Curves and text style

`animation/curves_test.dart:28,278,291,511` match Threshold, Split,
five explicit-handle spline points, and CatmullRomCurve rejection
samples. The prior :318 failure on non-finite control points and
handles was repaired and rerun in the
[precomputation comparison](upstream-catmull-rom-precompute.md).
Target `flutter350_upstream_curve_geometry`.

`text_style_test.dart:480` expects component-wise shadow interpolation
at 0.5; Rust jumps to the right shadow list. :317 is partial: the
builder accepts NaN height (raw check), while Flutter debug rejects
it; the original paragraph override assertion has no direct
counterpart. Custom paired merge tests find explicit zero letter
spacing and empty fallback list fail to clear inherited values,
though omitted fields inherit on both. Target
`flutter350_text_style_contracts` and
`text_style_merge_defaults_reference_test.dart`.

## Widget previews

Three named original hermetic Flutter tool registrations passed
offline: manifest generation at :48, scaffold reuse vs regenerate at
:61, and pubspec-change regeneration at :91, all in
`widget_preview/preview_manifest/preview_manifest_test.dart`.
No corresponding Incular preview manifest/scaffold APIs exist;
the normal CLI build/run path and manual hot patch example are
not substitutes. No full Flutter tool suite, preview rendering,
or live DTD connection was run. Keep separate reference-only results.

## Autofocus after replacing a detached control

The previously paired mismatch at `focus_manager_test.dart:1752` now
passes. After the old Focus element is unmounted, its node loses
primary focus and the newly mounted eligible autofocus child gets it
after layout. Surviving, already-considered autofocus nodes do not
replay a request, and the runtime still honors explicit clearing
before first layout. Twelve focused Rust tests passed. The historical
paired row remains in the audit; pre-first-attachment focus visibility
at :633 is a separate open failure and was excluded from this run.

## Focus requested before attachment

The pinned `focus_manager_test.dart:633` original and Incular's
retained lifecycle now agree on observable focus: the node is not
primary before any owner attaches it, and becomes primary only after
the mounted runtime grants the pending request. An observer sees no
early grant and one final grant. Explicit FocusManager requests and
mounted standalone WidgetTree focus behavior still work; standalone
trees do not confer ownership on never-mounted nodes. An old test that
expected an implicit Focus widget to have no node now verifies the
already-supported Flutter default: it owns a focus target without
autofocusing. Forty-nine focused Rust checks passed. The existing
partial audit row remains historical because Flutter's separate
manual attach/reparent API is not reproduced here.

## Rounded-corner value parity follow-up

Both pinned interpolation-invariant registrations (:146 and :398) now
have full comparisons, not only a non-null midpoint. The physical and
directional variants each verify scaling, addition, subtraction, two
absent endpoints, and either endpoint absent. Their existing asymmetric
elliptical midpoint cases (:165 and :423) remain green. The pinned
copy-with registration (:669) compares independently replacing and
restoring each physical corner. The tests themselves check all corner
values, not API names.

The paired authored extrapolation probe now passes. It compares mixed
positive and negative output from raw, physical, and directional radius
interpolation, and signed results when one endpoint is absent. Previously
Incular clamped -2 to zero as an animation value. Painting retains its
existing radius normalization; this is not a new GPU pixel comparison.
Six focused Rust targets passed (38 tests). Object identity, diagnostics,
and Dart's mixed border radius geometry API are not claimed here.

## Box fit source and destination sizing follow-up

The single pinned `painting/box_fit_test.dart:9` registration now has a
complete typed comparison: all six positive size pairs, and each of the
eight zero/negative extent permutations for all seven fit modes. Both
ordinary and RTL-mirrored `Image` also emit the expected crop and
destination rectangles for the positive pairs. The old ordinary image
path painted the whole source outside its box for `FitWidth` and
`FitHeight`; its paint now uses the same fitting algorithm as decoration
images. The ordinary image tests also verify an oversized `None` fit
crops instead of scaling. `FittedBox` still transforms its child widget
and uses its own clipping behavior, checked separately. These are
public value and retained draw-command comparisons, not GPU pixels.

The authored `image_scale_paint_reference_test.dart` verifies both
default ScaleDown and explicit None with scale 2. In a 100×100 logical box
all 40×20 source pixels paint into a centered 20×10 destination; in a
10×20 box the None fit draws the centered 20×20 source crop into a
10×10 destination. Previously ordinary paint used the decoded pixel
dimensions as logical units even though layout already honored scale.
The pinned Flutter paint calls and Incular retained commands now agree.
This probe adds no upstream registration credit. Four focused Rust targets
passed (31 tests).

## Mixed physical and directional corner values

Seven more pinned `painting/border_radius_test.dart` registrations
(:443, :481, :512, :543, :578, :596, :632) now have full typed
comparisons in `flutter350_mixed_corner_radius`. They assert all four
elliptical radius pairs after resolving each operation in LTR and RTL:
mixed interpolation at its endpoints and midpoint, subtraction (including
negative radii), addition, scalar multiplication, and nested operations.
The same geometry is accepted by BoxDecoration and retained until the
direction is resolved. Replacement with a physical value discards the
previous logical part. Incular uses value types; Dart object identity and
missing-direction diagnostics are not included in these seven. Four
focused Rust targets passed (21 tests).

### Mounted focus read invalidation

The pinned :633 and the mounted host parity tests passed again.
The Rust reactive-builder test used to expect primary focus for an
unattached node, which contradicts that reference. It now gives the
node an attached Focus widget, then checks focus invalidation on its
own before changing the scroll offset in a later frame. The builder
observes the focus and position changes independently. The original
:633 remains partial for manual attach/reparent API shape, but its
previous behavioral mismatch no longer applies. Eleven targeted Rust
tests passed.

### Current text-style shadows and merge

The pinned :480 original now matches the native midpoint for every shadow
offset, blur radius and color. A separate pinned/native case verifies that
unpaired entries scale displacement and blur toward zero without fading
their color. Identical native lists keep the retained shared slice.

Explicit zero spacing and an explicit empty fallback list now override an
inherited value, while unspecified values still inherit. Both authored
Flutter checks and their native counterparts pass. The builder and paragraph override validation for :317 are verified
in [the dedicated text-style comparison](upstream-text-style-height-and-identity.md).

Eleven focused native text-style, text-paint and box-shadow tests passed.

## Ownership of deferred focus requests

The unchanged `focus_manager_test.dart:633` passed again. The retained
counterpart now checks the scoped state at every boundary. Requesting
before mounting the child does not grant primary focus, notify a grant,
or put the child into the empty scope's history. Multiple frames from
another window do not consume the pending request, even after the
element has been added to the intended widget tree. The owning frame
grants it once and records the actual mounted child as the scope's
focused child.

Dart's application-owned `FocusAttachment` can attach and reparent
manually before the mounted grant. Incular exposes the same useful
observable focus behavior through the retained widget and does not
offer that separate public lifecycle. The case is now a paired API
difference. The neighboring detachment test now verifies the explicit
scope anchor, not the outer widget's element ID. All 13 selected native
focus tests passed.

### A disabled scope discards a queued request from an editor

The authored pinned case requests focus before the EditableText mounts,
then adds it under a FocusScope that disallows descendant focus. The
previous sibling stays focused. Enabling the scope does not replay the
rejected request; a fresh request focuses the editor and lets it receive
the supplied text.

The mounted Incular test verifies the same sequence, retains the exact
editor element through reenabling, and sends actual text input before
and after the fresh request. Only the input after focus reaches the
field. An older test looking up the scope's focus node now queries the
actual internal anchor rather than its enclosing wrapper. One pinned
reference and nine focused native checks passed; this is authored
coverage, not an additional upstream registration.
