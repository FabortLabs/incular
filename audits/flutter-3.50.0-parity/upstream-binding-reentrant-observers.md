# Reentrant platform observers

The pinned widgets/binding_test.dart:381 runs one Flutter observer
across several platform channels and registers that observer again in
its callbacks. The original passed.

## Retained window events

Metrics, text scale, brightness, accessibility features, locales and
focus now have cloneable native registration handles. A callback may
add a listener while the application processes an actual window
event. It cannot borrow the application itself through that handle.
The new listener skips the current snapshot, runs after the original
listener at the next notification, and neither runs after both
subscriptions are dropped. Ordering and disjoint window identity
are preserved. All 17 selected native tests passed, including the
previous memory-pressure and request-exit controls.

This slice does not count a paired upstream case by itself.
