# Overflow box preserves its child's text baseline

Pinned Flutter 3.50.0 `ab2912035e160d9cad6306df307576da6128ebdb`.
Reference: `packages/flutter/test/rendering/overflow_test.dart:13`.

The native target lays out and paints a normal paragraph and one under a
top-left OverflowBox with a maximum height of half the normal paragraph
height. Both paths measure retained baselines, not a font-specific constant.
The constrained child is half-height and still reports the original
alphabetic baseline, including when that baseline lies below its layout
box. The pinned original and the focused native overflow and adjacent
FittedBox baseline tests passed. No layout implementation change was needed.

## Dry sizing of overflow and fraction boxes

The authored pinned `overflow_dry_layout_test.dart` verifies a detail
that differs from live layout: the deferred OverflowBox dry-measures
its child with the outer constraints. A 100 × 70 child measures
100 × 70 under a 200 × 140 parent, even though the live inner caps
of 50 × 40 make the mounted box 50 × 40. The default maximize fit
instead returns the outer 200 × 140 with no child measurement.

A fixed overflow box reports its requested 13 × 19 without measuring
its child. A childless fractional box still resolves a half-width
and quarter-height to 100 × 35. Incular previously returned no
dry size for these wrappers. Its dry queries now use the same inputs
as the respective Flutter render boxes, without laying out a child
or changing a retained box. The native optional API does not report
a finite size for an unbounded maximizing overflow. This is authored
coverage and adds no original registration credit.
Both pinned authored tests and 54 focused native checks passed.

## Intrinsic dimensions are independent of the live overflow size

The authored pinned `overflow_intrinsic_dimensions_test.dart` compares all
four public intrinsic queries before layout, with an aspect-sensitive
child rather than a fixed answer in every box.

- SizedOverflowBox reports the requested 13 × 19, not the child's
  dimensions. Updating the retained request to 17 × 23 invalidates that
  measurement. Even a subsequent tight 100 × 80 layout does not change
  the reported intrinsic 17 × 23.
- OverflowBox forwards the cross-axis dimension to its child untouched.
  Configured live limits and a fit change do not affect the resulting
  intrinsic width 160 and height 50. The deferred live result is only
  25 × 12.5; an empty box reports zero intrinsic extent.
- FractionallySizedBox multiplies the incoming cross dimension by the
  perpendicular factor, then divides the child's answer by the requested
  axis factor. The asymmetric ½ and ¼ factors report 80 × 100 for the
  finite query and 40 × 40 for independent unbounded queries. Removing a
  factor or the child updates the answer without adding a layout pass.
  The Rust optional API does not return a nonfinite result for division
  by zero.

All three pinned Flutter probes and 16 focused native tests passed. Before this repair Incular
returned no answer for the first intrinsic width query of all three
wrappers. These are authored intrinsic and retained-geometry checks and
do not add an original registration.

## Both baseline policies follow the laid-out child

The authored pinned `flex_dry_baseline_policy_test.dart` uses an actual
parent that reads both baselines during layout. The centered child sits
30 px down in an OverflowBox, 15 px up in a clamped SizedOverflowBox,
and 10 px down in a FractionallySizedBox whose parent minimum exceeds
the child's fractional height. The probes test both child metrics
present, only alphabetic, and only ideographic. A missing baseline
stays missing, and dry and live queries agree in all nine combinations.

Before the repair Incular's dry query returned 90 for the ideographic
baseline in the OverflowBox, but live layout returned the alphabetic
80. The three wrappers now store both results after applying their
existing placement, and reset both when there is no child. The retained
native test changes the child metrics without remounting or moving it.
All three pinned fixture tests and ten focused native tests passed. No
upstream registration credit was added.

## Constraint and fit wrappers keep baselines in layout coordinates

Another authored pinned case compares ConstrainedBox, LimitedBox,
FittedBox, and UnconstrainedBox with the same independent child metrics.
The first two may cap the child to 60 × 30 or 80 × 40, but that does not
clamp its baseline. FittedBox lays out the natural 100 × 100 child without
scaling its text baseline with the paint transform. An UnconstrainedBox
centered in a 70 px slot moves both baselines 15 px up. Each case also
leaves an omitted metric absent, even when the other metric exists.

Before this repair a tight ConstrainedBox returned 50 for the ideographic
query after layout, rather than the child's 60. The native counterpart
compares separate dry and live metrics across retained changes and
checks each actual child’s size. Four pinned fixture tests and 17 focused
native tests passed. This does not require a wgpu frame or
credit another registration.

The same retained comparison now includes AspectRatio. A 2:1 ratio
gives the child 80 × 40, but the alphabetic and ideographic baselines
remain 50 and 60. Incular had the correct dry values and layout size
but returned no real baseline. The live aspect-ratio wrapper now
forwards both child measurements at zero layout offset.

