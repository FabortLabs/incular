# ListView drag acceptance, reversal, and viewport resizing

Five unchanged originals in `widgets/list_view_misc_test.dart` passed.
The native tests exercise real pointer input, layout, paint, and the
controller rather than substituting an extent formula.

| Line | Paired assertion |
| --- | --- |
| 11 | A ten-pixel drag leaves a 200-pixel child's center unchanged and the scroll position at zero. |
| 39 | A 2,000-pixel text box starts centered at (400, 1000). A ten-pixel drag changes its actual world position. |
| 70 | A tap at (200, 200) reaches the second 350-pixel row in a reversed list and the first when mounted in the forward direction. |
| 118 | The attached controller for the A/B/C list starts at zero. |
| 168 | A 200 ms size transition expands a keyboard from 0 to 300 pixels. A jump to 200 hides the leading child. Reversing the transition restores the 600-pixel viewport, zero offset, the leading paint, and the same attached position. |

Line 136 directly invokes Flutter's sliver-element estimator
with synthetic offsets. It is not claimed by the five mounted tests.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_list_view_misc -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/list_view_misc_test.dart \
  'Cannot scroll a non-overflowing block' 'Can scroll an overflowing block' \
  'ListView reverse' 'ListView controller' 'Resizing a ListView child restores scroll offset'
```

## A held touch cannot restart when the range disappears and returns

The authored pinned `scroll_extent_drag_membership_test.dart` resizes
the actual content from 40 to 320 pixels in a 100-pixel viewport. An
ordinary clamping list that started short does not accept a held
touch just because its range grew. A newly pressed touch does scroll
exactly 32 pixels. If the active list then goes long → short → long
before the next motion, the old drag no longer moves it. A separate
explicit AlwaysScrollable list really did enter the arena at press
time and can consume the same 32-pixel move after expansion.

Native already got the initial short and AlwaysScrollable cases right,
but the retired drag resumed and scrolled 32 pixels when the long range
came back. The layout metric publication now retires a press-time drag
route when its position stops accepting user drags. Withdrawing a
pending scroll recognizer does not cancel a retained row's legitimate
tap, and a completed arena win does not resurrect its losing tap when
the range is withdrawn. The mounted row-tap control uses an explicit
opaque hit target to avoid mistaking a transparent child's hit test for
gesture cancellation.

These authored comparisons add no original registration credit.

A separate pinned `scroll_cross_extent_membership_test.dart` starts a
touch in a vertical list inside an independently scrollable horizontal
ancestor. The inner range disappears before acceptance. A 30-pixel
vertical move does nothing, but a horizontal move from that same touch
then scrolls the already-eligible ancestor by exactly 32 pixels.
The native route now keeps that pending ancestor, drops the expired
axis's callbacks and release path, and never enrols a new viewport
mid-contact. All four pinned authored cases and 81 focused native
checks passed.

The corresponding `scroll_same_axis_extent_membership_test.dart`
keeps two initially eligible vertical positions under one pointer.
When the inner range disappears before acceptance, Flutter and the
native counterpart both keep the outer pending route. The next
32-pixel move advances only that retained ancestor, without requiring
another pointer down. The previous native route stopped both axes'
motion in this case. Neither promotion reopens a drag after a winner
was established. The pinned probe and 59 focused native checks passed.
