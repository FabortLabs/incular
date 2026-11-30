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
