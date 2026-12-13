# Semantics under a perspective Transform

In the pinned neutral probe, a laid-out 100 × 100 labeled control has
100 × 50 semantic bounds under the first projective transform. A
camera-only update reduces that height to 100/3 without replacing the
semantic node or changing layout. Both results hold with Flutter's
pointer transform enabled and disabled.

Incular originally published a 100 × 100 semantic box for the new
fixture, despite already exposing the correct projected paint bounds.
The semantics pass now uses the retained projective paint matrix for
descendants of Transform as well as for curved wheel rows. Point
actions unproject onto the painted plane: a point inside the shape
activates the node; a point inside only the enclosing rectangle does
not. An updated projection also changes the accepted point without
replacing the node. The normal affine path and explicit pointer
hit-testing policy are unchanged.

Both pinned probe variants and 24 focused native mouse, wheel,
accessibility inspector, and semantic publication tests pass. This is
an authored comparison, not an upstream registration or verification
with physical assistive-technology hardware.

## Approximate clipping inside the projected subtree

A pinned neutral ClipRect probe first exposes the same full 100 × 50
projected control at Clip.none. Using an explicit approximate local
clip from (10, 20) to (60, 60) changes the exported accessible edges
to (4.6875, 16.6667, 66.6667, 37.5). These are not the exact crop
polygon's bounds: Flutter carries an approximate bounding rectangle
to ancestor space, maps it back to local, trims the child and
reprojects the result.

Incular previously intersected an unprojected clip with the projected
child, yielding a left edge of 10. It now reproduces the round trip
for a projective descendant and leaves the ordinary affine path
unchanged. The native test switches Clip.none, HardEdge, and
Clip.none on the same 100 × 100 laid-out control and semantic node.
Both pinned variants and eleven focused native clip, wheel and
projective pointer cases passed. No change to clip rasterization or
pointer input policy, and no upstream registration credit.