## Size notifications and muted animations do not change measurement

The pinned authored fixture mounts a SizeChangedLayoutNotifier around a
disabled TickerMode. A real parent reads the child's two baseline policies
while layout changes the height from 30 to 45 px. The first layout and
updates limited to baseline metrics send no size notification; resizing
sends exactly one. Independently missing baselines remain missing.

The native counterpart covers the ticker with and without the notifier.
Before the fix the bare ticker returned the alphabetic 50 for both
policies instead of returning its child's ideographic 60. The retained
size observer, animation ticker and builder nodes now forward baseline
metrics through their existing child layout. Dry queries do not fire the
resize callback, and actual size notifications keep the same behavior.
All five pinned fixture tests and nine focused baseline and layout
notification tests passed. Two older ticker reparenting assertions also
failed on the prior commit, independently of this measurement fix; see
[the corrected ticker expectations](upstream-ticker-mode-retention.md).
This is authored evidence and adds no original registration credit.

## Stacks and wrapping runs select each baseline separately

A pinned mounted fixture compares ordinary Stack, IndexedStack, and
a multi-run Wrap. The first Stack child contributes the highest real
ideographic baseline (20), while the positioned child contributes
the highest alphabetic baseline (22 after its 12 px offset).
IndexedStack only considers its selected child; a null selection
reports neither metric. In Wrap, the second run starts at 34 px,
so its alphabetic result is 44 while the first run supplies 20
for ideographic alignment.

Before the repair the native Stack returned 22 for both policies.
Live layout now selects each baseline after placement, including
through positioned parent data. Dry and live queries agree with the
reference. All six pinned fixture tests and 19 focused native tests
passed. These are authored checks, not additional registrations.

## Table uses its configured policy to place a baseline-aligned row

In the mounted pinned fixture, the same Table switches from ideographic
to alphabetic and back. With a 30 px common ideographic baseline the
second cell sits 25 px lower; choosing alphabetic instead gives a 35 px
baseline and moves the first cell down 25 px. Both live baseline queries
return the row's chosen metric. A cell without a real metric in the
chosen policy follows Flutter's zero-offset baseline input; if neither
cell has it, the row has no real baseline. One cell supplies its
alignment through a separate TableCell parent-data widget.

Before the repair Incular returned the alphabetic 35 for the row even
when configured for ideographic. The same retained table now queries
the requested child metric for placement, including across TableCell.
Seven pinned fixture tests and 22 focused native tests passed. This
is a live layout comparison; it does not claim that baseline-aligned
dry table size is available or add an original registration.

## ListBody has different dry and real baseline searches

A pinned authored control measures all four directions with a bounded
cross axis and unbounded main axis. Actual layout uses the first
specified baseline in descriptor order, including that child's actual
offset. Vertical dry layout instead searches from the visual top and
includes any skipped height; horizontal dry layout takes the minimum.
For example, reverse vertical reports actual 150/60 and dry 10/60
(alphabetic/ideographic). A missing ideographic value on the first
child does not mask the second child's real value.

Pinned Flutter's debug assertion can fire when differing dry and
actual values are queried at the exact same constraints on a single
laid-out box: its baseline cache shares that key. The reference probe
records the assertion and samples the dry algorithm on a fresh tree.
Incular keeps the two queries separate, so callers can obtain both
measurements without that cache collision. Before the repair it
returned no ListBody dry baseline at all. Eight pinned fixture and 19
focused native tests passed. This authored evidence
does not add an original registration.

## OverflowBar selects both live policies after switching to a column

The pinned retained fixture starts with a single row (baseline 10/20),
overflows downward (44/20), and reverses the overflow upward (10/54).
The earlier native code reported 10 for both policies in the row.
The repaired render box independently finds the highest real baseline
for each policy after placing the children. Flutter's separate dry
overflow rule still takes the first eligible baseline in visual order,
which yields 50/20 going down and 10/60 going up in this example.
Nine pinned fixture and 25 focused native cases passed.

## Intrinsic sizing and semantics do not replace a child's baseline

The pinned fixture reads both baselines through IntrinsicWidth,
IntrinsicHeight, an explicit Semantics container, and BlockSemantics.
The stepped width still rounds from 40 to 48 px. A missing child
baseline remains missing, and IgnoreBaseline still reports neither
policy. The previous native stepped box returned alphabetic 50 for
an ideographic query that should return 60. The retained proxies now
keep both real measurements, and BlockSemantics forwards dry queries
without changing its accessibility behavior. All ten pinned fixture
tests and 30 focused native tests passed. These authored tests add no
original registration.
