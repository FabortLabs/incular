# Inline WidgetSpan scaling

The exact originals `widgets/text_test.dart:354,411` passed on pinned
Flutter `ab2912035e160d9cad6306df307576da6128ebdb`.

- At a 1× factor the inline RichText is one 14 px line. Updating its
  containing Text to 5× retains both elements and lays the raw child in
  160 px of unscaled width. The child wraps into three lines and the
  scaled widget and containing paragraph occupy 210 px vertically.
  The same transform applies to paint positions and pointer hits.
- An empty Row inside a span at 0.95× under the original
  502.5454545454545 px constraint lays out without a rounding exception.
  The scaled wrapper clamps its result to the paragraph constraints.

WidgetSpan's scale derives from the effective font size, and scales layout
dimensions and baselines as well as painting. Its retained child is not
replaced when the scaler changes. The focused native checks, including
the previous inline accessibility and paint-order cases, passed
(54 tests). The optional widget devtools feature also compiles and
now exposes a configured text width basis.
