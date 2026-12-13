# Provider image color and opacity

The unchanged image cases at `widgets/image_test.dart:760,766,780`
passed. The native checks use the same transparent PNG bytes from
`packages/flutter/test/image_data.dart` at the pinned Flutter revision.

- **760:** A mounted memory image decodes the transparent 1 × 1 PNG,
  keeps its intrinsic size, and submits the real decoded raster.
- **766:** The source tint and `Clear` blend become the actual
  combined color-filter command, not a destination blend or a default
  tint. The raster's layout is unaffected.
- **780:** A constant stopped opacity of 0.5 becomes the image's
  retained opacity stage. A live source then changes the stage from
  0.25 to 0.75 to 1 while preserving the decoded image, element
  identity, and layout count.

Provider images previously did not expose Flutter's opacity input.
The new option samples an animation as a retained paint effect, and
the opacity layer is reserved so an update does not replace the image
picture or invoke layout. Static and animated callers use the same
source effect. This does not imply parity with the separate opacity
golden.

Native provider image, resize, decoration color effect, and fade-in
image controls passed with one offline Cargo job and serial tests.
