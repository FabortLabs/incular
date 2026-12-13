# Scrollable position lookup and axis-specific dependencies

All four unchanged originals in `widgets/scrollable_of_test.dart`
passed on the pinned checkout. Three have mounted native pairs:

- **:127:** Switching from inherited physics to explicit clamping and
  then bouncing notifies the retained position subscriber in order,
  with pixels 0, 100 and 300 respectively. Between the changes the
  listener observes jumps to 100, 200, 300 and 400. None of the
  three dependency publications resets the pixel position.
- **:198:** A descendant inside a vertical view resolves the outer
  horizontal view, its rightward direction and its loading policy.
  The inner view says not to defer; the outer says to defer. The
  native builder reverses its own directionality as a control: this
  does not change the already resolved outer view's direction.
- **:234:** Replacing the outer position triggers exactly one extra
  notification for the horizontal subscriber. The inner vertical
  subscriber remains at its original one.

Incular's lookup subscribes to the matching inherited provider only.
It uses the mounted render's resolved controller, direction and physics,
rather than reading default position metrics before first layout. An
axis-specific loading query does not register a position dependency.
The three new tests and 29 adjacent primary-controller, lazy loading
and scroll-aware image checks passed.

## Lookup from a scroll notification

The unchanged :172 touch-down test passed. A mounted listener now receives
the actual viewport's context on its activity and metrics notifications.
Calling `Scrollable::maybe_of_notification` returns the same position as
the descendant build lookup, without establishing a build dependency.
Nested events resolve their own viewport, not the view nearest the listener.
The normalized geometry update preserves the origin, and two-axis events
resolve the controller for the axis that emitted each event.

:172 is a paired difference: Flutter carries a `BuildContext` while Incular
carries a tree-qualified generational handle and takes the live tree at
lookup. A saved notification does not keep its sender alive or resolve to
another tree or to a recycled slot. Direct controller listeners do not
receive widget context.
