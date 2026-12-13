# Dismissible gestures in scrolling lists

Five exact cases from the pinned `widgets/dismissible_test.dart`
passed on Flutter: lines 263, 280, 297, 332 and 566. The paired native
fixture mounts a nine-row, fixed-extent list with keyed rows in a padded
800 by 600 viewport. Both the row and the list use the reference
`DragStartBehavior.down`. Real pointer events enter the same widget
tree and gesture arena as other mounted inputs; the fixture advances
compositor frames and removes dismissed rows in the owner's next update.

- A vertical list lets horizontal drags and 1,000 px/s flings
  dismiss in both directions. A horizontal list lets vertical drags
  dismiss up and down. The parent remains scrollable but does not
  move during the cross-axis gestures.
- Returning to the exact press position with release velocity does
  not dismiss in either direction. The same nonzero fling gestures
  subsequently dismiss rows and report the correct direction.
- Setting only `startToEnd` to a threshold of 1 blocks that fling
  without blocking a fling in the opposite direction.

All five native counterparts passed, checking ordered callbacks,
actual removal from the retained row tree, and no scroll offset drift.

## Foreground lifetime while the fling animates

The two exact pinned registrations at 656 and 677 passed. Both use
1,000 px/s left and right flings and pump an initial frame to start
the slide. At a further 100 ms, the foreground is still mounted; at
300 ms it has left as the collapse begins. The native paired tests
use the same event speed, frame intervals, order of items, and actual
retained foreground labels. All seven focused native cases passed.

## One-way gestures and writing direction

Thirteen exact pinned registrations passed: 351, 368, 383, 401,
420, 437, 453, 470, 489, 504, 519, 534, and 551. The native matrix
checks both the rejected and accepted gestures in an actual ListView.
It changes the inherited text direction for all left/right combinations
and tests fixed up/down independently of reading order. Each accepted
motion checks the reported direction and removes the intended row,
including the two-row sequences. The threshold-of-one test completes
a full drag without dismissing, then dismisses the same row the other way.

The Flutter cases at 420 and 470 say “fling” but use the default drag
helper. The native matrix covers those exact drags plus real flings
with the same direction settings. All ten native test functions passed,
including the eight horizontal and four vertical one-way variations.

## Confirmation, update callbacks, and short gestures

The five exact Flutter cases at 587, 698, 711, 724, and 1073 passed.
The native tests send four five-pixel moves with a rebuild in between
and check that settling does not assert or dismiss the row. This is
the no-assertion smoke case, not a claim about preserving active drag
state across arbitrary widget replacements. Two orientations exercise
a 30-pixel short fling using the reference driver's 50 samples and
600 microsecond sample interval; the intended rows stay mounted.

The confirmation test exercises true, false, and absent asynchronous
answers in both horizontal directions. It verifies exactly one
direction-specific callback per release. Only true removes the row.
The onUpdate sequence checks 20% initial progress, both previous and
current threshold flags on success, reset to 0 after a short gesture,
and the same reset after a declined confirmation. All 14 focused
native test functions passed.
