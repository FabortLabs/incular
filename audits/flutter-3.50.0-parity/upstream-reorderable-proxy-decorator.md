# Animated reorderable proxy decoration

The pinned `widgets/reorderable_list_test.dart:450` passed unchanged.
The native test presses the first label in a four-row sliver and drags it
50 pixels. The keyed decoration is absent until the drag, identifies index
zero, and follows the live lift animation. The native retained display
list has full opacity at lift, 0.75 halfway through the 250 ms lift,
and 0.5 at the end, with no fade on other rows.

After release the fade reverses: 0.75 halfway, full opacity at the
250 ms endpoint, then the transient decoration unmounts on the next
tick. The label's actual mounted element is identical before, during,
and after the drag; its state is not recreated by the decorator.
Both focused native reorder suites passed.
