# Rectangle, oval, and polygon path constructors

Four authored Flutter 3.50.0 probes and 43 focused Rust tests passed.
They are supplementary path API cases, not upstream registration credit.

- The closed rectangle starts at the supplied top-left and traces the
  width first. The closed oval starts at the supplied right midpoint
  and traces toward the bottom in the regular case.
- Reflected raw rectangle bounds preserve their traversal direction
  rather than sorting and redrawing the shape. Adding the normal and
  reflected version cancels their interior with nonzero winding.
- Ovals with a point or one collapsed axis preserve the corresponding
  reported bounds and starting point. Unlike zero-size `add_arc`, the
  dedicated constructor still records the degenerate contour.
- An empty polygon adds nothing; one point leaves no measurable length.
  Lists of vertices start a new contour without a connector, and the
  close flag controls the final stroke edge independently of fill.
  Incular's empty bounds remain `None`, rather than Flutter's zero rect.

The full-turn oval arc reuses the same conic geometry builder. No GPU
backend or existing default was changed. The reference tangent and
length observations do not assert a native metric API in this change.

## Rounded rectangle contours

Flutter's `Path.addRRect` starts at the lower-left tangent and moves
upward, unlike `Path.addRect`. The pinned probes and native path metrics
agree for asymmetric corners, square corners, a fully rounded ellipse,
and a single collapsed axis. The new rounded contour starts separately
after existing open geometry; the measured previous contour stays open.
Reflected raw bounds sort for this constructor, and oversized x/y
radii scale together without producing an unintended square corner.
The native builder retains rational conic controls and sizes without
changing the existing analytic Canvas and clip paths. Three authored
pinned probes and 25 focused Rust checks passed; they add no original
registration credit and do not assert pixel equivalence.
