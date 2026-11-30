# Dismissible collapse background

The exact pinned Flutter test `widgets/dismissible_test.dart:642`
passed. Flutter retains the selected background in a sized box with
its pre-collapse dimensions and applies a clipped SizeTransition. The
foreground leaves when collapse starts, without shrinking the layout
of the background itself. The default directional alignment follows
SizeTransition's start or top behavior on the non-animated axis.

Incular dropped the background at the slide-to-collapse boundary. Two
native regressions failed against that implementation before the fix.
The corrected widget keeps the primary background through a right
swipe and the secondary background through left and up swipes. Real
input and frame tests verify the foreground is removed, the chosen
background stays at 100 by 100, the other background is unmounted,
and only the collapse axis becomes smaller.

All 16 focused Dismissible tests passed after the fix.
