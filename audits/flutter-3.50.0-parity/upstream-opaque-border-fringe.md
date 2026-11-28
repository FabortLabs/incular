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
