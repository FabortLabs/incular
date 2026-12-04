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
