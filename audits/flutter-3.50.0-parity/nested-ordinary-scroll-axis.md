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
