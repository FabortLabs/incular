# Editable literal span routing and scroll offsets

Pinned originals `rendering/editable_test.dart:357,1167,1294,1366,1405,1454`
passed. Incular's retained editable now shapes literal styled spans using
the editor's own layout and hit tests the same grapheme advances after
subtracting the painted viewport offset. Exact pinned Ahem geometry
matches at the start and end of a word, within a 26-pixel spacing gap,
within a justified space, and after both horizontal and vertical scroll.
The text field's own box is still hittable past the final glyph without
inventing a span hit, and an off-box point does not hit.

The retained plain-text read is available before layout and after
styled nested spans are rebuilt. A committed edit invalidates old span
ranges; hidden and composing content continue through the ordinary
editor path. The authored Flutter and native tests dispatch a real tap
to a recognizer on the B span of a read-only EditableText; A does not
invoke it. Twenty-four focused editable span, paragraph gesture and
RenderEditable default checks passed. This comparison does not cover
retained child widgets inside an editable `WidgetSpan` or span-specific
accessibility nodes.

## Editable WidgetSpan children use the same painted viewport

Pinned `rendering/editable_test.dart:1490,1530,1736,1841,1922` passed.
The low-level inline span API maps retained children to object replacement
positions in the controller's UTF-8 text. The Flutter fixture's fake
delegate keeps plain text separate; the native assertion maps to the
same displayed composing ranges. The default forced strut of an ordinary
editable stays unchanged; raw inline content does not force its 10 px
text metrics over a 14 px child. One and three inline boxes measure
exactly (40,0,14,14) and (40,0,42,14); a 100 px vertical offset moves the
composing geometry to y=-100.

A separate display-list check observes the actual child color rectangle
move by the fixed scroll offset without relayout and disappear when the
committed text no longer matches the span tree. Nested child hits at
x=41,55,69 retain the pinned A/B/C order both before and after scrolling
through ten empty lines. The exact off-glyph points distinguish a box-only
hit from a hit outside the editor. Ten focused editable checks and three
ordinary paragraph regressions passed. Wrapping, intrinsic widths, and
span-specific accessibility remain separate comparisons.

## Wrapping and dry intrinsic queries with nested WidgetSpans

Pinned `rendering/editable_test.dart:1575,1623,1680,1777` passed.
With the original 75 px width, the first two 14 px widget boxes stay
at x=40 and x=54; the third wraps to (0,14), both when consecutive
and when nested. Alternating literal H/I and a following widget
retain the pinned composing rectangles on the second line.

Before any live layout, a 2× editor containing four 10 px letters
and a 14 px inline child measuring “one two” reports minimum width
80, maximum width 179 (including the one-pixel caret gap), and
both intrinsic heights 40. The child is measured at its own minimum
and maximum rather than scaled a second time. The same maximum
is available after layout. Twenty-four focused editable tests passed.

## Signed UTF-16 word position

Pinned `rendering/editable_test.dart:2096` passes with the debug assertion
for a signed negative position. The laid-out native editor now exposes
the same signed UTF-16 query, independent of committed selection and the
pointer gesture path's nonnegative UTF-8 offsets.

The authored pinned `editable_signed_word_position_test.dart` and native
fixture compare negative and zero/start affinity, whitespace, both caret
affinities inside an emoji surrogate pair, and the upstream collapsed caret
at and past document end. They also verify that obscured text bypasses
validation below the end and selects the whole document. The original and
authored Flutter Linux debug cases and 27 focused native tests passed.
The release fallback (native end versus web start) follows the pinned
contract but was not executed in a release engine.

## Read-only literal-span accessibility

The authored pinned `editable_literal_span_semantics_test.dart` exercises
Linux and macOS semantics branches on the pinned Linux engine. A read-only
unobscured editor containing AB announces separate A and “Open help” nodes
on Linux. The latter is a link; dispatching its tap action by semantic node
ID calls that span's own callback once, without changing the controller.
Replacing only the spoken label keeps both fragment IDs. Bounds follow
the actual B glyph's rounded selection box plus a four-pixel margin, not
the label's longer width. The reference and native fixtures each compare
against their own glyph metrics. Flutter's subpixel glyph edge can round
one pixel differently; this does not assert byte-identical text rasterization.

On the macOS target the same native tree drops the link and emits one
attributed editable value. The spell-out range is shifted by the first
span's UTF-16 length; a stale activation no longer fires. A native control
obscures the text and confirms that only bullets are announced, never
the unmasked label. Both authored Flutter cases and 18 focused native
editable-span and paragraph-gesture tests pass. This is authored coverage
and adds no upstream registration. Scroll-specific fragment geometry
and a native screen reader session were not tested.
