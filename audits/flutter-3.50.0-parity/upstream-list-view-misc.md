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

Line 136 directly invokes Flutter's private sliver-element estimator
with synthetic offsets. It is not claimed by the five mounted tests.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_list_view_misc -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/list_view_misc_test.dart \
  'Cannot scroll a non-overflowing block' 'Can scroll an overflowing block' \
  'ListView reverse' 'ListView controller' 'Resizing a ListView child restores scroll offset'
```
