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
Subpath extraction is tracked separately.

[source]: https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkContourMeasure.cpp
