# Selection around and beyond a scrollable

Ten expanded unchanged pinned Flutter runs passed for six sites in
`widgets/scrollable_selection_test.dart`. The corresponding native
comparisons use real pointer events, the mounted lazy rows and, when
relevant, the native memory clipboard.

| Original | Native result |
| --- | --- |
| :503 | A 10px-high viewport scrolls on both successive held frames; releasing leaves it settled. |
| :1413 | A touch long press in 50px padding, moving into the content, then release runs without a crash. |
| :1449 | The touch can begin with a long press in padding and move past the viewport in one update, and the originating viewport still starts auto-scrolling. |
| :1674 | A mouse selection from outside crosses a pre-scrolled inner list, selecting the two outer ranges and the entire visible inner row without changing its offset of 1000. |
| :1822, :1890 | Both offscreen endpoints are preserved; Command+C on Apple platform policies and Ctrl+C on the other four policies copy exactly `em 0It` despite both text rows being outside the viewport. |

For :1674 the previously flattened screen order could place a
partially clipped inner row before the outer text above the viewport,
omitting that row from the selection. Viewports now provide ordered
selection groups: parent ordering uses the viewport's own bounds
and rows are ordered within it. This does not force any additional
rows to materialize or scroll a list whose selection started outside.

Before the :1449 fix, the padding touch lost its selection start, so
holding the pointer outside did not advance the offset from zero.
Padding is now resolved to the closest visible paragraph for word
selection, without replacing the true touch start used to choose the
scrolling viewport. The accepted long press takes over only its own
ordinary gesture stream. Subsequent frames extend its selected word
after viewport layout. A short padding tap still leaves both focus
and selection unchanged; releasing halfway down stops the scroll.
These are controls, not additional upstream registrations.

The focused native set passed 48 tests across the list, handle, and
keyboard/clipboard targets, without ignored cases when the pinned
Ahem font is configured:

```sh
INCULAR_FLUTTER_AHEM_PATH="$PWD/.tmp/flutter/packages/flutter_tools/static/Ahem.ttf" \
  cargo test --locked --offline -j1 -p incular-runtime \
    --test flutter350_scrollable_selection_mouse --test flutter350_selectable_region_handles \
    --test selectable_text_shortcuts -- --test-threads=1
```
