# Caret paint after clipboard paste

The four originals in `widgets/editable_text_cursor_test.dart` cover a
wider caret (:97), a 3-pixel corner radius (:156), and two Apple-platform
height variants (:992, :1063). The first pinned run passed
the behavior assertions with golden checks disabled. The later replay
against locally generated, exact-source golden images is described below.

The authored `clipboard_cursor_paint_test.dart` replaces the external
goldens with six direct paint checks. It long-presses the actual raw
editor, opens its selection toolbar, and taps a real Paste button. It
uses the same 15-pixel width, clipboard values, requested height and
radius as the originals, with a shared Ahem font for stable metrics.
All six passed.

Native checks also inject clipboard text and dispatch the real press
and toolbar click. The resulting focused editor emits one opaque blue
caret, collapses its selection at the pasted text's end, and closes the
toolbar. Android paints the 15×20 rectangle or the requested rounded
shape. iOS and macOS paint 15×22 by default and 15×32 for an explicit
30-pixel height. Both Apple heights center on the line, and active
rectangular clips leave the full cursor visible. The rounded command's
corner is outside the fill; its center is inside. All four native tests
passed, covering both Apple platforms. No production change was needed.


## Full mounted wgpu replay of the original clipboard scenes

The unchanged original test and its unchanged helpers generated four
800 × 600 goldens in the pinned Linux Flutter runner. A second run
with golden assertions enabled passed all six platform variants.
These are local captures from the pinned sources, not downloaded
copies of the official goldens.

The native replay uses the unmodified embedded FlutterTest face,
the original 14 px text, original color and cursor options, and a
real press, retained toolbar, and Paste action. Each scene checks
that the original editor still has primary focus, that the caret
collapsed at the end, and that the toolbar closed before readback.
All six scenes read back from a required Vulkan/wgpu device.

| Upstream | Exact RGBA pixels per frame | Remaining difference |
| --- | ---: | --- |
| :97 wide cursor | 480,000 / 480,000 | None; 15 × 14 blue pixels at (14, 0) |
| :156 rounded cursor | 479,980 / 480,000 | The 20 fractional corner pixels, alpha delta at most 24; straight edges and opaque interior are exact |
| :992 Apple default height | 479,692 / 480,000 | Both variants have an exact 15 × 16 cursor at (168, 9); only two horizontal glyph-mask edge rows differ |
| :1063 Apple explicit height | 479,692 / 480,000 | Both variants have an exact 15 × 32 cursor at (168, 1); same glyph-mask differences |

The same 154 text pixels have alpha 79 instead of 221 at row 10 and
79 instead of zero at row 24. No glyph advance, caret position, or
unrelated background pixel differs. This is another instance of the
[embedded test-face hinting differential](upstream-editable-selection-paint.md#why-the-last-glyph-rows-differ),
not a caret offset adjustment. The default regression permits only
the isolated fringes; every other pixel must match. The strict flag
exposes the remaining differences without widening the comparison.

```sh
python3 audits/flutter-3.50.0-parity/extract-flutter-test-font.py \
  .tmp/flutter .tmp/FlutterTest.ttf
INCULAR_WGPU_REQUIRE_GPU=1 cargo test --locked --offline -j1 \
  -p incular --features vulkan --test flutter350_clipboard_caret_raster \
  -- --test-threads=1
# Set INCULAR_CARET_REQUIRE_EXACT=1 to require an exact match even at the fringes.
```
