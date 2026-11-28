# TextPainter minimum intrinsic width

An authored test against pinned Flutter 3.50.0 measures the actual
Ahem advances at 10 logical px. Incular now exposes minimum intrinsic
width next to its existing maximum. The minimum uses shaped word-break
opportunities (10 for `X X X`), not the current box width; limiting the
paragraph to a single line makes it the full 50. Hard breaks, trailing
spaces, empty paragraphs and unbounded two-line-configured sources
match, including 40/110 for `X X XXXX XX` and 80/180 for
`XXXXXXXX XXXX XX X`. A 120-pixel inline box between two shaped
styled fragments contributes 120 to the minimum and 160 to the
maximum. Invalidated/disposed painters cannot return old metrics.

The extra intrinsic shape is computed once per paragraph/font
generation and reused across constraint changes. Width-only static
queries do not perform that extra measurement. The two authored
Flutter cases and 63 targeted Incular cases passed, with a final
focused run asserting the inline-box maximum numerically.

The upstream registration `painting/text_painter_test.dart:1007`
is explicitly skipped and is not credited. The current pinned reference
also exposed a distinction not included in this change: with maxLines
2 and a 35-pixel clamp, `X X XXXX` reports minimum 10 instead of its
unbounded 40. This pass does not claim width-dependent minimums for
clipped multi-line paragraphs or custom ellipsis.

## Explicit overflow markers

A later pinned Flutter probe supplies the two-glyph ellipsis `ee` to
`XXXXXX` under width 35. The visible line paints one source glyph
and both shaped marker glyphs; the source line metric is 10, and only
the first byte can return a selection box. The plain source stays
`XXXXXX`; both intrinsic widths are 60. Removing the marker restores
ordinary two-line wrapping with no overflow.

Incular now supports this on the retained TextPainter. An explicit
marker shares real shaping and style runs with the paragraph but
cannot overwrite the standard ellipsis cache. The source range,
overflow flag, line metrics and selection boxes exclude the synthetic
suffix. The pinned probe and 64 focused painter/bidi tests passed.

### Carets at the marker

At width 35, clicks within or beyond the two-glyph marker no longer
return synthetic source offsets 2 or 3. Seven positions in each
paragraph direction match Flutter's retained byte offsets and
affinities exactly. A marker that cannot fit at widths 5 or 15
leaves a zero-width soft line. The narrower case's click mapping to
an otherwise unpainted source glyph is a separate comparison.
Both pinned cases and 65 focused native tests passed.

### Empty terminal lines keep source hit geometry

At widths 5 and 15, the two-glyph marker cannot paint. Flutter
nevertheless maps points on the empty last line to the first source
cluster's start or end, split at its shaped midpoint. An RTL blank
line uses the right-aligned origin. Incular now retains only this
hit-test geometry, not a visible glyph or selection box. Four positions
match for each width/direction combination both on a single line and
after an earlier hard line break. The pinned probe and 66 focused
native tests passed.

A capped multiline painter is not subject to the uncapped ellipsis
intrinsic-width rule. The pinned example with two lines, marker `ee`,
and `X X X X X` reports 10/90 before and after constraining width to
35; only the finite layout overflows. The [pinned SkParagraph
implementation](https://raw.githubusercontent.com/google/skia/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/modules/skparagraph/src/ParagraphImpl.cpp#L205-L220)
confirms why the single-line and uncapped cases differ. Both reference
probes and 67 focused native cases passed.

### Source shaping stops before the marker

DejaVu Serif forms ordinary `fi` as one glyph. Before the fix,
Incular also ligated the retained `f` in `fWWWW` with a custom
marker `i`, causing the first source byte to lose its selection box.
The pinned Flutter probe keeps that source box with both `i` and a
nonjoining `#` control. Its line metric is the standalone f advance;
selecting the final visible source byte includes the painted marker
in that box, but selecting only hidden bytes returns no box.

The marker now starts a separate shaping item using its inherited
style. The zero-size, out-of-flow item is not exposed as a placeholder.
TextPainter projects the marker only with a real selected source
tail; generic retained widgets' selection projection is unchanged.
This follows [pinned Skia's separate marker shaping](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/modules/skparagraph/src/TextLine.cpp#L689-L745).
The authored Flutter test and 71 targeted Rust regressions passed.
Both sides use `INCULAR_PARITY_LIGATURE_FONT` for the same font file.
