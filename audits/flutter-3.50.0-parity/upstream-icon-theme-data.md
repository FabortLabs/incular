# IconThemeData values and inheritance

All six registrations of the pinned widgets `icon_theme_data_test.dart`
passed in two exact-name runs. `flutter350_icon_theme_data` verifies the
same values along with retained inheritance and actual shadow paint.

- Copying without overrides preserves equality, the hash, and a
  single-line debug description. Twenty-five percent of the transition
  to the fallback yields size 18, fill .375, weight 550, grade 18.75,
  optical size 45.75, opacity .625, and a shadow with .75 offset and
  blur. The intermediate color is compared at Incular's nearest-byte
  precision.
- When only one endpoint exists, numbers interpolate to or from zero,
  the color fades without changing RGB, and unpaired shadows scale
  geometry without fading their color. Two absent endpoints produce
  an empty theme and identical references preserve identity.
- Out-of-range fills and nonpositive weight and optical size give debug
  assertions. Unequal nonfinite metrics cannot be interpolated in debug.
- The inherited value fills absent settings from the concrete widget
  defaults. Merging is explicit. Ordinary nested themes mask their
  ancestors, equal theme replacements avoid notifying readers, and
  changing data updates those same mounted readers.
- Glyph shadows use the normal glyph painter in order. An explicit
  empty shadow list overrides theme shadows.

Focused tests: `flutter350_icon_theme_data`, `flutter350_glyph_icon`,
`flutter350_image_icon`, `icon_geometry`, and `logo_and_size_notifier`.
