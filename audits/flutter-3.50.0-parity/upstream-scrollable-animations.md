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

## Reentrant animation and touch hold

Original :108 now pairs. The native listener requests the same driven
scroll from each scroll notification. A 1-pixel initiating touch starts
the drive, which reaches exactly 50 after 500 ms. A second touch holds
the drive and moves back by 30; after the next 500-ms pump the controller
is exactly at 20. Previously the second pending request restarted the
drive on its next tick and left it at zero.

A new driven request now takes ownership of the open notification
bracket before the old driver retires. A replacement requested by a
start listener inherits the same frame clock. A native control uses a
different replacement target and observes one start and one end across
multiple drives. The authored reference trace records the finer
notification order through both touches; only the original offset and
interruption assertions are credited here, not parity of that extra
trace. Seventeen focused native tests passed.
