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

:172 remains reference-only. Typed Incular scroll notifications do not
carry a Flutter BuildContext that a listener can pass to `Scrollable.of`.
