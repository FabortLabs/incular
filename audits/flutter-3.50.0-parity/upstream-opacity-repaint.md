# Opacity repaint lifecycle

All five pinned registrations in `widgets/animated_opacity_repaint_test.dart`
and `widgets/opacity_repaint_test.dart` have complete native counterparts.
The first three cover the one-second fades from zero to 1 and 0.99, and the
static 0 → 0.1 → 1 progression. The mounted native custom painter runs
zero times while hidden, once on first visibility, and never again
during these opacity-only updates. The visible compositor layer ID
and source generation stay stable through the halfway frame, the
endpoint, and stopping the animation.

The static :44 and animated :84 registrations assert the child still has
one paint call and no OpacityLayer remains after the zero endpoint. Their
native counterparts now check both the published display list and the
actual owned layer. The old handle is no longer live, and the static
fractional-to-zero frame publishes its renderer-source retirement along
with the disappearance. Restoring nonzero opacity creates a new layer
without replacing or repainting an unchanged child. The two originals
were run unchanged by name. Box opacity ownership is separate from generic
compositor opacity effects, whose zero-alpha source reuse is unchanged.
