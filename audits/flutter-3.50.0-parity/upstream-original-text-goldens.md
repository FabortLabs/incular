# Original centered and background text goldens

Reference: Flutter 3.50.0 framework commit `ab2912035e160d9cad6306df307576da6128ebdb`,
`packages/flutter/test/widgets/text_golden_test.dart`. The replay runs the two
unchanged Flutter registrations and compares their generated PNGs with actual
200×100 WGPU readbacks from the corresponding retained Incular widget trees.
It extracts the tester's default embedded **FlutterTest** face directly from
the pinned engine. The OpenGL backend requires a real WGPU adapter; a missing
adapter is not a pass.

`bash audits/flutter-3.50.0-parity/replay-original-text-goldens-linux.sh`

| Original capture | Exact pixels | Pixels differing by more than 1 byte | Maximum channel error | Sum per-pixel maximum channel error |
| --- | ---: | ---: | ---: | ---: |
| Centered | 19,860 / 20,000 | 140 | 157 | 17,850 |
| Centered.wrap | 19,482 / 20,000 | 518 | 157 | 61,348 |
| Background | 19,720 / 20,000 | 280 | 29 | 5,040 |

Centered and Background differ only on rows y=0 and 14, with half-coverage
glyph edges in Incular instead of Flutter's full/empty edge rows. The wrapped
image also differs on rows y=14, 28, and 42 at line transitions. The centered
glyph interiors and the independent translucent background paints away from
those rows agree exactly. See [editable selection paint](upstream-editable-selection-paint.md#why-the-last-glyph-rows-differ)
for the separately reproduced TrueType interpreter difference at 42 device
pixels per em. Both registrations remain paired mismatches; successful capture
is not a parity pass.

The first comparison used the tool's similarly monospaced static Ahem face
and is superseded by these exact-face captures. Ahem has different vertical
metrics and cannot establish raster parity with FlutterTest.

## Original strut goldens

The same harness replays all six original strut registrations with the same
embedded face, left-to-right direction, and 200 px text width. Flutter's
test-font manager resolves unknown family names to its first family, including
the lowercase `ahem` at the end of the sample's fallback list. The local
fixture retains the missing family names and supplies the equivalent
registered face when resolving the strut.

| Original capture | Exact pixels | Pixels differing by more than 1 byte | Maximum channel error | Sum per-pixel maximum channel error |
| --- | ---: | ---: | ---: | ---: |
| StrutDefault | 19,706 / 20,000 | 294 | 188 | 23,688 |
| Strut.1 | 19,580 / 20,000 | 420 | 188 | 53,550 |
| Strut.2 | 19,580 / 20,000 | 420 | 188 | 53,550 |
| Strut.3 | 23,550 / 30,000 | 6,450 | 255 | 1,518,625 |
| Strut.4 | 19,706 / 20,000 | 294 | 188 | 23,688 |
| StrutForce.1 | 19,481 / 20,000 | 519 | 224 | 71,760 |

Default, explicit/omitted size at 1.5× height, family fallback, and forced
strut reproduce the intended body regions, but differ at text line boundaries
and remain paired pixel mismatches. The rich, unforced 14 px strut with
extra leading has a larger positioning discrepancy: Flutter's 5 px blue line
covers rows 38–42, while Incular's blue line paints at 49–54. Flutter's 25 px
white glyphs cover rows 47–96 in two tightly spaced lines, whereas Incular
places them around rows 64–89 and 94–119. These are not explainable by
one-pixel mask coverage; the rich text line metrics need their own check.

### Rich strut layout correction

Parley's ranged builder normally contributes the root span as a CSS minimum
on each line. For rich paragraphs without inline boxes, retain the root's
typography on uncovered text but stop its synthetic box from inflating lines
that only contain smaller runs. Uniform text and inline-box positioning keep
their previous paths. The retained rich fixture now has line-box tops
0 / 30 / 47 / 72 / 97 with heights 30 / 17 / 25 / 25 / 25. The 17 px box
belongs to the 5 px run plus the explicitly supplied unforced strut.

The original rich strut capture now has **29,215 / 30,000 exact pixels**,
785 differing by more than 1 byte, and total error 69,415 (95.4% lower).
The blue and white glyphs start at the same rows as Flutter, and all
remaining differences are confined to glyph-edge rows. The other golden
measurements did not change. The registration stays a paired mismatch.
The authored Flutter probe also distinguishes public `LineMetrics` from
physical line boxes: it reports the 5 px run height and baseline 42.45,
not the expanded 17 px box and Incular's internal baseline of 42.25.

## Overflow fade and outer leading

`Text Fade` compares the entire 800×600 reference boundary, including the
transparent area around the 200 px green panel and 100 px blue strip. The
third text line fades over the same bottom seven rows. At the first glyph's
center, blue channel values across those rows are 18, 55, 91, 128, 164,
200, 237 in Flutter and 18, 55, 91, 127, 164, 200, 237 in Incular.
Other differences come from the glyph transitions at rows 279, 289, 293,
303, 307 and 317. The panel geometry and all surrounding pixels agree.

`Text TextHeightBehavior` keeps the original 700 px requested height under
the 600 px view. The Flutter and Incular columns agree on the placement
of the seven text lines, including independently trimming the first
ascent and last descent. The remaining differences are at glyph edges;
this does not establish that every public line-metrics field matches.

| Original capture | Exact pixels | Pixels differing by more than 1 byte | Maximum channel error | Sum per-pixel maximum channel error |
| --- | ---: | ---: | ---: | ---: |
| Fade | 479,706 / 480,000 | 238 | 255 | 34,370 |
| TextHeightBehavior.1 | 119,076 / 120,000 | 924 | 188 | 111,678 |

Both remain paired mismatches. The vertical fade ramp itself agrees
within one channel byte in the solid interior of the glyph.

### Public strut line metrics

For text-only strut paragraphs, the public painter now exposes the extents
before strut expansion, with the baseline derived from the rounded layout
box. It leaves actual glyph, caret and selection positioning unchanged.
The rich fixture reports height 5 on its second line even though the
unforced strut occupies a 17 px box. The baseline reports 42.45 instead
of the internal 42.25. Forcing the strut still reports native run heights
30 / 5 / 25 / 25 / 25, and changes the reported baseline sequence to
13.15 / 30.15 / 47.15 / 64.15 / 81.15. These are checked against the pinned
Flutter probe with the same embedded font and three focused native test
targets (75 tests). Inline-box metrics are not covered by this change.

Reference: [Flutter's line metrics bridge](https://github.com/flutter/flutter/blob/ab2912035e160d9cad6306df307576da6128ebdb/engine/src/flutter/lib/ui/text/paragraph.cc)
and [SkParagraph's line metrics at the engine's pinned revision](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/modules/skparagraph/src/TextLine.cpp#L1067).

## Dashed and wavy decorations

The two original RTL `Decoration thickness` registrations use three
combined blue decorations (underline, overline, strike-through) on the
same 25 px text. The first is dashed at default thickness; the second
uses wavy strokes at 4× thickness. The original PNGs and native WGPU
readbacks both measure 300×100.

| Original capture | Exact pixels | Pixels differing by more than 1 byte | Maximum channel error | Sum per-pixel maximum channel error |
| --- | ---: | ---: | ---: | ---: |
| Decoration.1 (dashed) | 28,018 / 30,000 | 1,982 | 137 | 124,872 |
| DecorationThickness.1 (wavy) | 26,212 / 30,000 | 3,782 | 255 | 642,517 |

Both are paired mismatches. The first solid dash at x=25 spans seven full
pixels plus fractional coverage at x=32, followed by a gap of roughly
3.57 px. This is consistent with a 4:2 on/off ratio scaled by 25/14; the
current Incular code uses equal dash and gap lengths. The Flutter
strike-through in the dashed image contributes coverage to y=11 and 12,
with a combined 117/255 blue intensity in the solid part of the dash.
Those values are consistent with the pinned face's 19/1024-em underline
thickness used by the combined decoration, rather than Incular's 25/14 px
fallback. Stroke placement, font metrics, and the unfinished final wave
need separate controls from the glyph rasterizer.

### Static decoration painting

The original native captures painted glyphs but omitted decorations on static
`Text` entirely; the old equal dash/gap routine was only used by editable
text. Static and rich text now paint the decoration over the shaped glyphs
and limit it to the owning span. The painter uses the resolved font's
underline/strike metrics, the 4:2 dash and 1:1.5 dot intervals, a fixed 3 px
double-line separation, and the partial quadratic at the right edge of a
wave. A zero-width dash uses a finite hairline rather than looping on a
zero interval. At impractically subpixel wave periods the painter uses a
flat stroke instead of emitting an unbounded path.

The pinned Flutter probe confirms the same horizontal dash samples at
stroke multipliers 0, 1, and 4. Eight focused native cases passed. In the
original dashed capture, all 11 decoration rows now have the same nonzero
blue pixel counts as Flutter. At an interior strike dash, Flutter gives
blue-minus-red 27 and 90 on adjacent rows, versus native 26 and 93.
Total error fell from 124,872 to 110,233 (11.7%), with 27,792 / 30,000 exact
and 1,893 pixels outside one byte. In the wavy capture total error fell
from 642,517 to 484,950 (24.5%), but exact-pixel count fell from 26,212 to
26,104 as WGPU drew antialiased wave edges; 3,869 pixels still differ by
more than one byte. Both registrations remain mismatches. Single-underline
ink gaps and spans that cross fallback faces are not established by these
combined-decoration goldens.

Reference: [pinned calculation and paint order](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/modules/skparagraph/src/Decorations.cpp).

## Foreground brushes and strokes

The remaining original registration, `Text Foreground`, exercises a
red-to-blue linear gradient, a solid two-pixel stroke, and that stroke
filled by the gradient. All three outputs are 70×14 RGBA captures.
`TextStyle::try_foreground_paint` takes the renderer's Paint. Existing
plain colors and solid fills still use the cached glyph atlas. Explicit
brush fills and strokes use the shaped font's outlines, with the brush
in paragraph coordinates rather than restarting inside every glyph.
Unsupported color filters or blend modes are rejected explicitly;
solid clear paint continues to use the existing glyph-clear route.
Bitmap-only glyph outlines and those other effects remain open.

| Original capture | Exact pixels | Pixels differing by more than 1 byte | Maximum channel error | Sum per-pixel maximum channel error |
| --- | ---: | ---: | ---: | ---: |
| Foreground.gradient | 633 / 980 | 0 | 1 | 347 |
| Foreground.stroke | 896 / 980 | 84 | 250 | 10,708 |
| Foreground.stroke_and_gradient | 781 / 980 | 126 | 255 | 13,653 |

Gradient fill agrees within one channel byte over the entire capture.
Both strokes paint the glyph boundaries and leave the centers clear;
the solid stroke discrepancies are entirely at y=1 and y=13. The
gradient stroke also differs by several bytes along some seams.
The registration therefore remains a paired mismatch. Ten focused
foreground/decoration controls and the original Flutter test passed.
Every registration in the original `widgets/text_golden_test.dart`
now has an actual renderer comparison.
