# Lazy path metric snapshots

Three authored tests passed on pinned Flutter 3.50.0 and 46 focused
Rust tests passed. No original framework registration credit changed.

- The iterator yields only measurable contours. Unused moves, a
  zero-length closed contour, and the final pending move do not
  increment the emitted contour index.
- Closure is part of measurement, not paint mutation. The tested open
  polyline is 30 px long; measuring it as closed adds the return
  diagonal and reports 52.36068 px. Its original geometry stays open.
- Negative and excessively large distances clamp. NaN returns no
  tangent. A query exactly at a join uses the incoming direction.
- Samples match pinned rounded lengths and positions/tangents for a
  quadratic, a cubic with a repeated first control, a rational conic,
  and a non-square quarter arc. The rational weights are carried with
  source geometry, so measurement does not walk the GPU cubic substitute.
- The iterator keeps a snapshot without copying a retained outline,
  measures one contour at a time, and hands out independent metrics.

This is sampled length parity, not a claim of mathematical arc length
or bit-identical results for arbitrary near-threshold inputs. The pinned
[comparison algorithm][source] uses a bounded adaptive chord table.


[source]: https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkContourMeasure.cpp

## Extracting measured subpaths

Two additional pinned probes and 48 focused Rust tests passed. A slice
spanning a corner retains both parts, and a slice of a closed contour
can include the physical closing line without adding a close verb.
Components outside the valid interval are clamped. Reversed, NaN, and
fully non-overlapping ranges produce an empty path. An equal range
with a move retains its point without measurable length, while the
same range without a move is empty. Omitting the initial move starts
at the implicit origin, as in the reference.

Quadratic and cubic segments keep their source verb when sliced.
Rational conic segments are cut in homogeneous coordinates and their
weights normalized, not converted to straight segments. The paired
partial paths match the pinned control bounds, endpoints, and measured
lengths within 0.00015 logical pixels for the sampled curves.
