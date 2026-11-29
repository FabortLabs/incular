# Selection around and beyond a scrollable

Ten expanded unchanged pinned Flutter runs passed for six sites in
`widgets/scrollable_selection_test.dart`. The corresponding native
comparisons use real pointer events, the mounted lazy rows and, when
relevant, the native memory clipboard.

| Original | Native result |
| --- | --- |
| :503 | A 10px-high viewport scrolls on both successive held frames; releasing leaves it settled. |
| :1413 | A touch long press in 50px padding, moving into the content, then release runs without a crash. |
| :1449 | Still fails: a touch long press starts in padding and its first move is already beyond the list. Native leaves the offset at zero instead of starting auto-scroll. This is a real opt-in regression test, not a claimed match. |
| :1674 | A mouse selection from outside crosses a pre-scrolled inner list, selecting the two outer ranges and the entire visible inner row without changing its offset of 1000. |
| :1822, :1890 | Both offscreen endpoints are preserved; Command+C on Apple platform policies and Ctrl+C on the other four policies copy exactly `em 0It` despite both text rows being outside the viewport. |

For :1674 the previously flattened screen order could place a
partially clipped inner row before the outer text above the viewport,
omitting that row from the selection. Viewports now provide ordered
selection groups: parent ordering uses the viewport's own bounds
and rows are ordered within it. This does not force any additional
rows to materialize or scroll a list whose selection started outside.

The native regression set ran 26 list/selection tests, 17 adjacent
handle tests and four keyboard/clipboard tests, with only the known
touch-padding failure ignored. To reproduce it, run:

```sh
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_scrollable_selection_mouse \
  a_long_press_in_padding_can_first_move_past_the_scroll_edge -- --test-threads=1 --ignored
```
