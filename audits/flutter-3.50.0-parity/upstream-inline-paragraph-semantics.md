# Accessibility children of laid-out rich paragraphs

Pinned Flutter `ab2912035e160d9cad6306df307576da6128ebdb`
passed `rendering/paragraph_test.dart:849,869`. Both originals
suppress the semantic child of a span that has no selection box.
They use renderer subclasses that return an empty box list. The
new neutral Flutter and Incular fixtures use real layout to cause
and observe the same missing boxes, rather than replacing a renderer
method or matching child names in a dump.

- Truncating the final line removes its A fragment and leaves B
  and C. The retained Incular IDs for B and C do not change.
- A normally sized WidgetSpan exposes its semantic child between A
  and C. Resizing that widget to zero drops only the inline child;
  restoring its size brings it back. The two surrounding fragment
  IDs remain stable. Previously Incular still exposed the inline
  child because it treated a present but empty placeholder rectangle
  as a visible placement.

The fixtures use named text fragments to identify the span boundaries.
They compare the accessibility tree shape and not recognition or
dispatch of a span's GestureRecognizer. All 13 focused native
inline, rich-text layout, and pronunciation checks passed.
