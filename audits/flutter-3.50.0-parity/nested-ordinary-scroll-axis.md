# Ordinary nested scroll: reorienting the outer viewport during a drag

An authored pinned Flutter 3.50.0 test and a mounted Incular touch test
exercise an ordinary vertical scroll view nested in another one. The
inner view starts at offset 140 and reaches its limit of 150 during an
accepted drag. Before lifting the finger, the outer view switches from
vertical to horizontal. Both views keep their controllers and the
inner drag stays active. Another 22 px of vertical movement must not
move the horizontal outer view; moving back 25 px moves the inner view
to 125. A fresh horizontal drag still advances the outer view by 25 px.

Flutter's independent scroll views do not share overflow; their outer
offset is zero at the switch. Incular's ordinary nested scroll views
deliberately share same-axis remainder, moving the outer view to 12
before the switch. Before the fix, that press-time route still applied
22 px to the reoriented ancestor (12 to 34). Incular now removes the
ancestor's old route when its axis changes, ends only its owned
activity, and leaves the child drag intact. This is not a change to
same-axis remainder or to coordinated NestedScrollView behavior.

Evidence:
- `reference-probes/test/nested_scroll_axis_active_drag_test.dart`
- `scroll_viewport_lists::nested_drag_drops_an_outer_route_that_changes_axis`

This authored comparison does not change the upstream registration count.

## Pending alternate axis

Two more pinned variants start a touch over the vertical child before
it moves, while its parent is still horizontal. They reorient the
parent to vertical, either leaving it there or switching back to
horizontal before the first motion. In both variants an old horizontal
move is ignored. After restoring the horizontal axis, a fresh touch
can move the parent 25 px.

Before the fix, Incular's pending recognizer could still adopt the old
horizontal parent route and move the newly vertical position from
0 to 25 on a horizontal motion. Reorienting an ancestor now drops that
route before acceptance. A stale recognizer that later accepts the old
axis is canceled, even when a subsequent rebuild has restored the
original configuration. The ordinary inner route is left in place.

The mounted native test is
`scroll_viewport_lists::pending_nested_cross_drag_cannot_drive_a_reoriented_ancestor`.

## Reversing a route without changing the axis

Flutter's directly dragged parent keeps its scrolling position
attached when only `reverse` changes. From offset 84, two 8 px
movements with reverse first enabled and then disabled give 76 and
84. The child is not driven in this control; independent Flutter
scroll views still do not share same-axis remainder.

In the Incular nested control, the child reaches its limit and the
parent gets the remaining motion at offset 12. The first 8 px
movement after reversing the parent must take it to 4, not the old
result of 20. Restoring the direction takes it back to 12. Both
drag activity IDs stay live across the rebuilds and finish at
release. Routing now converts the remainder using the attachment's
current effective direction, rejects an incompatible axis, and
identifies an ancestor route by attachment rather than element alone.

All four pinned probes and 125 focused native scroll and PageView checks passed.

## Disabling user scrolling during contact

With a direct parent drag, Flutter stops scrolling as soon as
`NeverScrollableScrollPhysics` is installed. The old finger cannot
move it while disabled or after reenabling. It stays at offset 84,
and a fresh pointer can advance it to 128.

Incular previously continued passing the child's vertical remainder to
a now-disabled parent, taking it from 12 to 34. Publishing the disabled
policy now ends that route's owned activity immediately. Even toggling
the policy off and on before the finger moves cannot revive the retired
route. The original child remains active, a new contact can use the
reenabled parent, and a directly captured ordinary viewport also stops.
This does not remove an entire combined grid drag when only one of its
two positions is disabled.

All five pinned probes and 120 focused native scroll and contact checks passed.
