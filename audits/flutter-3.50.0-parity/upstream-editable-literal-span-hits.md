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
