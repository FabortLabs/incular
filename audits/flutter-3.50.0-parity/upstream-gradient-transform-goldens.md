# Gradient rotation goldens on WGPU

The original Flutter 3.50.0 framework test file is replayed without
source edits. Its :1102 and :1110 registrations expand into linear,
radial, and sweep goldens at 45° and 90°. The Linux tester regenerates
all six reference images, rather than downloading a remote Gold
baseline. Incular mounts the corresponding CustomPaint, creates the
public box-relative gradient shader, captures its repaint boundary
through WGPU, and compares all 300×400 RGBA pixels per image.
The comparison used Vulkan with llvmpipe, not a hardware benchmark.

Before the fix, the 45° sweep drew the wrong endpoint along its start
ray: 150 pixels were dark blue instead of white. Subtracting a rounded
angle from an approximate `atan2`, plus interpolated local coordinates,
could wrap an on-ray pixel to the opposite end. The bounded sweep now
rotates the point before computing its angle. For translated geometry,
the real device sample maps directly into gradient coordinates rather
than relying on interpolated positions at the discontinuity. A
readback control checks the exact white ray and both color sides in
the square, rounded and path production shaders.

Lookup samples also now center the texture coordinates on the
texels baked at `i / (width - 1)`, reducing the residual color drift
without changing table size. Alpha matches every pixel. No image has
any difference greater than one RGB byte. Exact golden parity remains
partial because the 8-bit color ramp and raster math are not identical:

| Original fixture | Before: any RGB difference | After: RGB differs by one |
| --- | ---: | ---: |
| Linear 45° | 44,987 | 39,703 |
| Radial 45° | 12,730 | 11,128 |
| Sweep 45° | 55,083 | 47,487 |
| Linear 90° | 41,510 | 35,469 |
| Radial 90° | 9,591 | 8,104 |
| Sweep 90° | 55,225 | 47,085 |

In addition to the six original comparisons and three real shape
controls, the focused WGPU sector, shader mask and texture-cache tests
passed (13 tests). Other backends, arbitrary geometric transforms,
and exact byte equivalence are not inferred from this check.

```sh
bash audits/flutter-3.50.0-parity/replay-original-gradient-goldens-linux.sh
```

## Rotated ray and opaque edge regression

All six unchanged Flutter goldens were regenerated again. The
strengthened WGPU comparison checks fully opaque corners in every
image. The 45° start-ray samples are exactly white in both engines;
at 90° the ray falls between pixels and the neighboring columns
stay on opposite color sides. Actual WGPU alpha is identical on
every pixel. On this SwiftShader/Vulkan run the differing RGB
pixel counts, in table order, are 39,815, 11,114, 47,507, 35,469,
8,105, and 47,093; the maximum channel difference is one in each.
The two original registrations are now paired differences, not
byte-exact matches. The unchanged test file still produces six
goldens from the two original registration sites.
