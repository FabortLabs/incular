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
