# Nested body controller ownership

The authored pinned Flutter fixture covers four body configurations.
For a 100 px header and a 150 px drag over the body:

- A default body with no controller is a nested primary position.
  Setting `primary: true` explicitly behaves the same. The outer
  and inner offsets become 100 and 50 px, respectively.
- Setting `primary: false` leaves the body independent even without
  an explicit controller. Giving it an explicit controller also
  opts out by default. Both leave the header at 0 and move the body
  to 150 px.

Before the fix, Incular attached the explicit body controller to
the nested coordinator, producing (100, 50) instead of (0, 150).
The mounted native matrix now agrees for all four forms. Wheel
input also leaves the explicit and opted-out bodies independent.
Mount-time registration and the hit-derived routing both check
eligibility; an independent body cannot join on first input.

List, grid, custom-sliver, and single-child views expose the nested
primary choice. An application that deliberately needs a supplied
position handle to participate can explicitly opt that handle in
with `with_nested_scope_participation(true)`. This is an Incular
extension, not the default for ordinary explicit controllers.

This authored comparison does not add an original upstream
registration to the paired count.
