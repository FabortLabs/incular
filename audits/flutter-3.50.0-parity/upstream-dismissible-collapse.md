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

## Consecutive dismissals and retained-row diagnostic

The exact pinned column smoke case (line 611) removes the lower
foreground first and then the upper foreground without an intervening
owner rebuild. The native counterpart runs both timed gestures in
one mounted column. The remaining upper foreground stays mounted
until its own slide, then both are absent.

The exact Flutter contract test (line 921) passed. The native
regression initially failed because the owner could rebuild and
keep the already dismissed row with the same key, restoring the
foreground with no diagnostic. Debug builds now detect a finished
resize when a new description still targets that same retained
row. The assertion includes the removal instructions. Correct
removal and the release build path do not add this check. All 27
focused widget tests passed, including the existing gesture and
collapse tests and the new diagnostic.
