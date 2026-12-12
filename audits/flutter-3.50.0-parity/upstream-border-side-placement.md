# Physical border constructors and omitted edges

The exact pinned `painting/border_test.dart` registrations at :18
and :27 passed. Incular's value constructors assign all four
sides, or the vertical side to left/right and the horizontal
side to top/bottom. Dart checks identical side objects; Incular
stores these side values inline and verifies every field instead.
The original identity assertions remain partial matches in the ledger.

A second pinned probe reads actual RGBA pixels at the left and
right stroke, the omitted top and bottom, and just inside the
two vertical bands. The native display-list check independently
verifies the same six samples and that the untouched default
border emits nothing. None of the horizontal strokes are implicit.
Seven focused and two adjacent native tests passed.

## Full physical border captures at 1x and 2x

Both unchanged constructor registrations passed again. A
pinned companion probe then mounts the constructors from the
originals: a default black side on all edges, and a white
vertical side with the default black horizontal side. Three
controls draw only vertical edges, only horizontal edges, or
no border. Each uses the same opaque child and backdrop.

The retained Vulkan wgpu scene now matches all 240,000 RGBA
pixels across the ten frames. No unwanted horizontal or vertical
line, exterior paint, or interior tint appears at either scale.
Before the fix, three 1× and seven 2× pixels differed by an RGB
level exactly at the mixed-color diagonal joins.

The pinned `border_corner_blending_test.dart` isolates those
joins from the decoration. Each separately drawn trapezoid
covers the diagonal with alpha 128, and compositing black then
white yields (152, 154, 159) at 1×. The opposite paint order
yields (88, 90, 95). At 2×, the outer and inner samples independently
verify the underlay and both paint passes.

The path shader now maps an exact half-covered opaque solid
pixel to 128/255 before blending. Other coverages, gradients,
and translucent paint stay continuous. Quantizing all path
fractions fixed the ten border pixels but worsened the separate
clipped logo fixture, so that broader change was not adopted.
The border test no longer permits any corner tolerance.

The two original registrations are paired with Rust's explicit
value-semantic difference; they are not pointer-identity
matches. The authored pixel probe adds no registration credit.
To regenerate its PNGs, set INCULAR_BORDER_CONSTRUCTOR_DIR to a
writable folder and run `border_constructor_raster_test.dart`
with the pinned reference runner. Set `INCULAR_WGPU_REQUIRE_GPU=1`
to require the native Vulkan capture instead of skipping a machine
with no available adapter.
