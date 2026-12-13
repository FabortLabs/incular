# ImageIcon sizing, tint and semantics

All eleven pinned registrations in `packages/flutter/test/widgets/image_icon_test.dart`
passed across three exact-name runs. Native evidence is in
`incular-widgets --test flutter350_image_icon` and `--test image_layout`.

- A real synchronous image provider paints inside a 24-pixel default box.
  Scale-down keeps its intrinsic 10-pixel extent. The ordinary image
  provider and raster pipelines are reused.
- Empty icons take the same 96, 36, 48 and 24-pixel square sizes as the
  explicit, inherited, override and empty-theme Flutter cases, without
  emitting a raster draw.
- The actual retained paint plan uses a source-in tint: black at alpha
  128 in the half-opacity case, blue under a blue theme, and no color
  filter at all with original colors enabled. An explicit tint wins over
  the theme color but still multiplies inherited opacity. The source
  image handle is unchanged.
- An empty icon exposes its explicit label and the inherited LTR
  reading direction; a loaded icon does not add a second image label.
- Original colors and explicit tint are mutually exclusive in debug
  builds. Tight zero area leaves no image draw or nonempty filter bounds.
