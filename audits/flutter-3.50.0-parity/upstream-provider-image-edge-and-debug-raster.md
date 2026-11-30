# Rotated image edges and missing-asset debug paint

## Rotated image edges

The original Flutter `widgets/image_test.dart:2652` passed both image
rotation goldens. An additional pinned readback of the same solid blue
rectangle rotated by one degree makes the edge requirement measurable:
without antialiasing it has no partially covered pixels; with
antialiasing it has 388 partially covered pixels and 9,792 opaque ones.

The native counterpart uses the exact Flutter fixture and actual
retained `Image.memory` and `Transform` widgets through wgpu. It
checks the center and the entire hard-edge footprint against the inverse
rotation. Every pixel is either fully blue or fully transparent. The
public provider does not yet expose `isAntiAlias`, and the corresponding
fractional image edge is absent. This is a compared mismatch, not
coverage of the antialiased golden.

## Missing asset while debugging

The original Flutter `widgets/image_test.dart:2859` passed both
goldens and the expected error text. The focused pinned Flutter and
native wgpu counterparts also control the actual asynchronous asset
failure. While pending, the 150 × 50 box has only its requested
two-pixel green border and no image content. The original missing-asset
message is reported before repainting. The next frame adds a red
placeholder and fitted error text; it does not remove the green border
or issue another diagnostic. Both probes sample the same border and
empty-center pixels and verify red ink after failure. These samples
verify paint and timing, not a byte-for-byte comparison of the entire
error text raster.

Provider images use the Flutter debug fallback only in debug builds;
custom error builders still win, and build-without-debug still uses
the empty image. This also retains existing error handling for an
already disposed widget. The native widget and precache controls and
both required software Vulkan raster checks passed.
