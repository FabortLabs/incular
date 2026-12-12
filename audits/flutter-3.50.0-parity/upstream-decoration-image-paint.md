# Decoration image paint

## Original drawing and nine-slice comparisons

Four exact-name registrations in pinned `painting/paint_image_test.dart`
passed. Incular's `flutter350_decoration_image_paint` target covers:

- :35 Cover and align: decoded image identity, centered 300×150 pixel crop
  starting at (0,75), and translated 200×100 destination at (50,75).
- :185 Uneven scale: a 208×142 bitmap at scale 3 is drawn without throwing.
  The same decoded image backs all nine draws. The pixel-space center and
  the logical fixed corners and destination are also checked.
- :206 Smaller than the slice borders: with the same 208×142 bitmap and a
  100×46 destination, the decoration still emits draws using the bitmap.
  The old code panicked on a negative inner extent and separately on
  rounded slice edges crossing. An empty center now feeds box-fit as zero;
  a collapsed center also uses a single shared boundary to keep both
  adjacent slices' coordinates in order.

Flutter records a single `drawImageNine`; Incular emits multiple bounded
image draws. Tests check the observable paint requirements, not the command
encoding, and do not assert GPU pixels.

- :165 Scale 2: the original checks the scaled center and destination
  arguments of `drawImageNine` for a 300×300 bitmap drawn at
  (10,20)–(430,420). Its scaled center exceeds the decoded image.
  The authored `scaled_center_slice_pixels_test.dart` confirms the pinned
  Linux Flutter tester paints the whole image into the requested logical
  rect: both edges, the center color seam, and pixels immediately
  outside the rect. It also covers one-axis overflow and a negative
  leading edge. Incular previously panicked on signed slice borders;
  the native regression checks the original bitmap and a single bounded,
  full-source draw at the correct translated destination for all four
  variants. This pairing does not assert Impeller behavior for an
  out-of-bounds center or imply a wgpu pixel readback on this host.

Both focused Rust paint targets passed (31 tests); all four originals
and the authored Flutter pixel probe passed.

## Ordinary image repetition

The authored `image_scale_paint_reference_test.dart` now also records
repeated image draws. Both axes and each single axis place the same
20×20 tiles as Flutter in a 50×50 box. Every tile is drawn under one
bounds clip. When a single tile fills the box, both implementations
skip the clip and emit just one draw. The first Rust run failed because
ordinary retained images emitted partial edge tiles with no clip.
The three focused Rust targets passed (25 tests), and both authored
reference cases passed. This adds no original registration credit.

## Flutter-specific paint diagnostics

Pinned :230, :269, and :312 now pair at the actual retained image
paint. A 300×300 decode in a 200×100 logical box reports a 600×300
display size at DPR 3, even though the fitted draw is 100×100.
A real repaint with unchanged image-size metadata does not repeat
the event, while a resized 200×150 box reports 600×450. A generated
300×200 bitmap without a label reports `<Unknown Image(300×200)>`.
An empty box does not emit an event. The observer is debug-only and
reports for the current retained view; the tests are single-view
and do not certify multi-view DPR aggregation or timeline posting.

Pinned :55 and :135 now pair the oversized-decode warning and
visualization. The mip-inclusive estimate exhausts the default
128 KiB allowance only when the decoded excess is strictly greater.
For the original 300×300 decode drawn into a 100×50 box at DPR 3,
the display is 300×150, the excess is 240,000 bytes, and the exact
warning reports 234KB and the cache-size suggestions. A paint at
the exact threshold and the larger 290×290 display do not warn or
add an effect. When enabled, the existing retained image draws once
in an inverted color group and flips vertically about the box
center. Disabling the diagnostic restores the authored paint.

An authored Flutter probe and actual Vulkan readback agree on
non-saturated colors above and below the center of an asymmetric
image. This also exposed a headless-only double sRGB encode:
channel 200 came back as 229 before switching the offscreen
default to the non-sRGB working attachment. Normal and disabled
captures now return the original pixels, without altering the wgpu
renderer or the window surface selection policy.

## Translated fits, repeated tiles, and shape clipping

Eight originals from pinned painting/decoration_test.dart now pair.
Both none and scale-down preserve the complete 100×100 source at scales
1 through 4 in a translated 250×250 box with bottom-right alignment.
Scale-down also constrains the image to the 20 px tight axis without
cropping. The default center is stable across six fits. A synchronous
paint provider with scale 4 emits a 25×25 top-left destination.

FitHeight with RepeatX and FitWidth with RepeatY each produce two
complete 200×200 tiles, with the correct translated origins and source.
After delayed decode, a circle and a rounded box clip the background
image before drawing it. A sharp rectangle adds no clip. All 20
targeted native tests passed. These check retained display-list
geometry, not a framebuffer golden or exact backend command types.

## Decoration image color effects

Four authored Flutter pixel controls initially passed for filter order
and box background isolation. That retained-command check did not
capture Flutter's opacity ordering for `Paint.invertColors`.
The WGPU pixel check below now covers that case.

## Image options and diagnostics

The original DecorationImage description pairs: provider and alignment,
one-decimal scale and opacity, and default medium quality appear in the
expected order. An explicit null-fit equivalent is omitted; non-default
fits and optional settings stay visible.

