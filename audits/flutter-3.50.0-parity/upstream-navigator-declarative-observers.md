# Declarative Navigator observations

The unchanged Flutter `navigator_test.dart:4880` passed. The pinned
`declarative_navigator_observer_test.dart` probe also verifies that
Flutter delivers additions before the deferred intermediate page is
mounted, reports different neighbors on either side of a kept page,
and skips retiring routes when reporting the survivor of an animated
declarative pop.

The mounted native tests in
`crates/incular-runtime/tests/flutter350_navigator_interrupted_pages.rs`
exercise all three paths. Initial additions report predecessors in
bottom-to-top order. Appending new history reports additions before the
top-down retirements. Push predecessors include routes still in the
transition history; pop and remove predecessors exclude retiring
routes. The one collective top change is last, and the deferred page's
actual mount and a no-op keyed rebuild do not repeat the notification.
The public push and pop events now carry the captured predecessor.

The mounted Navigator, dialog, bulk replacement, and accessibility
regression fixtures passed, as did the focused navigation, route-result,
and imperative observer suites.
