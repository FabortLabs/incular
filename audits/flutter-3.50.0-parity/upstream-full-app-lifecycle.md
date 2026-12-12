# Flutter application lifecycle binding

Pinned `services/lifecycle_test.dart:11, :22, :33` pass. An
embedder can read the preexisting native state before any lifecycle
packet, including paused. The binding keeps all five exact state
names in state-machine order. A stale initial state never overrides
a state already observed from the host.

Pinned `widgets/app_lifecycle_listener_test.dart:91, :124` now pair
through a persistent observer of actual flutter/lifecycle string
payloads. The adapter synthesizes resumed before an initial
inactive message when starting detached, and all of hide, pause,
restart, show and reversible detach on later jumps. The callback
sequence matches the pinned original for all tested transitions.
A fresh binding accepts its first state without inventing earlier
states, and duplicate messages do not notify again.

Six native lifecycle tests passed. This is an opt-in embedder binding;
the portable Runtime's separate process shutdown model is unchanged.

## A disposable application listener

Pinned `widgets/app_lifecycle_listener_test.dart:63, :73, :240` all
passed. The native `AppLifecycleListener` is backed by the application
binding's real lifecycle and cancelable exit callback paths.

- The default `Display` and `Debug` descriptions name the native binding and
  omit unset callbacks. The populated description includes only
  `onStateChange` and `onExitRequested`, in Flutter's order. Native
  strings do not claim Flutter's Dart subtype, binding name, or debug
  hash; both diagnostic cases are paired differences.
- The same listener dispatches resumed before inactive and can cancel
  an actual binding exit query. A specific edge callback precedes the
  generic callback, and creating the listener does not replay an
  already-current state.
- A debug allocation observer receives one creation and one disposal
  with the same ID, framework library and class. The explicit disposal
  removes state and exit hooks. Dropping a later listener during
  dispatch prevents its turn and releases its captures without
  interrupting the earlier observer. Repeated explicit disposal is a
  native no-op returning false rather than Dart's debug assertion.

Twenty-one focused native checks passed across lifecycle, application
exit, listener diagnostics and the portable runtime.
