# Router: mounted Navigator and dispatcher handoff
Pinned Flutter: `packages/flutter/test/widgets/router_test.dart` at
`ab2912035e160d9cad6306df307576da6128ebdb`.

| Flutter registration | Compared behavior |
| --- | --- |
| 261, PopNavigatorRouterDelegateMixin | A mounted two-page Navigator first pops a pageless dialog without invoking its declarative page callback. The next back runs that callback exactly once and the Router renders the new `popped` page. Incular wires the delegate to `Navigator::maybe_pop`, rather than needing a Dart mixin. |
| 322, nested router wins back | The outer route goes from `initial` to `popped inner`; only the mounted child delegate handles the request. |
| 374, multiple children | The untaken pair leaves back to the outer router. Promoting the first, then the second, produces `popped inner1` and `popped inner2` in that order. |
| 464, replacing an unprioritized child | Replacing the mounted child dispatcher does not throw, does retire the previous callback, and does not promote the new dispatcher. |
| 1407, didUpdateWidget | Updating only the listener's descendant StatefulBuilder replaces the callback before the next back. The outer delegate is not rebuilt by the state setter. |

The native fixture mounts actual Router/Navigator trees and checks
the callbacks and rendered text, not a fabricated priority list.
Five focused native tests and all five unmodified Flutter registrations passed.
This closes the registrations in the pinned Router test file; it is not a claim
that every Router API or every possible lifecycle transition is covered.
