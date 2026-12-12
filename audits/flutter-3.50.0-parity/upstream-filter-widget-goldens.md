# WGPU color-filter and FlutterLogo goldens

The unchanged pinned Flutter registrations ran in the local Linux VM
golden runner. The scratch package first generated the reference PNGs
with the original scene, then reran without `--update-goldens`.
The fixtures are pinned-engine output, not hosted Gold approvals.
Incular draws matching widget trees and reads back their real retained
surfaces on Vulkan with SwiftShader; it does not replay the PNGs.
All four focused native checks passed.

- **`widgets/color_filter_test.dart:21`, red filter:** the default
  Placeholder with the non-separable red Color blend shows the same
  opaque red field. Across 800 × 600, all alpha and red bytes agree.
  2,686 pixels differ by at most two green/blue values in the border
  and diagonal samples. No pixel differs in whether it is painted.
- **`widgets/color_filter_test.dart:85`, zero saturation:** all samples
  are opaque grayscale. White and the three solid logo shades agree
  exactly. Of 480,000 pixels, 3,866 differ in grayscale by at most 32;
  alpha is identical. This measures the full logo scene, not only
  the color matrix on flat swatches.
- **`widgets/flutter_logo_test.dart:14`, Flutter Logo golden:** three
  distinct solid colors and the transparent background agree at
  the sampled interior positions. At device ratio 3, 25,233 of
  4,320,000 pixels differ, including 8,388 alpha differences and
  1,311 pixels with different zero/nonzero alpha. The native mark
  starts one physical pixel farther right at its leftmost edge.
  This still exposes edge and gradient raster differences.
- **`widgets/flutter_logo_test.dart:21`, zero area:** the native
  logo has exact zero layout size and completes its paint phase,
  matching the unchanged upstream registration.

The tests enforce the sampled interior outputs and bounds on the
measured differences; the three nonidentical goldens remain classified
as compared differences. No backend or renderer was changed.

## Paint inversion and filter order

The unchanged pinned `widgets/invert_colors_test.dart:14,28` goldens
compare an opaque red draw with inversion alone and with a half-alpha
green Plus filter followed by inversion. The existing Incular wgpu color
filter pipeline reproduces every one of the 480,000 pixels in both
frames: RGBA `[0, 255, 255, 255]` and `[0, 127, 255, 255]` respectively.
The test uses the pinned paint inversion matrix, not the CSS invert
convenience. The combination proves the existing filter stage runs
before inversion for these inputs. All five focused native checks passed.

These remain compared differences in public API. Flutter applies
`Paint.invertColors` per draw; Incular currently expresses the scene
using an isolated ColorFiltered layer. This does not establish equivalent
single-draw filtering, shader/edge coverage, or overlap ordering on
arbitrary draws. A native paint flag needs to apply both effects before
primitive coverage and compositing rather than filtering a wider layer
as a substitute.
