# EditableText Home and End

Nine exact registrations in `widgets/editable_text_test.dart`
passed against Flutter `ab2912035e160d9cad6306df307576da6128ebdb`
and the native `flutter350_editable_home_end` fixture.

The 400-pixel, right-aligned raw editor uses the pinned FlutterTest
font and fourteen-pixel geometry. Font registration uses
`INCULAR_FLUTTER_TEST_FONT_PATH`; the fixtures do not use
Material or Cupertino widgets. Tests focus the mounted editor and
drive real key down/up events, observing the resulting selection,
keyboard cause, and where required its cursor affinity or scroll.

- :8152 and :8512 cover hard line delimiters, selection anchors,
  collapsed affinity, and Apple vs. non-Apple behavior.
- :8267 and :8390 use the same soft-wrap boundaries (29, 58, 84).
  Linux stays at the current boundary; Windows, Android, and
  Fuchsia continue to the neighboring wrapped line on repeated
  Home and End. Plain Apple Home and End leave the caret alone.
- :8648 reverses a Windows Shift selection twice without snapping
  back to the anchor. :9145 and :9229 cover the document-edge
  shortcuts and their lack of a counterpart on Apple platforms.
- :8734 and :9067 check macOS document-edge scroll offsets and
  the selection-preserving and selection-expanding paths.
  Existing positive-extent native controls also passed.

Previously a second End stayed at 58 on Android, Fuchsia, and Windows:
the wrap check asked for the line identified by the shared byte offset
rather than the line selected by its upstream affinity. The fix tests
the preceding scalar's laid-out line before crossing the wrap; it does
not cross a real LF or CRLF. For non-collapsed selections, equality in
the original Dart tests checks the ordered range, not its stored
affinity. The native comparisons likewise do not infer a stored
affinity from that equality.

The nine focused counterparts passed, as did 49 neighboring native
shortcut, deletion, and scroll regressions.

## Shift selection across soft wraps

The originals :8792 and :8921 passed for all six platforms.
Both Shift keys preserve anchor 32. Repeated Home stays at
29 on Linux, reaches 0 on Windows, Android, and Fuchsia, and
expands to document start on Apple platforms. Repeated End
similarly stays at 58 on Linux, continues to 84 on the three
wrap-continuing platforms, and stays at the document end on
Apple platforms.

The authored `editable_wrapped_range_affinity_test.dart` fixture
also sets an existing range's stored affinity to the opposite of
its visual extent. Previously Linux Shift+End extended (32, 58)
to (32, 84) even though the current line had already ended. The
line command now derives the affinity of the selection edge from
its direction, as Flutter does. Linux leaves both tested ranges
untouched and sends no selection callback; Windows extends each
range once and reports the keyboard cause. No upstream credit
is added for that authored case. The complete native Home/End
fixture now passes 12 tests.

## Word and line selection shortcuts

Pinned originals :12391 and :12537 passed on all six platforms.
:12691, :12792, and :12973 passed on their macOS variant.
The selection inputs are retained raw editors; the key sequences
use the same platform modifiers (Alt/Control for words, Command/Alt
for lines).

The word sequence exercises shrink, extension and reversal in both
directions. Apple collapses at the anchor before extending past it;
other platforms extend directly past it. Across hard line breaks,
repeated line operations stop at the boundary. Apple's expansion
grows the farther range edge without replacing the opposite extent,
while the non-Apple commands keep the original anchor. The eight
macOS wrapped-range orderings and the opposite-direction document
expansion also match. All 17 native counterparts passed.

## Visual column on vertical movement

The authored `editable_vertical_wrap_affinity_test.dart` asserts
four actual keyboard moves at offset 58 in the right-aligned editor.
When the caret is upstream, moving Up/Down goes to 28/83. When it
is downstream, Up/Down goes to 32/86. All four resulting carets
have downstream affinity.

Previously both sides of the same soft wrap went to 29/84 and
returned upstream positions. Movement now starts on the correct
laid-out line and keeps the visual caret column, clamped to the
same content edge as the painted caret. It does not use trailing
whitespace outside the caret's drawable width as that column.
Forty-seven focused native keyboard and scroll checks passed.
The new authored probe does not increase the upstream count.
