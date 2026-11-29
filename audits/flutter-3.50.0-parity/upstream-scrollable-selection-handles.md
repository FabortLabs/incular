# Scrollable selection handles, select-all, and nesting

Ten unchanged pinned Flutter runs represent six original sites in
`widgets/scrollable_selection_test.dart`. The native cases mount the
actual selectable region, list slots, focus and selection handle widgets;
they do not drive a selection controller directly to fake a gesture.

| Original | Native result |
| --- | --- |
| :801, :847 | Ctrl+A or Command+A on the corresponding six platform policies selects all 13 visible rows completely without scrolling or exposing row 13. |
| :888 | A normal long press selects bytes 0–4 and displays both handles. Dragging the real end handle past the edge scrolls repeatedly to 4200 and selects every byte in the final four mounted rows. Holding it inside the edge does not scroll. |
| :961, :1023 | Handle drag moves the viewport on successive frames, then releasing either handle stops it while substantial scroll range remains. |
| :1730 | Selecting bytes 2–12 and 0–2 across adjacent inner rows survives scrolling both viewports away. The inner viewport returns with its own offset at 2000; moving it back to 1000 restores the exact ranges on the same retained endpoints. |

Previously, the active handle changed the range but never started the
viewport driver: every held sample left offset zero. The handle now
retains its original viewport ownership through logical edge swaps
and lazy row recycling. It extends the correct logical edge after
each layout pass, using a visible hit while preserving the actual
outside pointer to clamp the selection. It shares the existing scroll
ownership and release cancellation; it does not start a second driver.

Native inspection can still identify parked elements; this does not
mean the viewport paints or exposes those rows as visible. Likewise,
native keyboard platform policies were tested in the Linux process, not
on separate physical OS devices. All 54 focused native tests passed.
All 32 pinned registration sites in this source file now have paired
behavioral comparisons; authored controls are not additional sites.

```sh
INCULAR_FLUTTER_AHEM_PATH="$PWD/.tmp/flutter/packages/flutter_tools/static/Ahem.ttf" \
  cargo test --locked --offline -j1 -p incular-runtime \
    --test flutter350_scrollable_selection_mouse --test flutter350_selectable_region_handles \
    --test selectable_text_shortcuts -- --test-threads=1
```
