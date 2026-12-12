# Hover and tap routing during touch and trackpad scroll

The exact Flutter `widgets/scroll_activity_test.dart:217` registration
passes unchanged on the pinned checkout. The mounted counterpart runs
the same four phases through touch events, absolute trackpad pan/zoom
events, mouse hover packets, and a child tap handler. Both mount 30 rows
of 100px, make the leading-edge drag 200px, and release a 200px fling
at 1,000 logical px/s.

- A mouse hover during an active touch drag does not reach row 3.
- A tap during touch inertia stops it without invoking row 3's handler.
- A mouse hover during an active trackpad drag reaches row 3.
- A tap during trackpad inertia reaches row 3.

The native checks require active motion at each input boundary, so a
test cannot pass by waiting for the scroller to become idle. The
existing trackpad axis and nested gesture tests also pass. No routing
change was necessary for this case.
