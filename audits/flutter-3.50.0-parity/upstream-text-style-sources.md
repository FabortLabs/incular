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

## Ambient rich Text

- `widgets/text_test.dart:101`: `Text::rich` applies the three scoped
  spacing overrides to the outer style and the span style. The line
  height override updates its strut from 0.9 to 2.0. Removing the scope
  removes the overrides and restores the strut to 0.9. Raw RichText
  continues using its explicit settings.
- `widgets/text_test.dart:263`: the mixed plain, italic and bold spans
  inherit the 20 px parent size without losing their font styles. The
  emitted glyph runs draw at the inherited size.
- `widgets/text_test.dart:293,322`: the original long phrase, one-line
  ellipsis, and 20×40 RTL inline widget mount without failure. The
  truncated child still has valid layout; it paints no glyphs and the
  original tap cannot hit it through the paragraph.

All four originals passed. The style-source target and 41 adjacent
native geometry, scaling and inline-box cases passed with pinned fonts.
Inline child scaling at non-unit factors is a separate comparison.

## Retained text edge behavior

Four more exact pinned originals passed. The native fixtures use the
engine and retained tree rather than comparing widget names.

- `widgets/text_test.dart:1358`: range 2..2 on "hello" has no selection
  boxes at width 1,000; the adjacent nonempty range has boxes.
- `widgets/text_test.dart:1732`: changing the original opaque color
  to the original translucent color under zero opacity does not
  request layout or replace the text layout. The paragraph and its
  glyph hit geometry still work before layout or paint; subsequent
  zero-opacity painting issues no glyph draw.
- `widgets/text_test.dart:1864`: all six changing spoken headings
  retain heading level one and LTR direction. Native controls check
  that explicitly supplied levels two through six also survive.
- `widgets/text_test.dart:1892`: the mounted "X" lays out and paints
  safely in a zero-size box.

These four native cases and fourteen neighboring dry/intrinsic cases
passed.

## Discretionary mark width and alignment

Two authored pinned Flutter probes check "abc\u00adde" at font size 10
and loose width 49. Hidden marks produce a 30×20 paragraph; a painted
manual mark expands it to 40×20. In both base directions, the first
line's literal selection remains (0,0)–(30,10) for left, center and
right alignment. The second line stays left, or shifts by half or all
of the available width for center or right alignment. Native tests
verify all twelve configurations, plus the drawn glyph count and
unchanged metric width of the first literal line.

The paint-only mark now contributes to the paragraph width and visual
alignment without becoming selectable text or widening the line metric.
Both Flutter probes and 77 focused native painter and mounted-text tests
passed. Authored probes do not increment the original-test count.
