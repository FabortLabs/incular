# Draggable sheet snapping and interruption

The pinned Flutter run executed all 36 selected platform and parameter
variants, plus an unmount regression. The native
`incular-runtime --test flutter350_draggable_sheet_geometry` target had
36 passing tests, including all the comparisons below.

- :362: after the upward fling's release, but before the first
  ballistic frame, the background is still tappable and the sheet
  has exposed row 31 but not row 70. A reverse drag interrupts the
  pending ballistic and hides row 31 again without moving the list.
- :509: the stationary drag sequence snaps to .75, 1, 1, and .5.
  A 1 px/s fling then still settles at the .5 target. Both runtimes
  are checked with the automatic and explicit two-second durations.
- :569: both omitted and empty target lists use minimum and maximum.
  The native shorthand and strictly validated empty-list forms have
  the same behavior, settling first at 1 and then at .25.
- :743: the first 1,000 px/s fling snaps in its direction to .75;
  the reverse one skips across to .25.
- :913: removing a mounted sheet before its release animation's
  first frame detaches the sheet and list without throwing, and no
  subsequent frame request survives the unmount.
