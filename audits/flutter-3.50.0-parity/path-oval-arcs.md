# Oval arc geometry and contour starts

Six authored probes pass on pinned Flutter 3.50.0 (ab2912035e); six matched
Incular tests check recorded geometry and 26 adjoining path tests pass.
These are supplementary engine API probes, not new framework registration
pairings.

- On an 80 × 40 oval, the clockwise quarter starts at the right edge and
  ends at the bottom; the negative quarter ends at the top. Arc controls,
  not the controls of their cubic approximation, determine public bounds.
- A new path starts at the arc, not the origin. A nonempty path gets a
  connector only when requested and needed; consecutive arcs sharing an
  endpoint introduce none. Drawing after close starts from its contour origin.
- A zero-sweep `arc_to` can connect to a point, while zero-sweep `add_arc`
  leaves the outline alone. A point-sized oval follows the same distinction.
- A cardinal or near-cardinal full sweep in `add_arc` creates one closed
  oval. A cardinal ±full sweep in `arc_to` only changes the pending point,
  including the single-precision residual at its Y coordinate. A +450°
  `arc_to` produces a quarter. At a noncardinal 0.3-radian start, opposite
  full turns round to opposite sides of the coincident-vector boundary:
  positive gives a nearly closed but open loop, negative only a point in
  the pinned Linux reference. A sweep just below 360° does not collapse.

The reference geometry was checked against its [oval builder][builder]
and [unit-arc construction][unit], pinned by Flutter's DEPS. Incular keeps
its existing cubic mesh representation and wgpu renderer. Native path
metric lengths, nonfinite argument compatibility, and exhaustive
cross-platform trigonometric rounding are not claimed here.

[builder]: https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkPathBuilder.cpp#L325-L487
[unit]: https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkGeometry.cpp#L1616-L1699

## Endpoint arcs

Four authored Flutter 3.50.0 probes and 36 focused Rust tests verify the
absolute and relative SVG-style APIs. The flags choose the short or long
arc and sweep direction, while rotation is measured in degrees. The
matched control bounds include oblique 30° arcs, a 90° arc near the
radii-correction threshold, and radii automatically expanded to fit
their endpoints. Zero radii and very small sweeps lower to lines;
negative radii use their magnitudes. Coincident endpoints retain a
zero-length command, not a full turn.

After a close, the arc starts at the closed contour's origin. The
relative target, however, is offset from its last stored vertex:
the tested (10,12) → (14,9) contour yields (44,29) from a (30,20)
delta. Zero-radius defaults, an empty path, and the exact final
endpoint are covered. This does not add any framework registrations.

An additional arc-fill control exposed that Incular's CPU hit test
ignored the implicit closing chord. That concerns open contours
generally, not the endpoint arc geometry. See [open path fill and hit testing](path-implicit-fill-close.md).
