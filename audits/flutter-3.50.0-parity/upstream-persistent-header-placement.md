# Persistent header placement and accessibility

The selected originals ran directly from the pinned
`widgets/sliver_persistent_header_test.dart`. The native comparison uses
real persistent delegate headers mounted in a CustomScrollView.

- :851: a leading 550 px sliver and a driven scroll to 745 px leave
  the whole 800 × 200 px header box at (0, -195), with only 5 px in view.
- :945, :974, :1015, :1052: the header's real label is visible at 0 and
  180 px, retained but hidden at 220 px, and absent at 500 px with the
  250 px cache. At 180 px its box still measures 800 × 200.
- :400, :720, :883, :910: a 50 px leading bounce keeps the header at
  y=0 and moves the following list child from y=200 to y=250.
  The scroll, pinned, and floating modes are checked, including
  direct versus convenience construction of the static list delegate.
  Positive pinned scroll at 50 and 150 px puts the following child at
  y=150 and y=50 while the header stays at zero.

Previously a scrolling, non-stretching persistent header moved down
with the overscroll, leaving the gap above the header. The scrolling
persistent header now applies Flutter's negative overlap in paint
space, without changing its layout extent or the separately configured
Incular resizing-header policy.
