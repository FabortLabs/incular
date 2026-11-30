# Icon theme size and opacity

Six pinned `widgets/icon_test.dart` cases passed at :15, :29, :41, :53, :67,
and :81. The native `icon_geometry` tests use the mounted layout and recorded
paint commands, not declared dimensions.

- **Sizing:** An empty path is the equivalent of the originals' absent icon
  for geometry. The five square sizes are 24 without a theme, 96 with an
  explicit size, 36 inherited from a sized theme, 48 when explicitly
  overriding a 36-pixel theme, and 24 when a theme has no size.
- **Opacity:** The gray (102, 102, 102) theme with opacity 0.5 produces
  alpha 128 on the actual filled path. Additional native cases check
  that updating only the inherited values resizes and recolors the same
  mounted icon, that a separate explicit color overrides the theme
  color but its alpha is still multiplied, and that an empty theme
  restores the black and 24-pixel defaults.

These cases use Incular’s vector path API and compare the shared
geometry and paint behavior. Its separate font-backed icon path is
covered in [the glyph icon audit](upstream-glyph-icon.md).

## Opt-in scaling

The five pinned cases at :95, :112, :129, :149, and :171 pass in Flutter.
With a text scaler of 2 the mounted native icon squares are respectively
48, 192, 72, 48, and 24 logical pixels. These cover unthemed default and
explicit sizes, theme opt-in, an explicit opt-out over a theme opt-in,
and a size-only empty theme that leaves scaling disabled.

A second native test changes the inherited scale from 2 to 3. The same
mounted opted-in vector icon changes from 48 to 72 pixels, while its
unscaled sibling retains its 24-pixel bounds and both identities remain
stable. The focused `icon_geometry` target passed all eight tests.
