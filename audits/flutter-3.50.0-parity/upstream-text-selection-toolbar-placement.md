# Platform-neutral text selection toolbar placement

The pinned `widgets/text_selection_toolbar_layout_delegate_test.dart:9`
pairs against a real retained CustomSingleChildLayout. A 200 × 43 px
toolbar appears at the below anchor (y=500) with 0 or 42 px of space
above. At exactly 43 px it flips above and starts at y=0. All three
frames keep the same mounted child and use its measured size.

A separate reference probe and native control check horizontal
placement. A 775 px anchor clamps a 200 px toolbar to x=600 in an
800 px overlay. Forcing it below uses the other anchor (center x=400,
left x=300); forcing it above with an anchor near the top-left clamps
both coordinates to zero. This verifies the core delegate, not any
Material or Cupertino toolbar or their overflow visuals.

## Editable selection anchors versus a caret or pointer

Four design-neutral pinned WidgetsApp probes mount a real
`EditableText` context menu and observe its advertised anchors.
With the editor at (40, 40) and Ahem at 14 px, the single-line
range 2–8 anchors at x=110, not at its trailing caret x=152.
A two-line selection uses the full 400 px editing region with
x=240 and top/bottom y=40/68. Before the fix, the native menu
used (68, 54) for that two-line selection.

Under perspective, Flutter projects the editor's opposite corners,
then uses local selection endpoint offsets within that region.
Both the range and the collapsed caret at offset 5 keep x=110;
the lower menu anchor is clamped to y=40+14/1.14. This is different
from projecting the handle tips themselves. Incular now uses
the shared selection geometry for touch and programmatic menus;
right-click stays at the pointer and spelling keeps its separate
placement.

All four pinned probes and 66 focused native toolbar, scrolling,
clipboard and spelling tests passed. The native tests mount the
neutral toolbar and check the actual builder input plus unchanged
focus and selection. The authored probes add no registrations or
design-system comparisons.
