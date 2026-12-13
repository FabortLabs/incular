# Image filter quality in WGPU pixels

The exact three original registrations in
`widgets/image_filter_quality_test.dart` ran on pinned Flutter 3.50.0.
Their local PNG references were regenerated from that executable and
the unchanged test, then all three originals passed against those
references. The committed test fixture includes the original encoded
3 × 3 diagonal image and the three observed 9 × 9 captures at ratio 3.

Incular decodes the same encoded PNG through the mounted memory image
provider and captures its real WGPU image. The default uses
linear/mipmap sampling, High uses the cubic filter, and None uses
nearest-neighbor. All 81 RGBA pixels of each original are exact;
the tests also verify the filter actually recorded on the Image command.

Incular previously defaulted to Low/linear. Upsampling hid the error
because both Low and Medium magnify linearly. In the authored pinned
minification control, the default and explicit Medium each read back
`[159, 159, 159, 255]` at 1 × 1, while explicit Low reads
`[0, 0, 0, 255]`. The native baseline incorrectly drew that black
center texel by default.

The default for retained widget/render images is now Medium, like
Flutter's Image, RawImage and RenderImage. The same native minification
test now matches both exact pixels above. Unrelated Canvas/filter-quality
defaults stay unchanged. WGPU already chooses its normal linear path for
magnification and materializes image mipmaps only when minifying.

Eleven focused WGPU cases passed, including the four image-filtering
cases, text/default colors, decoration crossfades, and oversized-image
paint. Three originals and the authored Flutter minification control
also passed. WGPU stayed
the native renderer.
