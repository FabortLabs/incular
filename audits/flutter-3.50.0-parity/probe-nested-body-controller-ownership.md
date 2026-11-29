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

Incular currently attaches the explicit body controller to the
nested coordinator, producing (100, 50) instead of (0, 150). The
native regression is kept runnable with `--ignored` until primary
participation is represented explicitly. The fix must cover both
mount-time registration and the hit-derived drag/wheel path; fixing
only one leaves an independent body able to join on first input.

This authored probe documents a verified mismatch and does not add
an original upstream registration to the paired count.
