# Default widget colors in actual pixels

All three pinned originals in `widgets/default_colors_test.dart`
passed. Three equivalent Incular WGPU captures used the exact embedded
Flutter test-engine font at 100 px. The test renders Éxp from the retained
widget tree into a real 800 × 600 target and reads back every RGBA pixel.
All seven original sample coordinates and each frame's full color
palette are asserted, without tolerance.

- **:24, default background:** the foreground is
  `#345678` on a truly transparent surface, including the empty bottom
  corner and blank space between glyph strokes.
- **:56, default text:** omitted text color is opaque white on
  `#ABCDEF`, with no unrequested border or background at the label.
- **:91, default selection:** without selection only opaque black and
  white occur. A real select-all changes the cell background to
  `#BFBFBF` where the half-transparent grey is drawn on white, leaves
  black glyphs unchanged, and preserves the white pixels outside the
  line. Clearing the selection restores the original image byte for byte.

The run used WGPU Vulkan with a software adapter, not a new renderer.
The same sample coordinates and palettes also passed with the Ahem file
distributed in the pinned source checkout. No production code changed.

With a Vulkan adapter available:

```sh
python3 audits/flutter-3.50.0-parity/extract-flutter-test-font.py \
  .tmp/flutter .tmp/default-colors-embedded.ttf
INCULAR_FLUTTER_TEST_FONT_PATH="$PWD/.tmp/default-colors-embedded.ttf" \
  cargo test --locked --offline -j1 -p incular --no-default-features \
    --features vulkan --test flutter350_default_color_pixels -- --test-threads=1
```