The original `painting/decoration_test.dart:306` passed on pinned
Flutter. It records one `drawImageNine` with a green source-replacement
filter, inversion, half opacity, bottom-left alignment, contain fit,
vertical repetition, high filter quality and antialiasing. The authored
pinned raster and required WGPU/GL readback both produce opaque magenta
for every pixel of the centered 100×100 draw inside the 800×600 frame
and transparent black everywhere else. Toggling the antialias flag
does not change nine-slice coverage; high sampling remains linear
and clamps at each patch. Incular emits bounded patches instead of
one engine draw.

Before the fix, the image was half-transparent magenta. Flutter
applies image opacity before its color filter and uses a paint
inversion matrix whose alpha output is input alpha plus RGB, not
ordinary color inversion. Controls also compare unfiltered half
opacity, half-alpha source and source-in replacement, and opaque
source replacement at zero opacity for both ordinary and nine-slice
draws. A real rotated fitted-image readback checks that a filter
capable of replacing transparent input cannot paint beyond the
ordinary image footprint or into the rest of its allocated box. Later
[rotated antialiasing controls](upstream-provider-image-edge-and-debug-raster.md#color-filtering-preserves-the-geometric-fringe)
confirmed that the filter must run before geometric coverage, not
through a hard clip around an isolated image layer.

### Missing direction for a mirroring image

The pinned original at `:357` passed. The checked painter configuration
reproduces all four ordered diagnostic nodes verbatim, including the
typed DecorationImage and ImageConfiguration properties and their
wide wrapped text. A mounted provider verifies the error is delivered
before loading or resolving its image. Valid LTR and RTL inputs are
accepted; independent directional alignment still uses its mount-time
scope check.

Affine color filters retain their supplied mode and color without
changing their execution stage, equality, or storage size. An actual
wgpu GL shader readback returns identical RGBA for the named source
filter and raw matrix, including transparent input. All 35 selected
native painting, clipping, filter-value, and GPU checks passed.

## Paint equality and pending error handlers

Five authored pinned Flutter tests passed. Two images with the same
provider and paint fields compare equal even with different error
callbacks; changing opacity compares unequal. Their box and shape
decorations follow the same value rule. Incular now excludes the error
callback from paint equality as well.

The held-failure comparisons reveal a deliberate lifecycle difference.
After a callback-only rebuild, Flutter keeps the old painter and invokes
its old callback. Incular preserves its existing live-handler behavior:
a callback-only rebuild installs the current handler without resolving
the provider again. A paint-changing rebuild also sends exactly one
failure to the current handler. Both behavior paths were tested for
mounted box and shape decorations, along with the older stale-stream
and placeholder cases. All 18 targeted native tests passed.

## Repeated and nested image crossfades

Pinned `painting/decoration_image_lerp_test.dart:21` passed its original
pixel assertions. The unchanged Dart test was also run in an isolated
package with `--update-goldens` to capture the full 792×48 frame locally,
not merely rely on the standard runner's Skia Gold skip. Its packed
straight RGBA is the fixed original for the retained wgpu/Vulkan test.
It checks every channel within one byte across all 41 padded cells.

The paired scene includes the explicit green/red percentages and all
four nested green retargeting sequences. Flutter's center assertions
read RGB only. The full original image also shows that nested identical
green can be translucent: at the middle crossfade the center's alpha
is 192, not 255. The native pixels match this and all transparent gutters
without changing the original layer contract. The one targeted Vulkan
readback passed.

## Mixed fits, repeated tiles and nine-slice edges

Pinned `painting/decoration_image_lerp_test.dart:373,885` passed.
Both locally regenerated original frames are checked against the
retained wgpu/Vulkan renderer, all 24 cells each. The first is
576×24 with transparent gutters; the second is 2400×1800 at 3×
over the original opaque pink backdrop. They cover endpoint fit,
different repetition axes, opacity, scale and two center slices.

Before the repair, the center-slice texture reads crossed patch
edges. About 2,300 pixels at 1× and 22,000 at 3× showed the wrong
neighbor color, in some cases changing a channel by 120 bytes.
The wgpu sampler now clamps each linear slice at its source texel
centers. It still shares the ordinary linear sampler and batch
and adds no per-image instance storage. FilterQuality.none still
uses nearest and the whole-image fallback is unchanged.

All nine-slice pixels, gutters and alpha remain within one byte.
Only interpolated RGB inside the ordinary varying-color cells
allows two bytes at 1× or three at 3× for the two renderers'
measured filtering/compositing rounding. All three Vulkan frames
and 21 focused widget tests passed. Hosted Skia Gold was not fetched.


## Placeholder ownership at completion

Pinned :847 verifies a single handle is released when the primary
completes, before another draw. The mounted Incular control now counts
the decoded resource's owners without acquiring another handle. It
observes precisely one owner released synchronously on completion. The
previously retained output remains drawable until the next frame,
which paints the 100px primary and retires the last 10px placeholder
pixel owner. A synchronous primary still does not paint the placeholder.
Both original Flutter cases and 19 focused native tests passed.
