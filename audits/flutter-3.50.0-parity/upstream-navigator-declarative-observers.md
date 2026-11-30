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

## Mounted observer ownership

The unchanged Flutter :4975 passed. The native fixture puts a single
reusable observer on real outlets in a retained widget tree, rebuilds
without a key under a new parent, clears the tree while keeping the
old Navigator handles alive, then reinserts the keyed outlet under a
new parent. It checks the actual owner and keyed element identity.
Only the currently mounted navigator delivers new notifications;
merely composing an unused outlet or mutating a detached old stack
does not notify. A second fixture verifies late disposal cannot
detach another navigator's newer lease. Both passed together with
35 neighboring Navigator regressions.
