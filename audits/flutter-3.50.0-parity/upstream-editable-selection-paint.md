# Retained EditableText selection paint

## Explicit selection is independent of focus

The pinned neutral probe `editable_selection_paint_policy_test.dart` paints
a valid controller selection in the raw EditableText before gaining focus,
while focused, and after losing focus. A collapsed selection paints no
highlight. No design-system widget or handle decoration is involved.

The old Incular renderer gated a configured selection color on focus.
With the FlutterTest font and the exact original :336 source range
`abc\nabcdefghij`, selecting the first line plus the newline produced no
highlight before the fix. It now paints only the 30×10 rectangle over
the first line without requesting focus. Caret, prompt, and interactive
handles keep their existing separate focus rules. All 32 focused native
editable and paragraph tests passed. The authored focus probe adds no
original registration and the explicit selection style is tracked
separately.

## Height and width styles at the actual highlight

The exact :336 case pairs with an explicitly Tight retained editor:
selecting the first hard break in `abc\nabcdefghij` paints (0, 0)–(30, 10)
without extending into the longer next line. The neutral reference also
switches the same editor to Max and paints the separate extension
(30, 0)–(100, 10), without changing its size or focus. Incular forwards
both styles to its real paint commands, without invalidating layout.

The native default uses middle line spacing, while WebAssembly uses
Max, matching the Flutter widget's platform default; width defaults
to Tight everywhere. The neutral probe and native test also compare
the three default and Max-height boxes across hard breaks. Both
whole-document and segmented long-editor layout produce the same
coordinates; segmentation does not restart the first/last-line rules.
Three authored probes, 34 focused widget tests and 55 painter tests
passed; the existing separate Unicode separator case remains ignored.
The themed selection goldens at :297 and :9728 remain open.

## Select All and private editor scroll

Pinned :13726 passes on both iOS and macOS. The native counterpart uses
the same 64 lines, two-line field and initial 0→1 range. Before the fix,
toolbar Select All moved the private iOS editor viewport from zero
to its maximum (1184 px in the native fixture). Suppression needed
both automatic paths: the enclosing-viewport reveal and the text
painter's private scroll. The fixed editor selects all without moving
after the command or on the next frame. A later collapsed caret moves
into view normally.

The non-Apple native controls still reveal the end on toolbar Select All,
while an explicit keyboard cause preserves the original offset. The
pinned Android companion also passed; its other clipboard observations
are tracked separately. All 20 focused native editor, clipboard and
viewport tests passed.

## Clipboard actions, selection cause and scroll

All four pinned non-Apple variants of :13742 passed. The native direct
commands reproduce the 64-line, two-line editor reset: Cut, Copy and
Paste with a keyboard cause retain the bottom offset, while toolbar
commands reveal the resulting selection or caret at the top. Toolbar
Select All reveals the end; its keyboard cause stays at the top.
Android and Fuchsia share one policy in Incular. Reverse selection
and the real retained Paste button are separate controls: the button
inserts the text, closes the live toolbar, and retains editor focus
and render identity.

Pinned :13797 also pairs: pasting the same string at byte 31 in a
600×600 editor moves the caret after the insertion without scrolling
the already-visible caret. Before the fix, native toolbar Copy left
Linux at the bottom, and keyboard Cut pulled Android back to the top.
All 33 focused native clipboard, command and toolbar tests passed.

## Selection handle anchors after font changes

Pinned :1715 and the neutral `editable_selection_handle_relayout_test.dart`
probe passed. For `initial value`, growing the font from 18 to 30 moves
the selected word's trailing anchor from x=126 to x=210; the leading
anchor stays at x=0 and both move down 12 px. The retained native test
opens real touch handles before the update and verifies both anchors,
the range, focus and render identity after it. It also measures actual
mounted neutral handle boxes: the leading box moves by (0, 12) and
the trailing box by (84, 12), matching the original movement.
The in-scope overlay relayout pairs. Absolute Padding coordinates that
depend on Material artwork are excluded.

