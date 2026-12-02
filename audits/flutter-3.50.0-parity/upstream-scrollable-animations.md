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
notification order through both touches, separately from the original
offset and interruption assertions.

### Notification order through release

The authored Flutter and native traces now agree as well. The initial
start, user direction, and overscroll are not followed by a fake idle
interval. At 50 pixels, the hold ends the drive, reports idle, and
opens the second touch's bracket. Its move reports the new direction
and the update to 20 without an extra end or start on release or in
the following frame.

At release, an already requested drive takes over the active drag
bracket before zero-velocity settling can close it. Normal release
without a pending drive retains the existing physics path. The trace
is additional evidence, not a separate original registration.
Seventeen focused native animation, activity, and reentrancy tests
passed.

## Start a drive in the same tap that rebuilds the list

The unchanged `widgets/state_setting_in_scrollables_test.dart:84`
passed against the pin. An authored check reuses its actual Foo
widget and shows that the same ScrollableState and ScrollPosition
survive that rebuild. The original constant ScrollBehavior does not
change; the drive progresses to 50, 100, 150 and 200 logical pixels
at 125 ms intervals, then becomes idle.

Both native mounted cases send a real tap through a transparent
decorated row. The callback schedules the state rebuild and starts
the 500 ms linear drive in the same turn. The 600 px range,
same mounted list, exact quarter offsets, final 200 px and idle
state agree. The second native control also changes an inert glow
color so a genuinely changed inherited configuration does not drop
the drive. This additional control is not another original site.
