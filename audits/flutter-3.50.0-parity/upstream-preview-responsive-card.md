# Responsive controls for a widget preview

The six exact pinned `responsive_layout_test.dart:125` variants passed:
250, 300, 350, 400, 520 and 560 logical pixels wide, each at 800 high.
They share one upstream registration site. The mounted neutral Incular
counterpart uses the actual zoom viewport, brightness scope and soft restart
boundary. It verifies nonempty, in-window, disjoint rectangles for the
three groups and separately for all the individual control targets at
each width, including the controls inside the zoom group.

The groups form centered wrap runs instead of overflowing a fixed row.
When the neutral text labels need more room than Flutter's themed icons,
the nested groups can wrap too. At every size, a real pointer changes zoom
to 125%, toggles the preview subtree's brightness to dark and updates the
tooltip, and soft-restarts only that subtree. Fixed geometry, iconography,
and styling from Material and Cupertino are not parity targets.

This result does not cover the no-preview toolbar from line 41.

All 13 focused native zoom, viewport, search and restart tests passed.
