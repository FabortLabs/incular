# FlutterLogoDecoration and unrelated decoration transitions

Eight original `painting/flutter_logo_test.dart` value and diagnostic
cases and `painting/decoration_test.dart:491` passed on both sides.
Nullable interpolation preserves the source style and color, scales
the margin by the raw factor in either direction, and scales opacity
independently. Concrete values interpolate color, margin, phase and
opacity; the discrete style changes at exactly 0.5. Unrelated box
and logo decorations preserve exact endpoint identity and switch at
the midpoint.

This is a painting implementation, not a value alias. Mounted tests
check the actual path transform after margin, foreground/background
paint order, a retained child across mixed decoration samples, group
opacity, and actual text glyphs with the horizontal clip or stacked
gradient mask. Twenty-one focused widget cases and four mounted
paint cases passed.

The authored Flutter probe and mandatory Mesa Vulkan wgpu readback
also agree at DPR 1 and 2: an opaque beam pixel is [84,197,248,255],
a margin moves it away from the previous sample, surrounding pixels
stay transparent, and the half-opacity beam has alpha 128. These are
targeted pixels, not credit for the separate full logo golden or
cross-platform font and antialiasing equality.

## Full default golden: measured raster mismatch

The unchanged original `painting/flutter_logo_test.dart:85` passed
on pinned Flutter. An authored capture of the same default 800×600
surface then compared every straight-RGBA pixel against the required
Mesa Vulkan wgpu output. Of 480,000 pixels, 5,493 differed. Coverage
differed at 371 pixels. There were 2,446 differences where both pixels
were fully opaque: 2,424 differed by one byte in the most changed
channel, 21 by two, and one by three, around the overlap/shade area.
The remaining differences include comparison of different edge
coverage. The full golden is therefore a paired mismatch, not
inferred from the passing interior samples.

Reproduce by running
`bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe flutter_logo_full_raster_test.dart`.
It writes `flutter-logo-800x600.rgba` inside the reported scratch
directory. Set `INCULAR_LOGO_REFERENCE_RGBA` to that file and run the
ignored `full_default_logo_golden_matches_pinned_flutter_pixels`
test in `incular-desktop` with a working wgpu backend. Binary
captures are not committed. No renderer or threshold is changed
to hide the mismatch.
