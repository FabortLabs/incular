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

## Lifecycle, push, pop and exit delivery

All notification kinds in :381 now have a native behavioral comparison.
Native lifecycle callbacks can add listeners without holding a borrow of
the binding, and a handle stops working after the binding is dropped.
An incoming route callback intentionally yields and registers when
polled again. Its new observer cannot claim that message, but can claim
the next one. Registering during pop leaves the native host fallback
untouched until both subscriptions are removed. An observer added
during an exit query cannot veto that in-flight query, but it can
cancel the next query. The existing memory-pressure fixture verifies
the same next-notification rule.

This is a paired difference: Flutter uses one repeated observer in a
single registry and removes it until no duplicates remain. Incular uses
independent typed registries and drops their subscriptions; pop also
propagates newest registrations first. The new tests verify the next
snapshot and later removal for each real channel, not one dummy list.
All 26 focused tests in this channel batch passed.

## Removal during overlapping pushes

An authored pinned Flutter probe suspends the first push in an early
observer, removes a later observer, and delivers a second push before
releasing the first. The second is unhandled; the first still visits
the later observer from its original snapshot and is handled. A third
push remains unhandled. This compares membership and callback lifetime
separately. The native baseline incorrectly handled the second push,
because the first snapshot held the registration alive. Each native
snapshot now holds just the callbacks, not the subscriptions.
This authored probe adds no upstream registration-site credit.
The pinned probe and all 14 targeted native route and view-focus tests passed.
