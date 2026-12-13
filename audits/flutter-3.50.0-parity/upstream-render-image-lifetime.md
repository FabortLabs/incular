# RenderImage constraints and image lifetime

Pinned Flutter 3.50.0 `packages/flutter/test/rendering/image_test.dart`.

- **:154 Null image sizing.** All four sizes match. An unset dimension
  takes the parent's minimum; a specified dimension is clamped before
  being made tight. There is no raster or destination blend without an
  image.
- **:18 Image sizing, paired difference.** All nine square, wide, and tall sizing
  checks match, including increasing a second axis to keep the aspect
  ratio when constraints allow it and the exact result when they do
  not. The Dart `RenderImage.toStringDeep` snapshot is not shared.
- **:229 / :246 Image disposal and reapplication, paired differences.** Equal
  decoded image handles keep the retained render object, layout,
  picture, and image. Clearing it keeps the render identity, removes
  the raster from the next frame, and releases the image when its
  caller's handle is dropped. A cloned Rust handle shares pixel
  ownership through an Arc; Dart's exact handle stack counts are not
  compared. Previously a root RawImage changing to an empty handle
  would become an incompatible SizedBox and panic.
- **:264 Image disposal, paired difference.** Dropping the Rust tree frees
  the retained decoded pixels if no published display list or caller
  still owns them. Rust cannot inspect the disposed render object's
  null getter, and does not emit Dart's debug handle stacks.

The native `image_layout` and `paint_options` targets passed 44
tests. The lifetime probes use real decoded resource ownership, not
only whether image commands disappear.

## Source replacement invalidation and image hit edges

Replacing a source with another of the same decoded dimensions repaints
without changing layout. Changing dimensions still remeasures an image
with intrinsic sizing; two explicit widget dimensions keep their size
when replacing, clearing, or restoring the source. In the pinned
authored case these are the actual RenderImage layout and paint flags.
The native case checks real paint handles, render identity, and phase
counts before and after each frame.

An image owns the half-open layout box, even if no pixels are loaded.
The right and bottom edges and zero-size boxes are not image hits.
The authored Flutter and native hit-test probes exercise those edges;
no extra upstream registration is counted for either authored case.

## Painting shared ImageInfo at its logical scale

The authored pinned and native controls put the same decoded
20 × 10 pixels into RawImage at scale 1, scale 2, and back.
The original render remains mounted; its logical bounds and
paint destination change to 10 × 5 at scale 2 while the encoded
source rectangle and image identity stay unchanged. Renaming
only the metadata label leaves the geometry untouched. All 54
focused image layout and paint checks pass; this authored
comparison adds no original registration credit.

## Replacement and deferred WGPU snapshots

The three unchanged disposal registrations passed on pinned Flutter.
The separate [mounted ownership probe](reference-probes/test/raw_image_replacement_ownership_test.dart)
also reapplies a clone, replaces the red source with blue, clears it,
and unmounts it. The same RenderImage remains through replacement and
clearing; its exact Dart wrapper counts drop as the old sources are
released. Previously materialized red and blue rasters stay unchanged.

Incular's WGPU probe records actual red/blue scenes and checks all 256
pixels of each one, plus a fully transparent frame after clearing.
Resubmitting the same asset does not paint or lay out again. Replacing
and clearing the source do not change its render ID or fixed geometry.
The old scene is first rasterized after its live tree has been dropped
and still paints red. Weak handles confirm each decoded allocation
disappears once its last recorded scene is released, even though the
GPU upload cache is still alive. This does not emulate the exact Dart
debug handle-stack API or resurrect an already disposed Rust render;
this is an architectural ownership difference, not literal Dart handle-stack parity.

## RawImage default minification

Flutter's pinned RawImage and RenderImage default to Medium.
The new fixture shrinks a 16×16 source to 2×2: the left column in
both rows is gray 223 with Medium and gray 128 with explicit Low;
the right column is opaque black in each result. Incular's omitted
setting previously painted 128, even though the provider-backed Image
already defaulted to Medium. RawImage now defaults to the same mipmapped
sampling, while an explicit Low still uses its original bilinear path.
This is an authored raster regression and does not add a registration.

Both authored Flutter probes, all 54 focused native layout/paint cases,
and the six WGPU raw/provider image tests passed.


## Live defaults and disposal beyond the Dart diagnostic surface

All four unchanged originals were rerun. The mounted native 10×10
RawImage under Flutter's 25×25 minimum starts paint-dirty, keeps
center alignment and Medium sampling, and draws its unchanged source
into the centered 10×10 rectangle without a color-inversion filter.
The eight other size/constraint combinations also match. The original
Dart diagnostic string is not shared.

Clearing now checks the live retained render's explicit absent image
as well as the next frame's lack of image draws. Reapplying the same
descriptor and a fresh descriptor with the same image remain
paint- and layout-inert. Removing the mounted render invalidates its
ID and leaves pixels owned only by an independent published snapshot;
dropping that snapshot releases the allocation. Dropping the entire
tree without a published snapshot releases the same resource directly.
The exact Dart open-handle stack counts and post-disposal null getter
remain architectural differences. All 55 focused native image layout
and paint checks passed.
