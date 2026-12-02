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

The retained wgpu scene matches 239,990 of 240,000 RGBA pixels
across the ten frames. The all-side and all omitted-side
controls are exact at both capture scales: no unwanted
horizontal or vertical line, no paint outside the box, and
no tint in the interior. The mixed case differs by one RGB
level at three 1x corner pixels and seven 2x corner pixels,
all on the antialiased diagonal joins. Alpha and straight
edges match everywhere. The regression permits only those
one-byte corner differences; set INCULAR_BORDER_REQUIRE_EXACT
to expose them.

The two original registrations are paired with Rust's explicit
value-semantic difference; they are not pointer-identity
matches. The authored pixel probe adds no registration credit.
To regenerate its PNGs, set INCULAR_BORDER_CONSTRUCTOR_DIR to a
writable folder and run `border_constructor_raster_test.dart`
with the pinned reference runner.
