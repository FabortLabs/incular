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

## Mounted named navigation

The unchanged :779, :848, :902 and :1295 passed. The new native fixtures
use mounted routes and real pointer taps, rather than substituting
direct stack calls for Flutter's named UI:

- The first push has no predecessor; pushing and popping A each
  reports the actual root PageRoute as the predecessor.
- Adding a second observer on the same mounted outlet does not replay
  the root. It sees the push and stops receiving events after removal.
  The original observer reports both actions. The root element and
  route identity survive the observer edits and the Back operation.
- Named initial history /, /A and /A/B reports each predecessor, in
  order, with only /A/B visible at startup.
- One tap on /A/B reports its pop, the pop of /A, and the replacement
  of the root by /C. There are precisely three ordered callbacks by
  the next 16 ms frame, and the settled view contains only /C.

All sixteen mounted named-settings, startup and observer tests and
the two reusable-observer ownership checks passed.

## Application-defined observer implementations

Pinned `navigator_test.dart:5146` passed. Native now accepts an
application-defined implementation of `NavigatorObserverCallbacks`
through the same reusable mount token as closure observers. In the
mounted test, fresh Navigators notify the first push and top change
in order, an unmounted Navigator can no longer deliver anything,
and a globally keyed Navigator survives reparenting without replay
or duplicate observers. After that move, the original observer still
receives the next actual push and the first-start/final-stop gesture
with the expected preceding route. Incular checks the actual mounted
owner via `navigator()` rather than counting the Dart mock's private
getter lookups. Closure and gesture-only observers remain compatible.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/navigator_test.dart 'class implementing NavigatorObserver can be used without problems'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_navigator_observer_mount --test flutter350_navigator_user_gesture \
  -- --test-threads=1
```

## Native observer tokens removed during delivery

The subscription token is Incular's native API, not Dart's widget-owned
observer list. In the native regression, an early push or user-gesture
callback drops the last token for a later callback. The later callback
used to receive the already-dispatched event, even though its public
subscription was gone. A callback that dropped its own last token could
also be called by a nested push or gesture stop before it returned.

Dispatch now keeps a weak snapshot of the subscriptions and holds only
the callback being invoked. A real cloned token still keeps the
subscription alive. Unaffected observers retain their dispatch order,
including nested commits and first-start/final-stop gestures. This is a
native lifetime correction; it adds no original registration credit.

Both unchanged pinned observer cases and 27 focused native tests passed.

## All-route observers uncover before notifying a pop

The pinned authored `RouteObserver<ModalRoute<void>>` sees a popup
cover a page. On close, the page's `didPopNext` precedes the popup's
`didPop`. The native all-route observer previously reversed those
callbacks because it waited for a separate active-route event to
notify the uncovered route. A nested native push from the popup's
callback could suppress the uncover notification entirely.

The native observer now delivers both notifications from the committed
pop and its captured predecessor. The ordinary popup comparison matches
Flutter, and the native reentry control records uncover, pop, then
covering push in order. A native pop of the last route still notifies
that route without inventing a predecessor. The typed page-only
observer and the original registration count are unchanged.

The pinned popup probe and 19 focused native checks passed.

For the native all-route attachment, calling `attach` again with the
same live navigator is idempotent, including through a cloned observer.
Previously three attachments delivered three cover and three uncover
callbacks. The retained attachment now delivers one of each, without
replaying the home route or clearing its listener.

All 20 focused native observer checks passed.

## Independent navigators with matching local route IDs

Incular's native all-route observer can attach to several navigators.
Both test navigators have a first route with the same local ID. Before
the fix, covering and uncovering the right navigator's home sent
callbacks to the left navigator's subscriber. The subscription now
stays with the navigator that owned the route when it was registered.

Use `subscribe_on(navigator, listener, route)` when more than one
attached navigator owns the same local ID. An ambiguous bare
`subscribe(listener, route)` does not guess an owner. Pending
subscriptions made before attachment still bind without replaying
their initial push callback. The native check covers duplicate
subscription, unsubscribe, a disposed navigator, and both actual
popup transitions. Dart's typed page observer still supplies a
separate ordinary single-owner control; this native extension does
not add a paired registration.

The three unchanged page observer controls and 23 focused native
checks passed.
