# Keyboard-extended selection reveals the active edge

These `widgets/scrollable_selection_test.dart` registrations
(:1084, :1176, :1271, :1334) verify real Shift+Arrow selection through
adjacent lazy list items. The pinned Flutter tests use the same Ahem
metrics as the native reference fixture. The Material wrapper sets up
the reference host; no design-system behavior is paired.

Before the fix, the directed selections extended into the right
paragraphs but the scroll position incorrectly stayed at zero when
the active edge left the viewport. The native read-only selection
actions now reveal the edge they actually moved. Horizontal reveal
uses the text-position x coordinate, not the width of a painted caret.
Vertical reveal uses the measured top and bottom of the selected
visual line, not a nominal font height. It converts the point into
the enclosing viewport and changes only that position, preserving
the logical direction for reversed lists. A list that contains only
one endpoint of a cross-boundary selection is not scrolled by this
request.

| Original | Shortcut | Exact offset after successive key operations |
| --- | --- | --- |
| Vertical | Shift+Down | 0, 0, 24, 72 |
| Reversed vertical | Shift+Up | 0, 0, 24, 72 |
| Horizontal | Shift+Down | 64, 352 |
| Reversed horizontal | Shift+Up | 0, 64, 352 |

Each step also asserts the retained paragraph's exact start/end.
All 24 expanded original variants (four sites × six target
platforms) and all corresponding native cases passed. The focused
native run contained 42 tests across the three targets. This compares
platform shortcut policies as selected in the native Linux process,
not independent app runs on all operating systems.

```sh
for platform in android fuchsia iOS linux macOS windows; do
  bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
    widgets/scrollable_selection_test.dart \
    "keyboard selection should auto scroll - vertical (variant: TargetPlatform.$platform)" \
    "keyboard selection should auto scroll - vertical reversed (variant: TargetPlatform.$platform)" \
    "keyboard selection should auto scroll - horizontal (variant: TargetPlatform.$platform)" \
    "keyboard selection should auto scroll - horizontal reversed (variant: TargetPlatform.$platform)"
done
INCULAR_FLUTTER_AHEM_PATH="$PWD/.tmp/flutter/packages/flutter_tools/static/Ahem.ttf" \
  cargo test --locked --offline -j1 -p incular-runtime \
    --test flutter350_scrollable_selection_mouse --test selectable_text_shortcuts \
    --test flutter350_selectable_region_handles -- --test-threads=1
```
