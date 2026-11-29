# NestedScrollView outer clip and motion handoff

Pinned Flutter 3.50.0
`packages/flutter/test/widgets/nested_scroll_view_test.dart:141,1260,1288,1316`
passed. In Incular a real touch gesture starts one pixel below a
104 px neutral sliver header. The compared controller offsets are exact:
54 px gives (54, 0), 104 px gives (104, 0), and 154 px gives (104, 50).
The fixed header remains 104 px high. Material's AppBar is only a
reference fixture; no design-system work is claimed.

In the runtime clip case an overflowing nested viewport starts with
hard-edge coverage. Updating the same mounted viewport to anti-alias
preserves its render identity, updates the render configuration, and
submits anti-aliased coverage in the display list.

## Resizing header and inertia cancellation

Pinned :1345, :1383, :1411 and :1439 passed as well. A neutral resizing
header starts at 200 px and its child shrinks to 104 px. A body drag of
150/200/250 px yields (150, 0), (200, 0), or (200, 50), respectively.
The handoff uses the outer scroll extent, not the collapsed paint size.

A real correlated trackpad inertia-cancel packet adds no displacement
to the two nested offsets, which stay (104, 50). It was formerly ignored
in the runtime. The authored active-motion control also verifies that
the signal stops a driven scroll on the hit path at its current offset,
rather than allowing it to continue toward its old target. Active
ballistic ancestors are considered without single-winner wheel
resolution, and an out-of-range position can settle with zero velocity.
