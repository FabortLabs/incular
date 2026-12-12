# RenderAspectRatio sizing and intrinsic constraints

All six pinned `rendering/aspect_ratio_test.dart` registrations ran. The
four intrinsic cases (13, 34, 55, 76) and the live sizing matrix (125)
are paired. Finite opposite extents use the specified ratio for both
min and max queries. At infinity, they use the corresponding child's
extent rather than a speculative unbounded aspect-ratio layout. Tests
exercise the actual `IntrinsicWidth` and `IntrinsicHeight` callers with
a shrink child and with a fixed 90-by-70 child. The same keyed retained
aspect-ratio element is then resized through all the Flutter constraints:
tight host size, each finite cap, each singly unbounded axis, and
conflicting minimum sizes. An additional native control uses a tight
height and unbounded width, which must not be confused for tight axes.

The both-unbounded case (97) is a paired difference. Flutter reports a framework
diagnostic and a follow-on VM error. Incular used to lay out the widget
at zero without a diagnostic; it now returns a single typed invalid
widget configuration error with the problematic ratio and both
unbounded axes. It does not manufacture Flutter's follow-on error.
The standalone layout helper can still choose a scale when the caller
has explicitly supplied a measured child.

The authored `aspect_ratio_layout_recovery_test.dart` additionally
exercises the pinned debug renderer after that error. Restoring a finite
height on the same element hits Flutter's `_computingThisDryLayout`
assertion and leaves it without a size; remounting restores its 45 × 90
box. Incular recovers from both a cold failure and a failure after a valid
frame without remounting either the aspect ratio or its child. Its next
scenes paint the new 45 × 90 and 50 × 100 bounds exactly once. The native
check and the original and authored Flutter runs passed. The separate
recovery probe adds no registration credit.
