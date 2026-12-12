# Isolated opacity restoration precision

The pinned [Flutter probe](reference-probes/test/opacity_restore_rounding_test.dart)
forces a real opacity layer with overlapping child rectangles. The sampled
pixel comes from the second rectangle outside the overlap, so the group's
source color is known. It varies three source alphas, three destination
alphas, and five parent opacities. All 45 captured premultiplied RGBA samples
match the integer translucent-sprite restoration rule in the
[pinned software reference](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkBlitRow_D32.cpp#L82-L137).

For an opacity byte (a), premultiplied source bytes (S), and
destination bytes (D), this reference rule uses:

    weight = a + 1
    remainder = 65535 - S.alpha * weight
    dst_weight = (remainder + (remainder >> 8)) >> 8
    result = (S * weight + D * dst_weight) >> 8

Unlike ordinary floating-point SourceOver, it truncates once after mixing
both weighted inputs. A half-opacity opaque yellow over opaque blue becomes
`(128, 128, 126, 255)`, while half-opacity restoration of a half-alpha red
source retains blue 191. This explains why a global one-byte correction
would break already-correct regions of the same backdrop scene.

The native authored probe puts the same 45 cells into one wgpu capture.
It compares reconstructed premultiplied bytes and checks that all 45
groups actually used isolation. This is a separate compositing problem
from the already-fixed [receiving clip bounds](backdrop-source-group.md).
The baseline differs in 32 of 45 samples on Vulkan and 37 of 45 on
GL. Every observed channel error is one byte. The byte-layer restoration
path keeps both inputs quantized until their final mixed result. It
copies only the receiving device rectangle to a pooled scratch texture,
then restores onto the original target, without a second full-frame
texture. The atlas copies 4,455 device pixels (45 groups of 11 × 9) and
creates no alternate blend target. Floating-point layer alpha and other
target formats do not use this integer path.

The 45-cell atlas passes byte-for-byte on Vulkan and GL. The two
unmodified pinned opacity neighbors still pass. These supplemental
cases do not change the original registration tally.
