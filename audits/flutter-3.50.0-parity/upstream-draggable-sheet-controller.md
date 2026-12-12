# Draggable sheet controller lifecycle

Pinned Flutter passed the three selected controller registrations.
Their native counterparts run in
`incular-runtime --test flutter350_draggable_sheet_geometry`.

- :1481 and :1520: both runtimes gate the controller before mount;
  after mount, the .5 extent and 300 px height and conversions are
  usable. Flutter raises assertions for unattached access, out-of-range
  input and zero-duration animateTo. Incular returns typed absence for
  unattached access, clamps out-of-range commands and treats duration
  zero as immediate, so both original API cases are paired mismatches.
- :1824: the controller now reports one debug creation at allocation
  and one disposal for the same identity when its last owner drops.
  Cloning does not create another tracked object.
