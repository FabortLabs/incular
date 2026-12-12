# Original inline widget alignment goldens

Replay the six unchanged Flutter 3.50.0 registrations at framework commit
`ab2912035e160d9cad6306df307576da6128ebdb`, with the exact embedded tester
font. The Incular scenes mount the same `WidgetSpan` alignments, span text,
colored boxes, checkbox fixture bounds, and nested child. The fixture
checkboxes are plain test geometry, not a design-system implementation.
Each comparison reads all 80,000 pixels from the original PNG and production
WGPU (OpenGL) boundary. A missing renderer is an error.

`bash audits/flutter-3.50.0-parity/replay-original-inline-text-linux.sh`

| Alignment | Yellow outer child bounds (right/bottom exclusive), Flutter | Exact pixels | >1 byte | Total error |
| --- | --- | ---: | ---: | ---: |
| Mixed defaults | (188,0)–(238,55) | 79,776 | 224 | 24,752 |
| Baseline | (188,0)–(238,55) | 79,776 | 224 | 24,752 |
| Above baseline | (188,0)–(238,55) | 79,776 | 224 | 24,752 |
| Below baseline | (188,44)–(238,99) | 79,776 | 224 | 24,752 |
| Top | (188,32)–(238,87) | 79,776 | 224 | 24,752 |
| Middle | (188,13)–(238,68) | 79,552 | 448 | 53,288 |

For the first five alignments the colored child and the checkbox fixtures
agree exactly; the 224 differences are two 112-pixel edge rows of the
embedded 14 px text. For middle alignment, Incular additionally blends
the top and bottom edges of the yellow box and its red child where the
Flutter golden has fully colored or background pixels. The black and white
checkbox edge samples also differ at this fractional position. The peak
channel error is 142 in all six images. These are paired mismatches, not
byte-perfect matches.

## Rounded line height and middle placement

A probe of the pinned Flutter widget tree reports the yellow child at
(188,13)–(238,68) and the red inset at (208,33)–(218,48), before rasterization.
The standalone fixture confirms that the 67.5 px unrounded middle line
occupies 68 px and places its 55 px child at y=13, not y=12.5. The
native layout now applies the rounded-minus-unrounded line height to the
placeholder position; it does not snap layer or pixel coordinates globally.

On the original middle capture the total error fell from 53,288 to
24,803 (53.5%). Only the 224 glyph-edge pixels differ by more than one
byte; 51 other pixels differ by one byte. 79,725 of the 80,000 pixels
match exactly. The five other originals are unchanged. The middle
registration remains a paired mismatch until glyph rasterization matches.

Reference: [pinned placeholder bounds calculation](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/modules/skparagraph/src/Run.h#L435).

The independent Inter probe also confirms this rule outside middle
alignment: below-baseline begins at y=14 with an internal alphabetic
baseline of 13.5625, and above-baseline begins at y=-0.376953125 in a
43 px line. An explicit 20 px child baseline in an integral 30 px line
is unchanged. Both focused Flutter probes and 10 focused Rust line-height
and placeholder controls passed. To replay the Inter probe, set
`INCULAR_INTER_PATH` to the absolute path of
`harness/flutter/fonts/Inter-Regular.ttf`.

## Inline editable children and nested paragraphs

The two additional unchanged originals capture the 800×600 route boundary.
The native fixtures mount real editable text children, not blank boxes
standing in for editors.

- **Text Inline widget textfield**: all 480,000 pixels match exactly,
  including the absence of an unsolicited border on either unfocused field.
  The authored Flutter and native runtime probes additionally tap the
  second inline field, send editing state only to it, then tap the first
  and verify that focus transfers. Neither original is modified.
- **Text Inline widget nesting**: 477,690/480,000 exact; 2,310 pixels differ
  by more than 1 byte (maximum 244, total error 533,526). All six colored
  child boxes match their reference bounds. The nested glyphs themselves
  erroneously inherit dark lettering: the original cyan/teal span ink is
  replaced by (0,34,0,255) at 2,002 pixels. This remains a paired mismatch.

The nested foreground correction keeps the uniform span's color or clear
paint instead of replacing it with the surrounding DefaultTextStyle.
The optimized layout still omits the per-run color table when all spans
paint alike. The original nested scene now matches 479,692/480,000 pixels;
all 308 remaining differences are on glyph edges at y=41 and 55. Total
error fell from 533,526 to 37,240 (93.0%). The original inline editor
remains pixel-identical, and all nine foreground and decoration controls
passed. The nested original is still a paired mismatch.
