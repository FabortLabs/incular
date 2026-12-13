# Application memory-pressure observers

The pinned Flutter 3.50.0 originals in `widgets/binding_test.dart`
(:407 and :1152 inside the observer error group) both passed. Incular
already evicted caches for both native memory warnings and the
`flutter/system` JSON message but did not notify widget-facing observers.

The retained application now clears the root asset and decoded-image
caches before observer delivery. A callback reading the same cached
asset proves the eviction already occurred. A failure reaches the
structured framework handler once, and the next observer still receives
the same warning. The native controls also verify unsubscription and
registration from inside a notification, which only takes effect on
the next notification. Existing live-image and view-focus tests pass.
