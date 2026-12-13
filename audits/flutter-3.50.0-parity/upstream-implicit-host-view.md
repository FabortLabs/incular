# Implicit views in hosted roots

Pinned `widgets/view_test.dart:18,38,58` passed. Native host roots
previously returned no view unless the application wrapped its own
widget. Incular now installs the real host view in the inherited
root context without inserting a widget or remounting an adopted
tree. View lookup sees the initial host metrics in the first retained
build, then the same identity across resize and native focus changes.
Reusing a native slot creates a different view identity. An explicit
nested View still wins, and a LookupBoundary still hides the host view.

The pumped-view registration at :38 pairs. The :18 startup path
is a paired timing difference: the pinned Flutter test binding
already resolves both View lookups after `runApp`, before a pump.
Native application registration and a host metrics event run no
descendant widget code. The first committed frame runs both lookups
once against the actual primary view. The fixture replaces provisional
120 × 80 options with the host's 640 × 400 physical metrics at 2×
before that frame; the widget sees 320 × 200 logical pixels, not
the provisional values. A quiet frame does not rebuild it.

Both unchanged Flutter startup originals and 27 focused native
view, window-focus, and root-lifetime tests passed. No production
code changed.

## Primary window identity across applications in one process

Two older controls assumed every primary window was permanently ViewId(0).
That fails after another application releases and reuses its native
window slot. The fixtures now compare the hosted view's actual
generation-qualified window identity. The same identity persists across
adoption, focus, and fractional-metrics changes, while the adjacent
slot-reuse test still requires a new ID. All five focused native view
checks pass together; no production behavior or upstream count changed.
