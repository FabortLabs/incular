# Inline widget offsets and scaling

Pinned `widgets/widget_span_test.dart:9` passed. A bare widget supplies
the single UTF-16 object replacement code unit U+FFFC at index zero.
A nested span after AAA supplies placeholders at indices 3 and 4, and
negative and past-end indices return no unit.

The new native query follows the actual text and widget leaves without
allocating a flattened string. An extra native capture checks both
surrogates of an astral character, a nested empty wrapper, a Unicode
accented character, and that accessibility speech labels do not change
stored text offsets. All 14 focused text span and layout placeholder
tests passed. This does not change grapheme-based cursor movement.

## Per-font-size inline scaling

The unchanged :26 Flutter fixture passed. Incular now accepts a
font-size-dependent scaler and local WidgetSpan style without changing
placeholder IDs or their text offsets. The mounted native paragraph
uses the same quadratic scale function: explicit font size zero makes
a zero-sized inline box, explicit size 10 wins over the parent size
20, an unstyled child inherits 20, and a spacing-only span uses 14.
The resulting render scales are exactly **0, 10, 20, 14**; the test
asserts actual allocation and transformed child bounds too.

Native nonlinear policies take a deterministic capture-free function.
The legacy scalar accessor estimates at 14 px; real layout uses each
span's font size. Clamps limit the result independently for each size,
and a nonlinear policy does not compare equal to a linear policy with
the same legacy estimate. All 16 focused rich-span and placeholder
tests passed.

## Inline widget scaling in a focused editor

The pinned [editable reference probe](reference-probes/test/editable_widget_span_scaling_reference_test.dart)
uses a real `EditableText` with a custom controller span. The placeholder's
local font size (10) wins over the editor's size (12). Changing from no
scaling to the quadratic scaler changes its actual world-space size from
2×2 to 20×20. The focused editor, mounted inline child, and collapsed
selection remain the same.

The mounted Incular probe uses the same sizes and checks the same retained
identities and offsets (UTF-8 byte 4 corresponds to Flutter UTF-16 offset 2).
Typing after the change still inserts at that caret, after the placeholder.
This is an additional behavioral check for the existing scaling entry,
not another upstream registration.
