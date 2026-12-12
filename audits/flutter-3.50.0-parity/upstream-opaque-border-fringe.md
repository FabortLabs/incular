# Opaque rounded border fringe

The pinned `widgets/box_decoration_test.dart:577` and
`widgets/shape_decoration_test.dart:150` registered and ran, but Goldctl
skipped all four PNG checks. Those exact large compositions are only partial.

The smaller `opaque_border_fringe_pixels_test.dart` probe reads actual
Flutter rendered pixels rather than inspecting a retained paint command.
The native fixture builds the equivalent DecoratedBox and DecoratedShapeBox
and reads pixels from a real headless Vulkan wgpu device (SwiftShader).
A 48px black shape with a 12px white border sits on a gold surface.
The opaque border keeps the outer edge red channel at 255; white and
gold alone cannot lower it. Changing only border alpha to 254 makes
the full black fill participate at the same partially covered pixel,
as Flutter requires. The fully outside corner, fully painted white
edge, and black center are controls.

| Shape and pixel | Flutter opaque / alpha 254 | wgpu opaque / alpha 254 |
| --- | --- | --- |
| Rounded box at (21,21) | 255,243,227 / 222,220,218 | 255,241,222 / 218,216,212 |
| Circle at (22,23) | 255,201,131 / 188,155,114 | 255,206,143 / 193,164,127 |

All four variants are opaque after composition. Antialias coverage is
not byte-identical between backends, but the intended absence of dark
underfill for the opaque border is verified. Both Flutter probes and the
wgpu counterpart passed without changing production paint code.

## Full-size overlapping originals

Both unchanged pinned registrations now render their full 75-shape
spirals at 2400 × 1800. Flutter's Goldctl did not supply official PNGs;
the standalone pinned fixture regenerated the four local reference
images for this cross-renderer comparison. On the native side the
same retained 800 × 600 geometry was captured at 3× with the complete
paint order. Readback used 50-logical-pixel strips when the single
large submission exceeded SwiftShader's five-second readback budget.
This is not a SwiftShader performance benchmark.

| Scene | Alpha | Exact RGBA pixels of 4,320,000 |
| --- | ---: | ---: |
| Rounded rectangles | 255 | 4,307,979 |
| Rounded rectangles | 254 | 4,269,682 |
| Circles | 255 | 4,307,698 |
| Circles | 254 | 4,267,719 |

The fully painted white bands, underlying backgrounds, and blank
outside corners matched at the sampled coordinates. Setting only the
border alpha to 254 introduces dark overlap seams on both renderers.
Where the opaque render is fully covered and red=255, and the control
is still fully covered but red≤215, the rounded scene has 21,872
such pixels on Flutter and 23,894 on wgpu; the circle scene has
18,715 and 23,521. Both original registrations are therefore paired
differences, not byte-identical matches. The opacity behavior is
verified; differences in antialiasing and overlap coverage remain.

Both focused Vulkan tests passed. The
[comparison script](compare-original-opaque-border-spirals.py) reads
the generated Flutter PNGs and the optional native RGBA output from
`flutter350_opaque_border_pixels` (`INCULAR_BORDER_SPIRAL_DIR`).
