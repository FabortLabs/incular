# Default text style and paragraph width

Pinned Flutter `ab2912035e160d9cad6306df307576da6128ebdb`.
The paired native cases are in
`crates/incular-widgets/tests/flutter350_default_text_style.rs`.

## Inherited and animated styles

- `widgets/default_text_style_test.dart:11`: the mounted Text retains the
  same 10 px, weight-800 style and 123× line height when the ancestor
  changes alignment to justify, disables wrap, selects fade, and caps
  the paragraph at three lines. The same native element is retained.
- `widgets/default_text_style_test.dart:41`: the mounted paragraph starts
  with Flutter's defaults. On update, the paragraph policy, including
  longest-line width and disabled first-ascent height, changes before any
  interpolation. The native test observes 10 px at the start, 15 px at
  500 ms, and the complete 20 px, weight-200 style at 1,000 ms.
- `widgets/text_test.dart:23`: the merge inherits the outer 20 px size,
  replaces foreground and weight, and overrides all six paragraph options.
  The native test additionally updates the outer font size without
  rebuilding the merge descriptor.

## Paragraph width and paint

- `widgets/text_test.dart:1235`: with the extracted Flutter test font,
  the same mounted text wraps into two 14 px lines. Parent width is 800 px;
  longest-line width is 630 px. Both remain centered.
- `widgets/text_test.dart:1269`: the four widgets still share the Column's
  start edge, and only the final right-aligned longest-line widget is as
  wide as the Column.
- `widgets/text_test.dart:1319`: the RTL RichText wraps under the original
  loose 400 px constraint. Native selection boxes and the emitted glyph
  positions and advances stay within the maximum. Shifting alignment
  does not reflow the lines or leave inline placeholder boxes behind.

All six named pinned originals and six native counterparts passed. Run the
native target with `INCULAR_FLUTTER_TEST_FONT_PATH` set to the extracted
pinned tester font so the three geometry cases actually execute.

## Overflow paint and whitespace

The seven pinned `widgets/text_test.dart:1167–1227` cases distinguish real
overflow from a requested mode: the fitting text paints without a clip
in every case; long text paints through a 50×50 clip for ellipsis and
fade, but not for visible overflow. The native test checks the exact
paragraph-local clip (translated by its center placement), the clip
scope around actual glyphs, and the modulated vertical fade in the
overflowing Fade case. Updating the same mounted paragraph removes the
clip and mask when they are no longer needed.

The authored `text_width_basis_clip_probe_test.dart` passes against the
pinned Flutter engine. A no-wrap, longest-line paragraph containing
`"Hi   "` measures 28×14, keeps the visible selection edge at 28, and
does not clip or fade in either direction. Incular's mounted geometry
and emitted paint commands match; no implementation change was needed.