## Default width with a fully selected two-line editor

All six platform variants of the pinned :297 registration ran but skipped
the PNG comparison. The companion `editable_default_selection_width_test.dart`
checks the real neutral EditableText with the original text, yellow selection,
14px FlutterTest metrics and 2× line height. Each desktop and mobile platform
variant keeps the default width Tight. Actual highlighted rectangles are
(0,10.5)–(70,33.25) and (0,33.25)–(182,56), with no focus request.
The native fixture records the same color and rectangles in both whole
and segmented paragraph layout. All 25 targeted native checks passed.
This covers the selection geometry, not the original platform Goldens.

### Original Linux selection frame at device ratio 3

`replay-original-editable-selection-linux.sh` copies the unchanged
pinned EditableText case and its local helpers, regenerates the
Linux variant's original 2400×1800 image, and reads the mounted
wgpu image. The harness uses the embedded `FlutterTest` face from the
pinned engine, not Ahem. They have the same full-em glyph advance
but different alphabetic baselines (0.75 em and 0.8 em respectively).
An Ahem control explained the initial two-device-pixel shift and
was not an Incular layout defect.

With the correct face, the centered 800×56 editor is placed at y=272
logical, and both yellow highlights have matching geometry. Yellow
coverage bounds are (0,847)–(546,984) in both images. In the full-width
editor band y=700..1119, 1,006,950 of 1,008,000 pixels are identical,
840 differ by more than one channel level, and 210 differ by just
one level. The larger differences are confined to the first and
last rows of rasterized black glyphs; the intermixed highlight seam
has alpha 207 rather than 208 across its shared width.
The full image also contains a Flutter test-app debug banner.
The original entry remains partial; the replay preserves both
the full-image stats and the separate editor-band stats.

### Fractional rectangle coverage at the shared highlight edge

The pinned `fractional_rect_coverage_test.dart` isolates antialiasing
from layout and font rasterization. It verifies ten coverages for
both fully opaque and half-alpha fills, plus an adjacent-rectangle
join. In the old wgpu output, 0.1, 1/3 and 0.9 fractional coverage
gave alpha 31, 81 and 225; the pinned values are 26, 85 and 230.
Even a 3/4 edge gave 191 rather than 192, leading to an alpha-207
seam where the reference gives 208.

For translated filled rectangles, the square shader now uses the
actual device pixel centre and constant device bounds rather than
interpolated local coordinates, whose precision depended on the
backend's triangle edge snapping. It quantizes the coverage before
applying source alpha. All 21 sampled values now match the pin.
Hard-edge, rotated, gradient and stroked shapes do not take this
path. The original editor band now has 1,007,160 of 1,008,000 exact
pixels. The 840 glyph-edge differences remain, so no original
registration credit was added.

## Original Linux selection height at triple device scale

The original :9728 Linux registration was regenerated from the unchanged
pinned test, then replayed as a native mounted editor. The height fixture
uses single-line defaults, 14px FlutterTest, a 3× line-height multiplier,
a 40%-opaque purple selection, and the original 87%-black foreground.
The centered field lies at y=279, height 42. The native display list
contains one unmodified default highlight from (0,21) to (182,42) in
editor coordinates; both pixel captures have purple coverage bounds
(0,900)–(546,963), including identical (125,77,255,102) RGBA in the
selected spaces after premultiplication and readback.

In the editor band, 1,007,412 / 1,008,000 pixels match exactly.
All 588 differences are confined to two glyph-edge rows, y=901
and y=943, with 294 differing samples in each. The maximum channel
difference is 135. The full image includes the Flutter test-app banner;
this is still partial, not a byte-perfect original golden, and only
Linux was raster-compared. The unchanged width mode was rerun and
retains its previous measured bounds and 1,007,160 exact editor pixels.

