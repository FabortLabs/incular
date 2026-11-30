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
