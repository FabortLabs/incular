# Implicit views in hosted roots

Pinned `widgets/view_test.dart:18,38,58` passed. Native host roots
previously returned no view unless the application wrapped its own
widget. Incular now installs the real host view in the inherited
root context without inserting a widget or remounting an adopted
tree. View lookup sees the initial host metrics in the first retained
build, then the same identity across resize and native focus changes.
Reusing a native slot creates a different view identity. An explicit
nested View still wins, and a LookupBoundary still hides the host view.

The pumped-view registration at :38 pairs; :18 remains partial
because `Application::new` leaves the nested Builder to the first
host frame rather than executing that widget synchronously as this
Flutter test binding does. The host timing distinction is not
papered over by the presence of a provider. All 22 focused native
tests passed, including neighboring view focus and metrics.

## Primary window identity across applications in one process

Two older controls assumed every primary window was permanently ViewId(0).
That fails after another application releases and reuses its native
window slot. The fixtures now compare the hosted view's actual
generation-qualified window identity. The same identity persists across
adoption, focus, and fractional-metrics changes, while the adjacent
slot-reuse test still requires a new ID. All five focused native view
checks pass together; no production behavior or upstream count changed.
