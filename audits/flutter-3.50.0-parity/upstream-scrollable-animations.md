# Scroll animation tolerance and interruption

## Immediate and driven targets

All four originals in pinned `widgets/scrollable_animations_test.dart`
passed. The native counterparts mount the same 80 text rows, use a
3× device pixel ratio, and request ten-second linear scrolls. The same
position (:11) leaves no pending drive. Half of the physical tolerance
(:39) jumps before another frame and leaves no pending drive. Twice the
tolerance (:73) remains at the start until the actual driven scroll
takes over and reaches its measured midpoint five seconds later.

Previously, both the equal and near targets queued a drive. The attached
controller now uses its viewport's live physical tolerance and takes the
immediate jump path when appropriate. Extra checks cover a monitor
scale change without an offset change, the exact boundary remaining
animated, and cancelling an existing driven motion by targeting its
current pixels.

## Reentrant animation still open

Flutter :108 reaches 50 pixels after 500 ms and then 20 pixels after
a touch holds the animation and drags back by 30. Incular's same
notification listener queues a second request when the initial driven
activity emits its start. The next frame restarts the drive at zero
instead of reaching 50, before the interrupting touch can be compared.
The native regression is executable with the ignored-test selector;
the normal focused target excludes this known failure until it is fixed.