```sh
bash audits/flutter-3.50.0-parity/replay-original-editable-selection-linux.sh height
bash audits/flutter-3.50.0-parity/replay-original-editable-selection-linux.sh
```

### Why the last glyph rows differ

This is mask rasterization, not a selection-layout or glyph-origin drift.
The pinned FlutterTest generator deliberately includes a vertical
TrueType program to grid-fit the square's two edges. At 42 physical
pixels per em the original Flutter image has 42 full-coverage rows.
The current native mask is 43 rows: 41 full-coverage rows and two
half-coverage edge rows. The interior colors match.

The font's preparation program expects an integer point size from
`MPS`; the pinned Rust interpreter returns ppem in 26.6 fixed-point.
Selecting its complete hinting target for the original font did not
change the native failure. As an isolated diagnostic, replacing just
that one instruction in a temporary copy with the integer pixels-per-em
instruction produced a 42×42 fully covered mask, even with the ordinary
hinting target. No fixture rewrite, renderer switch, or font-specific
production workaround was shipped. A complete fix needs a compatible
interpreter mode before either original golden is counted.

To expose the recorded gap without a full test run, after extracting the
pinned face with `extract-flutter-test-font.py`:

```sh
INCULAR_TEST_REQUIRE_FLUTTER_FONT_HINTS=1 INCULAR_FLUTTER_TEST_FONT_PATH=/path/to/FlutterTest.ttf \
  cargo test --locked --offline -j1 -p incular-wgpu --features vulkan \
  --lib embedded_flutter_test_square -- --test-threads=1
```

### Root cause: Flutter's FreeType runs the v35 interpreter

Flutter does not use Skia's FreeType configuration. The pinned engine
DEPS build `flutter.googlesource.com/third_party/freetype2` at
`db7276fd53cda30c7f0fcd6b11e2e8f43b4b5e82`, whose BUILD.gn selects
`include/freetype-flutter-config/ftoption.h`. That header leaves
`TT_CONFIG_OPTION_SUBPIXEL_HINTING` commented out, so only the v35
interpreter is compiled in. Under v35, FreeType's `Ins_MPS` pushes the
integer ppem (`func_cur_ppem`), which is exactly the substitution that
produced the 42×42 mask above. Skia's own FreeType headers and skrifa
(0.44 through 0.50, `op_mps` pushes `ppem * 64`) implement v40, which
pushes the 26.6 point size. Matching the golden rows needs a v35 `MPS`
mode in the interpreter Incular uses; skrifa offers no such option yet.

### Fix: a v35 interpreter mode for the rasterizer (2026-12-08)

The workspace now patches `skrifa` 0.44 from `vendor/skrifa` with
`Target::GrayscaleV35` (see `vendor/skrifa/INCULAR.md`), and
`incular-wgpu`'s glyph rasterizer hints with it on Linux and Android
(`GlyphHinting::FreeTypeV35`, the native choice there; Windows keeps
DirectWrite-style vertical hinting). Under that target `MPS`
pushes the integer ppem, `GETINFO` reports version 35 plus the grayscale
bit, and backward-compatibility mode stays off, matching the FreeType
Flutter builds. This is a general interpreter mode, not a font-specific
substitution.

With the unchanged embedded face, the native mask at 42 ppem is now
42 × 42 fully covered samples with bearing (0, −10), the shape of the
Flutter golden and of the independent FreeType v35 probe above.
`embedded_flutter_test_square_fills_exact_device_rows` passes with
`INCULAR_TEST_REQUIRE_FLUTTER_FONT_HINTS=1` on any host, because the test
selects the v35 mode explicitly. The phase control now gives
42 solid rows at phase 0 and 43 rows with 191/64, 128/128 and 64/191
edges at the quarter phases; horizontal text always draws at phase 0
because `glyph_position::device_origin` rounds y to a whole pixel, as
Skia does.

The :297 and :9728 rows stay partial until the two Linux originals are
replayed: the replay needs Linux (`flutter test --update-goldens` with
FreeType and a Vulkan capture), and none was available on this machine.

