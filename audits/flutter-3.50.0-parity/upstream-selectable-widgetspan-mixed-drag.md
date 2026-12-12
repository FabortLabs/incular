# Backward paragraph selection through mixed WidgetSpans

Flutter `widgets/selectable_region_test.dart:6878` starts a triple click
inside the inline “Text E.” and drags backward to the inline “Text B.”
The pinned test passed. The original Incular mount reached the inline
label by hit-testing but produced no selected content because the
region registered only its enclosing mixed paragraph.

A mixed paragraph now contributes its literal byte ranges and its
placed inline children in source order. The browser-independent runtime
test checks the four backward child ranges, the two backward newline
ranges in the outer paragraphs, the exact copied content and the
directed region-wide UTF-16 offsets. It also excludes the unselected
first and last inline labels. The native checks cover literal-fragment
commands, child-owned highlight paint, and a whole-paragraph selection
with inline children at both ends and a multibyte literal in between.

All 26 focused Incular tests passed (inline selection, inline paint,
and paragraph selection events).
