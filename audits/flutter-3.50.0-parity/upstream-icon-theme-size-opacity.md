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

Incular uses vector paths, not Flutter icon fonts. These cases compare
the shared geometry and paint behavior; font-specific variation cases
are tracked separately.
