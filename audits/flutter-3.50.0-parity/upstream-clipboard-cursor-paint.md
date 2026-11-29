# Caret paint after clipboard paste

The four originals in `widgets/editable_text_cursor_test.dart` cover a
wider caret (:97), a 3-pixel corner radius (:156), and two Apple-platform
height variants (:992, :1063). All regular behavior assertions passed
on pinned Flutter. The runner explicitly skipped the original golden
image assertions; the full images are not credited as matches.

The authored `clipboard_cursor_paint_test.dart` replaces the external
goldens with six direct paint checks. It long-presses the actual raw
editor, opens its selection toolbar, and taps a real Paste button. It
uses the same 15-pixel width, clipboard values, requested height and
radius as the originals, with a shared Ahem font for stable metrics.
All six passed.

Native checks also inject clipboard text and dispatch the real press
and toolbar click. The resulting focused editor emits one opaque blue
caret, collapses its selection at the pasted text's end, and closes the
toolbar. Android paints the 15×20 rectangle or the requested rounded
shape. iOS and macOS paint 15×22 by default and 15×32 for an explicit
30-pixel height. Both Apple heights center on the line, and active
rectangular clips leave the full cursor visible. The rounded command's
corner is outside the fill; its center is inside. All four native tests
passed, covering both Apple platforms. No production change was needed.