### Isolating the remaining rows without changing production hinting

The exact pinned Linux height original was rerun. The WGPU capture
matched the purple highlight's full `(0, 900)–(546, 963)` bounds and
1,007,412 of 1,008,000 editor-band pixels. The comparison now fails
on **any** difference outside the known glyph fringe: rows 901 and
943 and only the 294 actual glyph columns. A one-channel-level
mutation in an interior pixel at (100, 920) was rejected. This is not
a whole-image tolerance or a claim of golden equality.

The authored pinned probe varies the requested origin by quarter
pixels at the same 42 physical pixels per em. Both 42 logical pixels
at 1× and 14 logical pixels at 3× paint exactly 42 opaque rows at all
five origins. Their physical alphabetic baselines are both 31.5;
the 3× draw starts one physical row later. The reference therefore
does more than retain fractional Y at the requested origin.

The native mask control varies the Y phase independently. At 42
physical pixels the phases produce 43, 43, 42, and 43 rows respectively;
only the half-pixel phase gives two fully opaque edges. At 28 physical
pixels the integer phase already produces 28 fully opaque rows.
An independent FreeType 2.14.3 grayscale mask of the unchanged
embedded face also produces 43 rows with half-coverage ends at
42 pixels. The [OpenType MPS definition](https://learn.microsoft.com/en-us/typography/opentype/spec/tt_instructions#measure-point-size)
specifies fixed-point point size, so an integer substitution would
alter standard font programs. No fixture-specific font rewrite,
global phase shift, interpreter patch, or renderer switch was made.
Both selection registrations remain partial.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe editor_glyph_row_coverage_test.dart
INCULAR_FLUTTER_TEST_FONT_PATH=/path/to/FlutterTest.ttf \
  cargo test --locked --offline -j1 -p incular-wgpu --features vulkan \
  --lib embedded_flutter_test_square_device_phase_control -- --test-threads=1
```

### Independent check of the two TrueType interpreter conventions

A repeat of the unchanged Linux width case after the Canvas compositing
changes retained exactly 1,007,160 of 1,008,000 matching editor-band
pixels. The 840 differences are still glyph-edge samples; the highlight
bounds remain (0,847)–(546,984) on both sides. Replaying the unchanged
height case gives 1,007,412 of 1,008,000 exact samples and 588 differences
confined to the same two glyph-edge rows, with matching selection bounds.

On the same embedded FlutterTest font, the independent FreeType 2.13.3
probe rasterizes `H` at 42 ppem. It checks every sample, not only the
bitmap dimensions: interpreter 35 produces 42 × 42 solid samples;
interpreter 40 produces 42 × 43, with two alpha-128 outer rows and
41 solid rows. The observed Flutter golden matches the first mask
shape; the existing Incular mask matches the second in row structure.
This diagnostic does not inspect Flutter's internal interpreter flag.

The [OpenType instruction specification](https://learn.microsoft.com/en-us/typography/opentype/spec/tt_instructions#measure-point-size)
defines `MPS` in 26.6 point units, as Skrifa implements it. [FreeType's
legacy interpreter](https://github.com/freetype/freetype/blob/VER-2-13-3/src/truetype/ttinterp.c#L2451-L2474)
returns integer pixels per em for this instruction instead. The
comparison therefore does not justify globally replacing the
spec-compliant behavior. A production fix would need a deliberate
legacy interpreter mode and regressions on normal fonts. The
diagnostic is not linked into Incular and does not change wgpu or
either original disposition.

```sh
p=audits/flutter-3.50.0-parity
font=/path/to/FlutterTest-embedded.ttf # use the font extracted by the replay above
cc -Wall -Wextra -Werror $(pkg-config --cflags freetype2) \
  "$p/probe-freetype-selection-glyph.c" $(pkg-config --libs freetype2) \
  -o /tmp/incular-selection-glyph
/tmp/incular-selection-glyph "$font"
```
