# Circular notched rectangle geometry

Six pinned `painting/notched_shapes_test.dart` originals passed:
`:12, :26, :36, :46, :56, :66`. The new renderer-independent
NotchedShape API uses the exact two quadratic shoulder positions
and a small circular arc, inverted when the notch is on the bottom.
The path uses the existing neutral conic builder and does not change
the rendering backend or add a design-system component.

The native path matches the host rectangle across the sampled area
with no guest or an off-host guest. For each of the four guest
placements, 4,100 radial probes land outside the filled outline.
Positive controls keep the host body filled. Twenty-nine selected
native shape checks passed. The separate AutomaticNotchedShape
originals remain open because they require arbitrary path difference,
not just the circular notch.


## Automatic notches and negative coordinates

AutomaticNotchedShape now uses the host shape's outer path minus the
guest shape's outer path, and preserves the original host when either
the guest rectangle or guest border is absent. The Boolean operations
use the MIT-licensed [iCurve](https://github.com/iShape-Rust/iCurve)
engine to retain line and Bézier segments through intersections;
fill, stroke and containment still use Incular's existing paths and
the WGPU renderer. Tests also catch coincident interior seams: adjoining
filled contours form a single boundary instead of leaving a false stroke.

Both original Flutter registrations pass. Their shared area matcher
uses the comparison rectangle's width and height but does not apply
its negative origin. The original with-guest expected polygon cuts
the lower-right corner even though the guest overlaps the upper right.
Its matcher misses the disputed area in both paths. Initialized at the
actual negative origin, a stronger pinned probe confirms that
(-171, -99) is removed and (-171, -5) is retained, and that withholding
the guest preserves the whole rectangle. Incular matches those real
shapes. Both controls now also check the literal original polygon:
it incorrectly includes the first point and removes the second, but
the originless 10,000-point sample sees no difference. Both unchanged
originals passed again. The with-guest registration is paired on the
actual Flutter and Incular geometry under the corrected absolute
sample, not on the incorrect expected polygon.

Additional pinned and native samples agree for two rounded-host
cases: a circular notch crossing the boundary and an interior hole.
A real WGPU readback checks transparency at both cutouts, coverage
inside the host, and that stroking the outline adds no artificial
internal edges. All 16 focused native tests passed.
