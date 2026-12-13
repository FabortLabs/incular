# Mouse click granularity and desktop selection lifetime

Seven pinned cases in `widgets/selectable_region_test.dart` passed:
desktop application deactivation (1124; Linux, macOS, Windows), the
single-paragraph word and paragraph drag sequences (1970, 2216), the
three multiple-widget word drag directions (2039, 2094, 2162), and
clipboard copying from partial endpoints (3640; Android, Fuchsia,
Linux, Windows). The native tests use the retained gesture/input path
and pointer positions obtained from the actual shaped paragraphs.

Incular previously collapsed the caret on the second click. The
selection region now keeps each mouse device's click sequence local,
uses word boundaries from the second down, and selects logical
paragraphs on a third. Dragging outside the initial glyph box, crossing
other labels, reversing direction, and retreating to the original word
do not strand older ranges. A real drag resets the click sequence.

The desktop app's inactive transition clears focus without clearing
the selected word, and reactivation restores focus without changing
the selection. Ctrl+C copies exactly the selected text from the first
offset to the last, with no injected separators. Target shortcut policy
is set for each original platform variant; the native host here is Linux.
Non-mouse multi-tap selection, Shift-click and all third-click WidgetSpan
cases remain separate. All 23 focused native input and selection tests passed.
