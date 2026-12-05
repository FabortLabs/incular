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
