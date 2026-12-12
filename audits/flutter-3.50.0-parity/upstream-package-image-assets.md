# Package image assets and exact asset scale

All four pinned `widgets/image_package_asset_test.dart` registrations
(:9, :14, :19, :26) passed. Both provider types form the original
bundle key `packages/test_package/assets/image.png`. The widget
constructor selects the resolution-aware provider when scale is omitted
and the exact provider when scale is supplied.

The mounted Rust fixtures go beyond inspecting provider type: a real
package manifest and distinct PNGs in an inherited bundle produce blue
pixels at ambient DPR 2 and red pixels when the requested scale is 1.5.
The exact-path test overrides the ambient bundle with a bundle that
contains the base asset but no manifest, and draws that explicit
bundle's pixels. These checks compare decoded pixels, native display-list
source selection and logical size, not an additional GPU sampling run.

`Image::asset_with_options` adds package, scale, and bundle overrides
without changing `Image::asset`. Twelve focused native provider,
bundle, and constructor checks passed.
