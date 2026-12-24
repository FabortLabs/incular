# External texture widget

All four unchanged `widgets/texture_test.dart` originals passed on
pinned Flutter. They verify that ID 1 and the freeze or filter option
reach the mounted TextureBox and emitted TextureLayer. Flutter defaults
to FilterQuality.low, and forwards an explicit FilterQuality.none.
The originals inspect layer configuration, not actual host video pixels.

Incular now resolves the texture ID in an explicit view-scoped registry.
A mounted Texture owns a repaint boundary; incoming immutable frames
repaint its picture without rerunning widget build or layout. Actual
1×1 and 2×3 frames go into the same 120×60 destination. Unknown IDs
are blank, a distinct registry cannot supply the same numeric ID, and
retiring then reusing an ID cannot show the old producer's frame.
Changing sampling preserves render identity and geometry. Replacing
the immutable descriptor can revisit two transparent layout wrappers;
the direct Flutter render setter does not need that work.

The two focused required-GPU captures used Vulkan/wgpu on SwiftShader.
Default and explicit Low give identical 4×2 pixels with interpolated
red/blue middle samples. None instead yields exactly red, red, blue,
blue per row. A frozen view keeps all eight red pixels when a blue
frame arrives, then displays all eight blue pixels on unfreeze.
Deregistration clears all eight pixels, and unfreeze and deregistration
each release their obsolete decoded CPU frame. Four focused native
runtime and painter checks also passed, including no frame request
when publishing to a frozen-only consumer that already has pixels.

Since 24 December 2026 the same widget also draws textures that live on
the GPU: a `wgpu` or Direct3D 11 texture, a shared Windows handle, an
`IOSurface`, a dma-buf or an `AHardwareBuffer`. These frames are sampled
where they are; nothing is copied through the CPU.
[Three tests](../../crates/incular/tests/external_texture_widget.rs)
check that a GPU frame repaints live textures only, that a frozen texture
waits for its first frame, and that unregistering blanks it.

All four originals therefore match: ID, freeze and sampling, with `Low`
as the default, reach the drawn frame. That a retained picture draws it
instead of a `TextureLayer` is internal.

Still missing: YUV frames, and hardware video decoding. Importing an
`AHardwareBuffer` has only been compiled; `IOSurface` and dma-buf imports
are tested by CI alone.
