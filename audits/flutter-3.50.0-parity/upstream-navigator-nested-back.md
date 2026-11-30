# Ordinary System Back follows the mounted navigator tree

The authored Flutter 3.50.0 reference uses a real WidgetsApp, nested
NavigatorPopHandler, and an independent inner Navigator. An outer cover
is removed first, whether opaque or translucent. Only when the inner
branch becomes current does Back pop its detail. At the inner root,
Back falls through to the outer stack.

Previously Incular asked process-local Navigator observers in creation
order even when the view held a different active route. A hidden or
translucently covered child could pop its detail instead of dismissing
the cover. Constructing the parent after the child could instead skip
the now-current inner branch on the next Back.

Ordinary Back now follows the mounted current branches from the inside
out and excludes noncurrent branches even when their elements remain
painted. Navigator instances outside the view cannot handle its Back.
The focused key handler and popup dismissal keep their precedence;
other explicit platform observers still get the fallback. Both
authored reference variants and 26 focused native checks passed.
This does not cover predictive swipes or Android's platform capability
reporting, and adds no original registration credits.
