# Repaint boundary capture

Pinned rendering `proxy_box_test.dart:167,258` pass. They exercise
logical 100 × 200 with image ratios 1 and 2, a partly transparent black
child with an opaque white sibling, and the same layer captured with a
negative origin at both ratios.

Incular now records a painted RepaintBoundary or translated layer for
a separate image target. The retained tests verify local origin and
crop placement, independent and ceil-rounded image dimensions, removal of
surrounding window content, retention of child opacity and transforms, and
rejection until the boundary has current paint. Recording does not change
the published window scene, its diagnostics, or composition callbacks.

Actual wgpu readback, required rather than skipped, pairs the original
dimensions and byte assertions. At 20 × 20 the layered composite returns
128-alpha black and opaque white at the pinned coordinates. At crop
(-10, -10, 30, 30), both 30 × 30 and 60 × 60 outputs keep transparent
padding and the exact translated black/white sample locations. The red
window sibling cannot leak into the image.

Native callers can submit and immediately obtain an owned GPU image, or
await a readback on the lazily created native worker. The test receives
dimensions before reading, checks the asynchronous route without borrowing
the renderer while waiting, rejects over-limit targets before allocation,
and reads a submitted image after the renderer is dropped. Capture reuses
the production wgpu draw and effect pipelines without presenting or
resizing a native window. These focused cases use Vulkan with SwiftShader;
browser readback and native-window backend coverage are not claimed.

## Independent capture sources

The pinned authored probe holds two images at once and returns the
respective 50%-opacity red and blue pixels on repeat reads. Its straight
format matches Incular's readback; the probe separately checks Flutter's
premultiplied format. The native Vulkan regression uses independent
LayerTrees with identical local layer slots and generations. Before the
fix, the blue capture returned the first tree's red pixel. Capture now
uses its own transient source, effect and backdrop caches rather than
borrowing the window's warm entries. It recycles allocations after
submission, retains no captured layer cache bytes, and leaves the main
surface and its caches untouched. The existing two original registrations
were already credited; the authored regression earns no extra credit.

## Composition callbacks during capture

The pinned authored probe calls `OffsetLayer.toImageSync` twice
and `toImage` once. Scene construction notifies the captured root
followed by its picture descendant, never the enclosing window
or sibling. The async call notifies before its image resolves.
The native counterpart checks three recordings followed by the
unchanged window publication. Recording now dispatches the normal
subtree-only observers after restoring primary-scene caches; the
next window frame reuses its existing command buffer and notifies
its own complete tree. These are authored lifecycle controls,
not additional original registration credit.

## Transparent descendants

The authored pinned `repaint_boundary_zero_opacity_child_test.dart`
and required-backend wgpu regression exercise ordinary Opacity and
controller-driven FadeTransition. They capture the entire 800 × 600
boundary on first layout, after a hidden child changes tint at
effectively zero alpha, on reveal, and through another hide, edit and
reveal. All hidden frames are red; visible frames have exactly a
20 × 20 green or blue patch with no changes outside it. The animated
reveals change only the controller, without replacing the child.
Incular previously refused the first boundary capture because the
hidden branch still reported pending paint. It now keeps that work
out of the visible frame, and reschedules it on reveal before the
boundary can be captured. These are authored controls, not original
registration credit.

## Collapsed geometry

The authored pinned `repaint_boundary_collapsed_geometry_test.dart`
and Vulkan wgpu capture tests check an empty FittedBox child, a singular
static Transform, and a controller-driven ScaleTransition. Before the fix
the first frame could not be captured with either static wrapper. Each
fixed capture matches every reference pixel through the initial
collapse, hidden color changes, and two reveals. The controller-only
reveals leave the render descriptors in place. Hidden geometry now parks
its pending paint rather than blocking capture of the visible scene;
layout or a drawable transform resumes that paint. A finite singular
transform with a matrix image filter still records its child. This
verification is authored and adds no original registration credit.

## Transparent sliver scopes

Pinned authored `sliver_opacity_boundary_capture_test.dart` repeats
the hidden-edit and reveal sequence with SliverOpacity and
SliverFadeTransition. Required Vulkan wgpu readback matches every
pixel of the six 800 × 600 frames in each trace. A dirty inner
boundary cannot be captured by itself while its paint is deferred,
but it no longer blocks a clean visible ancestor's capture. Both
sliver variants retain the same child through the sequence. A third
comparison moves a never-painted globally keyed boundary out of a
transparent sliver into a box parent: the same element resumes
paint and its exact 20-pixel strip becomes visible. These authored
checks do not add original registration credit.

### Interior layer capture

Pinned rendering/layers_test.dart :526 and :544 passed unchanged. The
native comparison builds the same retained parent → child → interior
offset chain, with a background sibling at the root and a grouped red
picture to make incorrect cache ownership or placement visible. It
captures the parent, submits a 10×10 interior snapshot asynchronously,
and rasterizes the parent again before reading the pending snapshot.
Every parent pixel is identical, including the offset exactly at (6, 4).
Both asynchronous and blocking interior readback produce identical
pixels, with red alpha 128 at local (0, 0) through (4, 3), no ancestor
offset or sibling color, and full transparency outside the picture.
The post-sync parent is likewise unchanged. A subsequent parent
raster observes a real layer change without affecting the old
snapshot. Five focused native tests passed with real WGPU Vulkan
readback (software adapter, no GPU skips).
