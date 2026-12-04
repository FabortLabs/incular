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
