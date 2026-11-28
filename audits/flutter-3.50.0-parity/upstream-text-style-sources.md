# Raw rich text and inherited Text style

All three pinned originals below passed on
`ab2912035e160d9cad6306df307576da6128ebdb`. The paired native fixtures
are in `crates/incular-widgets/tests/flutter350_text_style_sources.rs`.

- `widgets/text_test.dart:147`: raw RichText does not apply MediaQuery's
  line-height, letter-spacing, or word-spacing accessibility overrides.
  Its explicit strut height stays at 0.9. The native test also verifies
  absence of DefaultTextStyle's size and color and paints the unchanged
  14 px span instead of inheriting the enclosing text scale.
- `widgets/text_test.dart:1137`: plain Text's resolved style retains the
  package-qualified primary family and the three ordered fallback names.
- `widgets/text_test.dart:1715`: plain Text honors the overflow mode from
  its resolved TextStyle before consulting DefaultTextStyle's paragraph
  fallback. The native test verifies that Fade creates a mask, and an
  explicit Text overflow takes precedence and removes that mask.

The paired tests and 40 focused retained paragraph, inline box and text
height regressions passed.
