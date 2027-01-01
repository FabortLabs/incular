# incular-wgpu

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Owned native surfaces, GPU resources and execution of rendering commands through WGPU or native Windows D3D11. |
| API class | backend; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Shared compositor with WGPU execution and native Direct3D 11 execution on Windows. |

`SharedGpuContext` owns an application's one `wgpu` instance, adapter, device,
queue, shared target-format pipeline bundles, shared image/gradient
textures, and glyph atlas storage. Each `WgpuRenderer` owns one `WindowGpuState`: its native
surface/configuration, physical presentation state, stencil attachment,
dynamic instance buffers, and retained compositor/effect caches. This lets
multiple desktop windows share one GPU device without leaking Winit types
through Incular's public API.

`WgpuRenderer::render_with_budget` accepts a `PrefetchBudget` deadline and
optional queue and input-generation signals. Visible drawing, capture,
safety-critical eviction and submission take priority. After presentation
or an unchanged scene, four lanes rotate first choice: nearby culled runs,
offscreen pictures, small decoded linear images, and staging cleanup.
Admission rechecks urgency and remaining time per unit, including an
allowance for flushing admitted masks. Per-window costs rise immediately,
smooth cheaper samples and age cold spikes on spare frames. Fixed work caps
still apply even with a coarse clock. Interrupted passes resume on another
real frame, never by scheduling one. Oversized staging spikes (over 1 MiB per
stream) still shrink synchronously when unused. This is cooperative, not
preemptive: an admitted raster, upload or shrink may overrun. Plain `render`
allows 16 ms from entry on native surfaces and uses deterministic work
limits for unpaced headless rendering.

On a memory warning, call `SharedGpuContext::trim_memory_pressure` with
exclusive access to all its renderers (including popups). It releases
regenerable window caches and resets adaptive budgets without resetting
resource identities or configured limits. When any renderer is missing,
only the supplied windows are trimmed: the device atlas may still be in
use. An empty iterator trims a detached device with no renderers. Already
submitted work and owned captures keep their allocations as long as needed.

`WgpuRenderer::new` remains the single-window convenience constructor.
The default `incular` desktop build on Windows executes the same retained renderer
through Direct3D 11 and DirectComposition. Layout, glyph caches, paint batching,
clip stencils, effects and multi-window resource ownership are shared with WGPU.
The build translates each built-in shader to Shader Model 5 HLSL and, on a
Windows build host, compiles every entry point to bytecode with the system
FXC, the way Impeller compiles its shaders offline. Apps embed only that
bytecode, compressed: they create pipelines without compiling anything, and do
not load `d3dcompiler_47.dll`. Builds from other hosts embed only the HLSL and
compile each shader on first use.
Enable the facade's `dx12`, `vulkan` or `gl` feature to use WGPU on Windows.
DevTools enables the WGPU DX12 path for GPU timestamp profiling. On DX12,
when no `dxcompiler.dll` sits beside the executable or on `PATH` and
`WGPU_DX12_COMPILER` is unset, the renderer uses the newest Windows SDK's
DXC rather than FXC, which takes up to half a minute per pipeline.
The `static-dxc` feature links DXC into the binary instead (~22 MB more,
and the build needs the Visual Studio ATL component), for apps that ship
on DX12 to machines without the SDK.

The built-in DX12 pipelines (including image mips and the AMD bootstrap)
need no compiler at runtime at all: the build writes the HLSL wgpu would
generate for each pipeline's layout (`dxil.rs`, from the layouts in
`src/bind_layouts.rs`), compiles it to Shader Model 6.0 DXIL with DXC, and
the renderer passes the bytecode to wgpu as a passthrough shader (~0.75 MB
of the binary). DXC comes from `INCULAR_DXC` (a path to `dxc.exe`) or the
newest Windows SDK; builds without either compile at runtime as before.
The `precompiled_shaders` test checks the build's HLSL against what wgpu
generates for the same pipelines, so a wgpu upgrade that changes its
register layout fails the test instead of binding wrong resources.

Metal builds do the same with Metal libraries (`metallib.rs`): the build
writes the MSL wgpu would generate for each pipeline's slots and, on a
macOS build host with Xcode, compiles it for MSL 2.3 with `xcrun metal`.
Xcode 26 downloads that compiler separately:
`xcodebuild -downloadComponent MetalToolchain`.
Vertex stages read their attributes as stage inputs, so the libraries do
not depend on vertex buffer layouts. macOS 11 and iOS 14 or newer load
them; older systems, and builds made without Xcode, compile at runtime.
This path has only been checked from Windows so far, not run on a Mac.

Incular keeps wgpu's default indirect-call validation when a Vulkan or
DX12 backend is a candidate. The instance has to decide before adapter
selection, so even a fallback adapter can pay the validation setup cost.
Direct-only configurations skip that startup work unless explicitly
requested. `INCULAR_GPU_DISABLE_INDIRECT_GLYPHS=1` before device creation
forces the original direct path; disabling validation also forces it.

The WGPU device requests a manual memory allocator policy starting at 4 MiB
blocks and growing to 64 MiB (the same upper bound as `MemoryUsage`):
smaller allocation blocks suit retained UI resources while caches and resources
continue to grow with demand. This is a driver-dependent hint, not a memory cap.

WGPU backend selection honors `WGPU_BACKEND` (for example `vulkan`, `dx12`, or `gl`).
Without an explicit override, Windows tries DX12 first to avoid loading unused
graphics backends, retrying the broader set if DX12 cannot meet the surface
contract or finds only a CPU adapter. Android uses Vulkan alone. A host whose
renderer fails to start, or keeps losing its device, calls
`SharedGpuContext::give_up_backend`, and OpenGL ES has the next turn. After it
failed as well, Vulkan is tried again. The device reserves 8,192 live non-sampler
bindings instead of WGPU's million-entry default DX12 heap. This shared-device
capacity is finite; exceptionally large applications can set
`INCULAR_GPU_MAX_NON_SAMPLER_BINDINGS=65536` (or another positive `u32` value)
before startup to opt into a larger heap. Invalid values use the 8,192 default;
values unsupported by the selected adapter fail device creation.
Normal surfaces request one queued frame to reduce swapchain allocation.

The reproduced Radeon 610M driver (DX12 `32.0.21036.11002`, Vulkan
`25.10.36.11`) needs a one-time, 256-presentation bootstrap on a temporary 1×1
surface to stop its idle worker spinning. Only this known Windows GPU/driver
combination incurs the startup work. No continuous redraw is installed, and
temporary resources are released before normal rendering. See the
[hardware investigation](../../benchmarks/desktop/AMD-HARDWARE.md) for the
reproducer, startup tradeoff, applicability and measured remaining memory gap.

Pipelines compile and validate on first use, once per shared target format.
Unused effects and blend variants therefore do not allocate shader/pipeline
objects. When a native window creates the shared resources for a format,
wgpu starts compiling common rectangle, text, image, path and composite
pipelines on worker threads. Headless renderers compile on demand or during
explicit shader warm-up, so a short capture can finish without leaving
window warm-up workers running. First use can incur compilation latency.
Validation errors are labeled
`RendererError::PipelineCreation` values and are cached along with successes.
Pipeline diagnostics count compiled objects, not the number of descriptors.

GPU timestamp queries are opt-in through the `gpu-profiling` feature, enabled
automatically by desktop `devtools`. The profiler dependency, renderer state and
query execution code are compiled only with this feature. Ordinary applications
avoid the profiler as well as query pools and timing readback buffers; GPU timing
is unavailable when disabled.

`WGPU_ADAPTER_NAME` selects a case-insensitive substring of an adapter name.
The adapter must support the surface and requested transparency; an unmatched
override returns `RendererError::AdapterNameNotFound` rather than silently
using a different device. An empty override preserves automatic selection.
On Windows, `WGPU_BACKEND=dx12` plus
`WGPU_ADAPTER_NAME=Microsoft Basic Render Driver` explicitly selects WARP,
the OS software renderer. It bypasses the AMD driver and reduces idle resident
memory on the benchmark host, but rendering uses CPU time and is not a hardware
performance fix. See the [same-machine comparison](../../benchmarks/desktop/AMD-HARDWARE.md).

Multi-window platform code creates one `SharedGpuContext` from the first
window's owned `WindowSurfaceTarget`, then calls
`SharedGpuContext::create_renderer` (or `WgpuRenderer::new_with_shared`) for
each later window. A zero-sized surface is deliberately not configured or
presented. Surface loss and resize are window-local. After a device
loss every frame returns `RendererError::DeviceLost`. No host recovers from it
yet, which takes a new `SharedGpuContext`; external textures are ready for that.

Every renderer is created with an explicit `TransparencyMode` plus an independent
scene `background_color`. WGPU's
`CompositeAlphaMode::Auto` is never used as transparency policy because it can
resolve only to opaque/inherited compositing. Incular's source-over scene
accumulation stores premultiplied RGB, so transparent surfaces prefer
`PreMultiplied` and present directly. A surface exposing only `PostMultiplied`
is supported through a final premultiplied-to-straight presentation pass. If a
backend exposes neither transparent alpha mode, renderer initialization fails
instead of silently presenting the requested transparent window as opaque
black.

The renderer clears only the root scene to `background_color`; retained effect
and isolation targets remain transparent. Destination-reading blend modes see
that background as the initial root destination. When a non-transparent
background is configured, destination promotion uses the full view so the
background is represented exactly once across the complete presented frame.

The first window's transparency contract also participates in shared-adapter
selection. Incular preserves WGPU's preferred compatible adapter when it can
satisfy the requested surface alpha; otherwise it searches the instance's
enabled adapters for a compatible one, respecting `WGPU_POWER_PREF` instead of
inventing a framework-specific GPU preference. Later windows stay on that one
shared device and fail explicitly when their native surface cannot satisfy a
requested transparent contract.

Incular composites in encoded sRGB, like Flutter (Skia and Impeller),
browsers and CSS: colors, image texels and gradient stops are uploaded as
their encoded components (`incular_rendering::working_rgba`) and blended
directly. `select_surface_format` therefore configures the non-sRGB variant of
the backend's preferred swapchain format. An sRGB swapchain would blend in
linear light, which renders a translucent dark panel such as
`rgba(3, 4, 7, 245)` over a light page as mid-grey instead of near-black.

Surface readback has one backend-independent representation: `CapturedFrame`
is top-to-bottom straight-alpha RGBA8. BGRA surfaces are reordered, and
premultiplied readback is unpremultiplied in the surface's own space (linear
light only for the sRGB fallback format).
This keeps simulation screenshots consistent whether native presentation uses
opaque, premultiplied, or postmultiplied alpha.

`SharedGpuDiagnostics` and `WindowGpuPresentation` expose native-free
ownership diagnostics for headless tests. In particular, image and matching
DPI-specific glyph resource identities are context-wide, while presentation
generation and compositor caches remain per window.
Pipelines and gradient bind groups are cached by target format, so windows
with an unusual surface format receive a compatible variant without rebuilding
the common-format path every frame.

Text shaping remains in `incular-text`. Layout positions, advances, line
metrics, and font sizes are logical pixels. This crate turns each logical font
size into a DPI-specific physical raster request (`logical_size × scale`,
quantized to 1/64 physical pixel), keys grayscale masks by font ID, glyph ID,
physical size and quarter-pixel origin, then stores them in retained page-growing
`R8Unorm` atlas textures.
Changing a window from 1x to 2x therefore requests new 2x masks without
reshaping the logical paragraph. Integer device-pixel movement reuses masks;
fractional movement selects one of at most 16 phase variants per size and glyph.

## External textures

`external_texture` turns a `GpuTextureSource` (or a closure) into the
`ExternalTexture` that `PaintCommand::ExternalTexture` draws and a `Texture`
widget shows. The renderer pulls: while it lowers such a command it asks the
source for its texture, with the `GpuDevice` in use and the size in device
pixels, when a frame was announced, the size changed or the device is a new
one. The call runs on the rendering thread. `SharedGpuContext::gpu` gives the
same `GpuDevice` outside of it.

- A `GpuTexture` comes from `GpuDevice::create_texture` or `import_texture`,
  which check it and bind it once. It carries its device, so the renderer
  tells a texture of another device apart: a live one fails the frame with
  `RendererError::ExternalTexture`, a lost one draws nothing.
- It is drawn by the image pipelines, through a view without the sRGB suffix.
  The single-image shaders turn premultiplied or opaque texels into the
  straight color they work with; `sampling.y` says which it is. Draws keep the
  texture alive and never join image tables or kept picture batches.
- A YUV frame is two or three textures, one per plane, with a pipeline of its
  own (`yuv_image_shader`). The shader samples the planes and converts the
  result, so there is no conversion pass and no RGB copy. `sampling.y` holds the
  packing of the planes and an index into a uniform table with the conversion
  of every matrix, range and sample depth. A color filter is part of the same
  shader. Luma is filtered like any image, chroma at most linearly.
- `GpuDevice::create_yuv_texture` and `GpuTexture::write_yuv` upload planes from
  CPU memory with every renderer, including D3D11 and WebGL2.
- Every announced frame gets a new `ImageId`, so batches and the backdrop
  cache see changed content even when the texture is the same one.
- `ExternalTextureFrame::hold` copies the texture on the GPU when it is next
  drawn, for frozen widgets.
- On Windows, `open_shared_texture` opens a Direct3D NT handle without a copy,
  with the DX12 and the native D3D11 renderer. The native D3D11 build has no
  `wgpu` device; it offers `d3d11_device` and `import_d3d11_texture` instead.
- `open_io_surface` (Metal), `open_dma_buf` and `open_hardware_buffer`
  (Vulkan) do the same on Apple systems, Linux and Android. The renderer turns
  the needed Vulkan extensions on when the driver has them. Other backends
  return `SharedHandlesUnsupported`. All of them take YUV frames.
- An Android YUV buffer can have a format that only its driver knows, which
  Vulkan reads through a sampler with a YCbCr conversion, and `wgpu` has none.
  `external_texture/ycbcr.rs` copies its samples, unconverted, into an `R8` and
  an `RG8` texture with two raw Vulkan passes. The textures are reused once
  nothing shows them.
- In browsers, `copy_browser_frame` copies a video element or a `VideoFrame`.
- `GpuTextureSource::release` is called when the device is lost or given up.
  Hosts watch `GpuDevice::is_lost` and make a new `SharedGpuContext`.

`frame_allocations` counts what a frame of a kept texture allocates.
`yuv_frames` compares uploading NV12 with converting it on the CPU.

## Parallel CPU preparation

On native hosts, cold glyph masks, complex fills and strokes, and stencil
path clips share one nonblocking budget across all windows. The renderer
does part of each batch. At most two scoped helpers work alongside it,
leaving one hardware thread free when possible. A busy budget, failed
thread creation, WebAssembly or fewer than three CPUs means serial
fallback for unscheduled jobs. No helper holds a device, command buffer
or atlas allocation.

A visible mask miss can look ahead 48 glyph positions in the same shaped
run. At least 12 distinct cold masks are required. The renderer checks
the exact device phase, font location and size. Parallel scratch is capped
at 65,536 output pixels per mask before supersampling; larger masks use the
ordinary serial limit. Speculative prefetch still checks its deadline and
quota one glyph at a time.

Each mesh batch considers up to 48 draws or distinct stencil misses, with
at least eight misses and 512 path elements. Clip discovery stops at
unknown scopes and examines at most 192 commands. Workers prepare mesh
bounds and interleaved upload vertices up to 80 KiB per job. Larger
uploads are packed on demand. The renderer admits results in draw order,
including page pins, generation checks and GPU writes. Worker counts are
reported in `glyph_worker_rasters` and `path_worker_tessellations`;
`raster_time_total` counts each parallel interval once.

## Glyph rasterization

Production masks use Skrifa outlines and `ab_glyph_rasterizer`.
Font tables are parsed once
per `FontId`; outlines are decoded only for requested glyphs on atlas misses.
This avoids retaining every flattened outline in a font, which made the former
`fontdue` rasterizer expensive for sparse UI text. The bounded font cache owns
shared immutable font bytes and a table parser; transient outlines are released after each
mask is generated. Pixel-per-em conversion preserves the shaping engine's scale,
and bitmap allocation is capped before allocation. The cache identity is
`(FontId, variation location, glyph ID, physical ppem in 1/64 pixels, quarter-pixel X/Y phase)`.
Translation-only text rasterizes the device-space phase into the coverage mask,
then places the quad on integer physical pixels to avoid a second bilinear blur.
Rotated, skewed and scaled compositor transforms retain affine sampling. The
phase variants share the existing bounded atlas/page and parsed-font budgets;
only requested variants are created. This does not add an idle redraw loop.
`GlyphAtlas::debug_glyph` reports the zero-phase mask's whole and fractional
physical size, bitmap dimensions, bearing and atlas allocation.

Masks are grayscale and keep linear horizontal metrics. `GlyphHinting`
fits outlines to pixel rows as Flutter's text is on the platform: FreeType's
light auto-hinting on Linux, Android and the web, the font's own instructions
on Windows, and none on macOS and iOS. `GlyphAtlas::with_hinting` selects
another platform's look, to compare with its screenshots. See
[the font comparison](../../benchmarks/desktop/FONT-RENDERING.md).

Fresh masks are staged atomically with shared atlas admission. Sparse glyph
rectangles share a mapped upload buffer (at most 4 MiB pending), instead of
allocating staging storage for each glyph. The buffer is submitted before a
window draws; failed frames also flush admitted masks so another window can
safely reuse them. Copies include the zero-coverage border and never overwrite
neighboring allocations. CPU staging is released after submission.

Per-pass instance data is packed by vertex stream, preserving its original
within-stream order. At most six nonempty stream writes replace the former
per-batch writes. Draw batches remain in painter order; this is upload batching,
not draw sorting. Each pass reuses the known bytes at its offset in the
same buffer: identical data needs no write, and edits upload one
four-byte-aligned span from the first changed word through the last. Any
unknown tail is included. A replacement buffer starts empty. A single CPU
shadow per stream tracks all passes, not one copy per pass; its allocated
capacity is reported separately. This saves transfer bytes, not CPU packing work.
The `rounded_rects` benchmark compares one recolor with changing all colors.
[Memory evidence](../../benchmarks/desktop/GPU-UPLOADS.md).

Text fallback does not change the atlas topology. Each font-specific logical run carries its own stable `FontId` (font bytes plus OpenType collection face index). The table parser receives that same collection index, so a shaped TTC/OTC face is rasterized as the same face. Mixed-script paragraphs safely share R8 atlas pages: warm Latin masks remain warm while a fallback run uploads only its own glyphs. Glyphs with a color version (`COLR`, `sbix`, `CBDT`) do not enter these alpha pages: they are drawn from RGBA images with their own colors, and only the opacity of the text applies to them.

Glyph page budgets count resident pages separately from stable slot indices.
`WgpuRenderer::set_glyph_page_budget` retires unprotected excess immediately;
frame-protected excess retires after submission, without another text lookup.
Retirement releases shared textures and placement identities, and the host's
eviction-revision maintenance releases stale bindings in idle windows. Vacant
slots retain their generation history, so reuse cannot validate an old placement.
A zero budget starts with no pages and admits no glyph resolves. Submitted work
retains resources through WGPU's lifetime guarantees; font-object budgeting
remains pending.

Normal glyphs use retained 1024×1024 atlas pages. A bitmap allocation occupying
at least one quarter of a normal page receives a dedicated oversize page, so a
display glyph cannot fragment the UI-text pool. `GlyphAtlas::memory` reports
normal/oversize page counts, bytes, content area, and allocated area. Pages are
retained for the renderer lifetime today; an 8 MiB CPU bitmap safety limit and
1024 ppem request limit reject unsupported giant requests instead of silently
downsampling them. GPU page dimensions remain 1024; a future larger-page policy
must query the adapter limit first.

Each allocation has a one-physical-pixel zero-coverage border. The visible
content rectangle excludes that border; its UVs name the texel-edge bounds of
the content rectangle, so a physical-size quad samples its own texel centers
without cropping the first or last coverage texel. The atlas uses linear
minification/magnification filtering and clamp-to-edge addressing. This keeps
grayscale antialiasing smooth at fractional placement while the zero border
prevents adjacent glyph coverage from bleeding. The text pipeline samples that
coverage as `text_alpha × coverage` and uses straight-alpha source-over
blending; coverage is never treated as sRGB color or thresholded.
`coverage_histogram` is available for development checks against accidental
binary masks.

A draw can join a compatible batch among the last four only if it can
cross every intervening draw without affecting painter order. Rectangle,
image and eligible mesh batches track the current row separately from
earlier rows. This lets backgrounds cross icons in disjoint cells of a
partially painted grid. Both bounds include the same fringe checks, and
mixed motion slots, unknown geometry and stencil changes block movement.
Atlas page or rectangular scissor changes split text batches;
there is no one-draw-per-glyph path. Diagnostics expose atlas, cache, pipeline,
and buffer-growth counters.

Raster images stay renderer-neutral until a `PaintCommand::Image` reaches this
crate. The command carries an immutable `ImageHandle`, pixel-space source crop,
logical destination rectangle, and `Linear`/`Nearest` sampling choice. On first
use the renderer keys a retained `Rgba8Unorm` texture cache by `ImageId`,
uploads the asset layer's already-decoded straight-alpha RGBA8 bytes with
`Queue::write_texture`, and retains its view plus lazily created sampler bind
groups. Later frames reuse that texture without decoding or upload. Entries
unused for 600 submitted frames are evicted; all GPU objects remain here.
Uploaded textures are additionally retained in the device-owned shared
image cache (budgeted, LRU-evicted across windows), and each window reports
per-frame use back to it in one batch while dropping locally superseded
entries; idle windows release stale entries through host event-loop
maintenance or on disposal.

Runs of four or more distinct, equal-sized nearest-sampled icons (up to
64 × 64 pixels each) can use one vertical RGBA8 page. The device keeps at
most eight immutable pages of up to 64 images and 1024 rows each, with a
2 MiB ceiling on retained decoded page pixels. Their GPU textures use the
same budget as standalone images. Pages keep weak references to sources;
a new decode cannot overwrite an in-flight row. The shader picks and clamps
the texel in the original image before adding its row offset. Filtered,
tinted, oversized and non-nearest draws keep their original bindings.
Image batches share a texture, sampler and clip without changing painter
order for overlapping draws.
The image shader maps source pixels to normalized UVs and samples a static
unit-quad instance. `Rgba8Unorm` samples stay encoded, matching the non-sRGB
surface format the scene composites in; image fragments
are straight-alpha and use normal source-alpha blending, consistent with text
and solid colors. Logical destinations and clips are transformed/scaled by the
same compositor/DPI path as other paint commands.

Paths use a retained GPU cache owned by this crate. An immutable `PathId`
plus fill rule, or stroke width/cap/join/miter-limit, keys local Lyon
tessellation, which is dropped once uploaded. A cached mesh keeps its path
alive, so building the same geometry again, as a page that returns does,
yields the same `PathId` and finds the mesh. Paths and stencil masks share pages of interleaved vertices;
Canvas triangle lists have their own vertex stride and share the same u32
index pages. A vertex page holds up to 64 KiB, an index page 32 KiB, each
rounded down to a whole stride and capped by the device. Larger legal ranges
get dedicated storage. Local indices stay unchanged: consecutive draws bind
a page once and use the mesh's first index and base vertex, or a vertex
slice on adapters without base-vertex support. Quads and pass boundaries
reset vertex bindings. Draw and clip order do not change.

Translation and paint are per-instance. Meshes age after lowered frames
and submitted layer captures, not slot-only redraws. The cache retires
entries after 600 unused epochs, or at idle trim if not used in the last
epoch. Only a fully submitted encoder set can release ranges:
subsequent writes are ordered after previous readers on the same queue.
Adjacent holes coalesce and empty pages are dropped. `GpuCounters` separates
logical uploads and `path_mesh_bytes` from physical `path_buffer_allocations`,
live `path_buffers` and `path_buffer_bytes`. The `mesh_arena_frames` bench
cycles through 256, 32 and zero new meshes per capture.

Path fill and stroke are implemented through Lyon and the GPU path pipeline;
quadratic and cubic verbs, fill rules, caps, joins, and miter limits are passed
to Lyon. The current edge treatment is Lyon tessellation without MSAA.
For compound paths with many independent contours, a transient bounded
contour index narrows the longest-edge winding probes before tessellation.
Only complete closed contours proven to contribute zero are skipped; the
scalar crossing calculation and resulting mesh remain unchanged. Small,
numerically difficult and heavily overlapping contour sets use the original
linear scan. The index is released after the winding probes, before Lyon
allocates the mesh; it is not cached on the path.

Normalized gradient stops are cached as retained 256-sample `Rgba8Unorm` 1D
lookup textures (implemented as `256×1` textures), keyed by stops identity
plus surface format and evicted after 600 unused submitted frames. The lookup is
premultiplied encoded-sRGB RGB; shaders unpremultiply for Incular's straight-alpha
surface blend. It is shared by analytic RRects and cached path meshes, so a
paint-only gradient change never retessellates geometry. The fixed lookup is a
deterministic resampling policy for arbitrarily many normalized stops; every
input stop contributes to the LUT. Like images, uploaded lookups are
additionally retained in the device-owned shared gradient cache (budgeted,
LRU-evicted across windows, generations distinguishing re-uploads), with the
same per-frame use reporting and idle reclamation.

## Retained layer images

An immutable layer-image recording which paints exactly one opaque
pixel-aligned solid rectangle over every physical source texel can retain
one texel instead of its full raster. Equal colors share a bounded,
format-specific weak cache of up to 64 entries on the renderer; uncommon
colors beyond that bound use an individual one-texel raster. Weak entries
never own a GPU allocation by themselves. The composite still uses the
recording's original dimensions, coordinates, sampling, clip and opacity.
Nonintegral source edges, padding, other paints, slots, nonidentity
transforms, sRGB attachments and unsupported sizes keep the full raster
and its normal validation. Explicit capture/readback always creates the
requested-size owned image. Memory diagnostics count shared texels once;
pressure and idle cleanup release dead recordings. The
`tests/uniform_layer_images.rs` workload compares the retained image with
a forced full raster and measures one, fifty and five hundred recordings.

## Non-rectangular clips

`ClipRect` stays a logical scissor intersection. `ClipRRect` and `ClipPath`
remain in the ordered draw stream as stencil mask push/pop operations. The
retained `Depth24PlusStencil8` target is cleared to zero per frame and is
recreated only for a physical surface resize. A non-rectangular push draws its
mask where the current stencil value equals depth `d`, incrementing coverage to
`d + 1`; content compares equal to its active depth; the same retained mask is
drawn with decrement on pop. This makes nested rounded/path clips an exact
intersection while restoring sibling and post-clip visibility. Clip masks also
honor the current rectangular scissor. RRects use the analytic normalized-radius
shader; paths reuse their existing fill-rule Lyon/GPU mesh cache.

## Retained offscreen group opacity

`PaintCommand::PushOpacity`/`PopOpacity` is lowered as an ordered isolation
boundary, not as per-descendant alpha. Normally, for a partial alpha the child commands
are rendered in painter order into a transparent target, then a dedicated
compositor quad samples that target and applies the group alpha exactly once.
Alpha `0` and `1` use visual fast paths; layout, hit testing, focus, and
semantics remain independent of opacity.

For Flutter byte opacity on RGBA8/BGRA8 UNORM, wgpu can restore an exact
source without rendering it first. A top-level group of 2–32 disjoint,
opaque, pixel-aligned solid rectangles becomes one instanced draw. Each
instance supplies RGB24 to the existing integer opacity restore against one
clipped snapshot of the destination. There is no source allocation or pass.
Touching hard edges are allowed; transparent gaps leave the destination
unchanged. `GpuCounters::opacity_disjoint_rect_folds` counts these draws.

The bounded proof inspects up to 96 commands including expanded pictures,
at most eight nested translations, at scales 1×, 2× or 4×. It requires
in-bounds device geometry, no cropping, and at most a hard parent scissor.
Overlap, fractional edges, rounded shapes, non-translation transforms, slots,
nested groups and effects keep the existing paths. Floating-point opacity,
sRGB targets and D3D11 do not use this byte-restore optimization. An already
cached isolated group may also avoid rerendering; the optimization does not
remove the destination copy or imply a universal frame-time improvement.

The offscreen color target uses the configured surface format so all existing
rectangle, text, image, gradient, path, and stencil pipelines remain compatible.
Primitive shaders write straight source colors with ordinary source-over
blending; consequently the transparent target stores premultiplied composited
RGB plus alpha. The compositor multiplies both sampled RGB and alpha by the
group alpha and uses premultiplied source-over blending. This avoids applying
alpha twice and keeps antialiased text, transparent images, and gradient edges
free of dark fringes.

Targets are tight conservative physical bounds: logical bounds are converted
with outward floor/ceil rounding and retain their logical origin for the final
quad. Internal `ClipRect` scissor coordinates are translated into the target;
`ClipRRect` and `ClipPath` use a target-local `Depth24PlusStencil8` attachment.
Ancestor clips are carried on the final quad instead of being baked into the
cached pixels, so clip-inside and clip-outside opacity have distinct, correct
semantics. Nested opacity groups render their inner target before the outer
target, with separate passes that never sample an active attachment.

Persistent entries are keyed by stable opacity layer, subtree content
generation, physical width/height, exact scale factor, target format, and
device generation. Alpha and ancestor translation are composite-only and reuse
the entry. A 64 MiB byte budget uses
least-recently-used eviction; a bounded 16 MiB exact-size target pool keys
physical width/height, color format, and stencil requirement while recycling
detached color/stencil attachments for future effects. Surface resize alone
does not invalidate an entry when its physical bounds remain unchanged, while
device recreation is represented by a new device generation. `GpuCounters`
reports cache hits/misses, rerenders, target creation/reuse/eviction, cached
bytes and peak bytes, render passes, composite draws, fast paths, and maximum
nested depth.

## Slot tables and GPU-driven animation

Draws inside a scene slot (`PaintCommand::PushSlot`) carry a table
index. Translation and opacity use offsets from the last lowering.
General affine motion uses an absolute device matrix per distinct draw
coordinate system within the slot. CPU composition in f64 followed by a
single conversion to device f32 avoids rounding the world origin before
combining it with the recorded geometry. The vertex stage uses the new
axes for position, edge coverage, inverse gradient coordinates, image
sampling and glyph placement. Only changed entries are written. Changed
matrices do not reorder across intervening batches, since a downscale
can close even a large gap between antialiased edges.

The scene admits 255 independently moving layers. The first 256 entries
(including identity) occupy a 16 KiB uniform at group 1 binding 13. Extra
local coordinate systems share an on-demand integer texture at binding
12 (four exact texels per entry; up to 65,536 total entries including
identity). Memory pressure drops that page and invalidates the aliases.
Direct3D 11 instead rewrites its 64 KiB constant buffer at b13 as a unit,
with space for 1,024 entries. Excess draws bake; their slot cannot replay a
changed placement.

A fresh lowering is required for internal clips and isolated or
destination-reading effects, filtered and mip-selected images, a change
of glyph snapping or exact ramp sampling, path detail-level transitions,
device-scanned convex polygons, device-dependent stroke fringes, and
matrices whose physical determinant is non-finite or at most 1e-12 in
magnitude. Pixel-snapped glyphs in translation-only slots keep their
whole-horizontal-pixel fast path. Opacity group composites only fade.

A translation slot's content is recorded half a clip past its clip, so most
of it lies outside the clip at any moment. Every instance drawn still runs
the vertex shader, which costs a small GPU as much as drawing it: a Radeon
610M pays about 250 ns per glyph instance, seen or not. Each frame therefore
trims a glyph or rectangle batch to the instances between the first and the
last that the table places within the batch's scissor
(`GpuCounters::slot_instances_skipped` counts the rest). Instances follow
the content's layout, so the trimmed ends are nearly everything outside the
clip, and finding them tests only the instances skipped. During animation
replay, a translation can skip instances whose entire motion stays outside
the scissor. The renderer caches the resulting range for each retained
batch until its scissor, slot revision or recording changes. Affine motion
and cubic curves that may overshoot keep the full draw.

On adapters with native multi-draw and nonzero indirect first instances,
large sparse pixel-snapped text runs can also skip **interior** holes.
Eight samples select batches of at least 1,024 glyphs with at least four
sampled quads outside the scissor. A compute workgroup per 128 glyphs
reads the packed vertex stream and static slot offsets, preserves paint
order using a bitmask prefix count, and writes a compacted block plus
its indirect draw arguments. The existing atlas, scissor, stencil, clear
and text pipelines consume those blocks in order without CPU readback.
The first eligible pass per submission uses up to 512 blocks (3 MiB of
instance scratch plus 24 KiB of commands and parameters). These buffers
are reused and released on idle or memory pressure. Dense, affine,
animated, overflow-slot and over-budget batches retain the direct path.
`GpuCounters::glyph_compaction_dispatches` counts compute passes and
`glyph_indirect_commands` counts all generated blocks, including those
with no visible glyphs. Neither counter claims hardware timing savings.

A slot animation (`incular_rendering::SlotAnimation`) is written once: both
ends, start, duration and curve. Each frame then only writes the frame time,
and the vertex shader evaluates Flutter's linear or cubic `Curve.transform`.
A frame of a running animation is never reported `Unchanged`. Images
rendered apart from the window (`capture_layer_image`) bake slots where they
are at that moment. `GpuCounters::slot_table_frames` counts frames drawn
from kept batches; `slot_table_upload_bytes` counts table bytes written.

## Kept picture batches

A scene that changed anywhere is lowered again, but most of its shared
pictures are unchanged. The renderer keeps the batches of each picture that
holds text and draws only rectangles, solid rounded rectangles, borders, text
and unfiltered images under transforms and rectangular clips. They are keyed
by the recording, its transform, clip, scale, target size, slot and enclosing
opacity. A picture drawn again under the same key is appended from those
batches, through the same batching rules as a fresh lowering, after checking
that the atlas pages its glyphs sit on still hold them. Kept pictures that no
frame drew for 64 lowered frames are dropped, and an idle trim keeps only
those the last frame drew. `GpuCounters::pictures_reused` counts reuses.

## Gaussian blur and drop shadows

Effect lowering keeps two retained stages: an isolated source texture keyed by
subtree generation, source dimensions, scale, format, and device generation;
and a filtered-result texture keyed by that source generation, physical X/Y
sigma, expanded dimensions, scale, and device generation. A sigma update thus
reuses the source but reruns only the filter passes. Translation, shadow offset,
and shadow color remain outside the expensive source/blur keys. Zero sigma
bypasses filter allocation and passes.

The blur is a separable GPU Gaussian over premultiplied source pixels. CPU
coefficients use `exp(-x²/(2σ²))`, a normalized symmetric `ceil(3σ)` support,
and a quantized physical-sigma kernel cache; one stable pipeline family receives
the weights through a uniform buffer. Adjacent taps are merged into one
bilinear fetch (Impeller's `LerpHackKernelSamples`), so a pass fetches about
half the kernel and loops only to the kernel's radius. The shader explicitly
treats samples outside the source as transparent, so clamp-to-edge filtering
cannot smear an opaque edge; a pair straddling the edge fetches only its inside
tap.

Every Gaussian blur, including box shadows and `ImageFiltered`, picks its
scale as Impeller's `CalculateScale` does: up to 4 physical pixels of sigma it
blurs at full resolution; above, at the power of two nearest `4 / σ` (at most
1/16, with Impeller's 1/8 extension), so the passes run at an effective sigma
near 4. A downsampled blur box-averages the input in 2×2 bilinear taps, blurs
horizontally and vertically at low resolution and upsamples bilinearly into the
result. The pixel harness keeps box shadows within its previous error against
Flutter's Skia references at every ratio, so they share this rule instead of a
full-resolution threshold. Each blur records all its passes into one encoder:
pass parameters live in a small uniform ring bound with dynamic offsets, and
the blur is one queue submission.

A backdrop blur produces only the target pixels its parent clip can show (the
clip's conservative rectangle, or the whole target without one, Flutter's
coverage hint) and copies only those grown by the kernel's reach from the
target, so a small clipped glass button blurs a texture about its own size.
Stages sharing a `BackdropKey` share one capture covering all of them. The
capture and the blur go out in one submission. `GpuCounters` reports
`backdrop_capture_texels`, `blur_output_texels` and `effect_pass_submissions`.

Local edits can also patch the inside of a retained Gaussian or pointwise
color-filter result. The renderer compares ordered draw stamps with the input
of the last filtered texture, unions old and new device bounds and expands
them for convolution, downsampling and interpolation. Scissors restrict work
without shifting UVs. The ordered capture or foreground source is still
produced normally; only the filter passes are incremental. Shared captures
use the original producer's point in paint order, not the reader's.

This path covers axis-aligned full- and reduced-resolution Gaussian jobs
with a local footprint, including clipped backdrop panels. Repeated or
nonlocal sampling, directional and bounded kernels, compound backdrop
chains, incompatible inputs and histories above 4,096 draws fall back to a
full filter on a miss. History ages out with its textures. Compare
`partial_effect_updates`, `blur_horizontal_texels`, `blur_vertical_texels`,
`blur_output_texels` and `color_filter_texels` against a cold render to see
the change in raster work; these are not elapsed GPU times.

`DropShadow` uses the same isolated source and blurred result, reads only its
alpha, then colorizes at composite time with
`a = color.a * mask` and `rgb_premultiplied = color.rgb * a`. The shadow quad is
offset and drawn before the normal source quad, so changing offset or color
does not rerun the blur. Internal clips are already present in the source
texture; ancestor clips are applied to each final quad. Nested effects retain
their ordered boundaries rather than algebraically flattening them.

For one solid rectangle or rounded rectangle, changing only the source RGB
still repaints the face but reuses its blurred coverage. The key compares
shape, radii, alpha, translation and source placement exactly, alongside
the usual kernel, scale and device checks. Internal clips, multiple paints,
non-translation transforms and other complex sources retain the ordinary
source-generation check.

Because the composite reads only alpha, a shadow's blur runs on
single-channel `R8Unorm` targets. The pass that reads the colour source writes
its alpha into red, and every later pass blurs that one channel through
`R8Unorm` variants of the blur and resample pipelines. The retained result
and every temporary take a quarter of the bytes and bandwidth of an RGBA blur
while every pixel stays the same (all blur intermediates were already eight
bits per channel). The shadow's composite instance marks such a result
(`options.z = 1`), and the composite shader reads coverage from red. An
unblurred shadow still composites its colour source directly.

Effect targets use the existing exact-size target pool. Source and filtered
entries participate in the same 64 MiB retained offscreen budget, while pooled
temporary attachments remain capped at 16 MiB. LRU budget eviction drops only
GPU results; a later frame lazily rerenders the source or filter. Effect-specific
counters expose source hits/misses/rerenders, blur passes and kernel reuse,
large-blur resampling, shadow composites, pool activity, evictions, and cached
bytes/peaks.

`WgpuRenderer::effect_debug_tree` prints one text-only line per effect with
sigma/offset, source and mask cache state, and physical bounds; it is safe to
surface in diagnostics because it never exposes a GPU pointer.

## Color matrices and effect-chain caching

Color-matrix stages use one stable fullscreen GPU pipeline. The source texture
is sampled as premultiplied RGBA, unpremultiplied only when alpha is above an
epsilon, evaluated with the retained 4×5 matrix in straight RGBA, clamped to
finite normalized values, and premultiplied for the destination. The CPU and
GPU use the same row-major matrix layout and affine bias. Adjacent matrix
stages can be fused by `EffectChain`; a matrix on either side of a blur remains
an explicit pass. `GpuCounters` reports stage hits/misses/rerenders, matrix
passes, fusions, and retained effect bytes.

Source entries are keyed by subtree generation and physical source geometry.
Filtered entries additionally key the input generation, matrix (or sigma),
scale, format, and device generation. Thus a matrix-only change reruns the
matrix stage but not the source; changing a blur reruns the blur and every
downstream stage; ancestor translation changes only the composite quad.

## Blend modes and destination promotion

Porter–Duff `SrcOver`, `Src`, `DstOver`, `SrcIn`, `DstIn`, `SrcOut`, `DstOut`,
`SrcAtop`, `DstAtop`, `Xor`, and `Plus` use fixed-function premultiplied
attachment blending. `Multiply`, `Screen`, `Overlay`, `Darken`, `Lighten`,
`ColorDodge`, `ColorBurn`, `HardLight`, `SoftLight`, `Difference`, and
`Exclusion` use the alpha-aware artistic equation and a destination-sampling
shader. The shader samples straight RGB only for the blend function and writes
premultiplied output, matching `incular_painting::blend_premultiplied`.

The presentation surface is never sampled while it is being rendered. When an
artistic blend appears, the affected scene/composition scope is promoted to two
sampleable ping-pong targets (sparse scenes use tight physical bounds rather
than the complete window). Painter-ordered segments render into the current
target; before a destination read, the current color is copied to the
alternate target, and the blend pass samples current while writing alternate.
Nested source scopes use the same graph and copy their final target into the
retained source texture. `full_frame_intermediate_passes` stays zero for an
ordinary SrcOver-only frame; target creation/reuse and destination-read draws
are exposed in the blend counters.

Clips and stencil masks are replayed per segment, so a promotion does not
change clip or painter-order semantics. Intermediate color targets include
copy usages for the explicit ping-pong copies; their live and peak bytes are
reported separately from the source/effect cache budget. `effect_debug_tree`
reports matrix stage warmth and whether each blend uses the fixed-function or
destination-read path.
## Native window ownership

Renderer constructors accept `WindowSurfaceTarget::new(Arc::clone(&window))`
instead of detached `RawWindowHandles`. The target owns the window and its
display-handle provider. WGPU's safe surface API retains that owner, and the
renderer keeps a target for recreating lost surfaces. Ownership also covers
pending asynchronous initialization; cancelling initialization releases its
references. Native surface creation must still run on the platform's required
thread (the main thread for Metal).

`SharedGpuContext::new` needs the target only during adapter selection; the
shared GPU context does not keep the first window alive afterward. Each
renderer owns its own target. Unsupported surface configuration returns
`RendererError::SurfaceConfigurationUnsupported` instead of panicking.

Built-in WGSL shaders are parsed at build time and embedded as Naga modules. Runtime validation and native backend compilation remain enabled. This workspace also patches WGPU 30 internal validation shaders to avoid shipping its source parser; see [shader precompilation](../../benchmarks/desktop/SHADER-PRECOMPILATION.md) for maintenance and downstream packaging requirements.

## Device cache envelope

`SharedGpuContext::set_cache_budget(bytes, renderers)` changes one budget
(default 512 MiB) across all live windows, including idle ones. Pass all
renderers with exclusive access as for a pressure trim; a missing, foreign
or busy view returns false without changing the budget. Inspect
`SharedGpuContext::cache_usage()` and `WgpuRenderer::view_cache_usage()`.
Values describe nominal cache ownership after submission, **not** resident
VRAM, heap usage, or a bound on the work needed to render one frame.

* Half is shared: image backing once per device, gradient LUTs, whole
  glyph pages, and decoded icon staging. Family-specific limits still
  apply. Oversized images can render without shared admission.
* Half covers view-owned image mipmaps and bypasses, CPU and GPU path
  storage, instance staging/shadows, retained picture batches, layer
  rasters and effects, offscreen stencils, backdrop and recycled targets.
  An idle view keeps its previous charge until it settles, trims or drops.
  Other views cannot spend those same bytes. First reclaim outliers and
  cold resources, then disposable retained work if still over the grant.
* Reuse is sampled every 32 lowered frames or independent captures, with
  at most a 2:1 weight ratio among windows. A warning empties optional
  caches, then permits 25% of the configured limit. Another quarter
  returns every 128 frames of work. No recovery timer runs while idle.

The budget excludes active surfaces and their presentation attachments,
pipeline and command state, driver overhead, live application pixels and
owned readbacks. A zero grant still allows drawing; glyph pages can exceed
their grant while recording. Submitted references and stale local bindings
can outlive shared admission until completion or generation reclamation.

### Experimental tile rasterization

Set `INCULAR_EXPERIMENTAL_TILE_RASTER=1` before creating the renderer, or
call `WgpuRenderer::set_experimental_tile_raster(true)` on a native wgpu
renderer, to try alternate coverage for hard-edge paths. It is off by
default. A useful workload is a single `Canvas::draw_path` containing many
pixel-aligned contours, such as a barcode or a rectilinear diagram, with
`Paint::anti_alias(false)` and an opaque solid fill.

The CPU bins directed vertical edges and supplies each 8×8 tile's initial
row windings. A compute workgroup tests only its local edges and writes
binary coverage under the nonzero or even-odd rule. A nearest-sampled
composite colors that mask in painter order. Recoloring reuses the mask.
A window retains at most 16 masks (4 MiB of nominal texels); idle trimming
and memory pressure release them. Compare `GpuCounters::tile_raster_dispatches`,
`tile_raster_workgroups`, `tile_raster_upload_bytes` and `tile_raster_hits`
with the path tessellation and upload counters. This trades CPU mesh work
for binning, an additional compute pass and mask storage; it is not a
general speedup.

For sparse rectilinear contours, the same switch first tries a bounded
CPU sweep of signed vertical-edge events. It merges identical adjacent
horizontal winding runs into disjoint pixel rectangles and draws them
through the existing hard-rectangle stream. This needs neither a GPU mask
nor a tessellated mesh. It is admitted only for a sparse, bounded result
(at most 512 spans, at most a quarter of the bounding pixels covered, and
a small instance stream), an ordinary hard scissor and exact integral
device edges. The sweep retains no resource cache; ordinary dense tile
masks and the mesh fallback remain available. See
`tests/gradient_path_cost.rs` for a small island/comb workload and
pixel-exact comparison against the unchanged mesh renderer, including
winding rules, reflection, DPI and clip-left carry.

Dense or complex span rejections keep the previous tile-mask selection;
small or over-budget tile shapes, nonintegral vertices, non-axis-aligned
transforms, active transform slots, soft clips, gradients, curves, strokes
and antialiased paths keep the existing fallback. Browsers, the native
D3D11 backend and devices without the required compute or texture support
also use the existing renderer.

### Native animation on Windows DX12

`WindowSurfaceTarget::with_native_animation()` opts an owned, paint-only
transparent surface into DirectComposition. The renderer still uses wgpu:
it renders the immutable source once to a detached DX12 swapchain and
commits that visual with X/Y offset curves or an isolated opacity effect.
The normal visual remains available for the exact portable endpoint, a
replacement or a readback. The renderer publishes the new root only after
painting it; setup or animation rejection falls back to regular rendering.
`WgpuRenderer::native_animation_delegated()` reports ownership of the last
presentation, not a measurement of display refreshes.

Start the shared device with the opted-in transparent window: this probes
wgpu's Visual rather than HWND-only swapchain (explicit environment
overrides are honored). Sharing a device created with opaque-only HWND
presentation cannot grant it transparency. As usual an unavailable strict
transparency contract is an initialization error. No backend is switched
mid-frame. See the incular-host README for the public host entry and
Windows smoke test.

Eligible scenes are published, single-root linear translation or opacity
slots with at least 80 ms of animation left, transparent clear, premultiplied
8-bit non-sRGB surface and at most 4,194,304 pixels. The source may contain
rectangles, rounded rectangles and immutable images. The source and its
linear sweep must fit the client area, with a guard texel for translation.
Mutable layer images, clipping, nested slots or effects, sibling content,
non-translation transforms, text, nonlinear easing and capture requests
use ordinary wgpu. The visual uses one additional flip chain (nominally
two 4-byte images per pixel, reported by memory_usage); a replacement can
briefly overlap the old chain. Prefer the regular path for rapidly replaced
content, interactive or semantics-bearing scenes, and pixel-exact work.

Fractional translation resamples a raster rather than re-rasterizing geometry;
native opacity precision and desktop color processing can also affect edge
pixels. The clock shares the original slot start and end, including delay and
late submissions. Captures always evaluate a fresh portable slot sample and
do not promise to reproduce interpolation in a desktop screenshot.

### Experimental scroll-pixel reuse

Set `INCULAR_EXPERIMENTAL_SCROLL_REUSE=1` before starting an app, or use the
low-level renderer opt-in:

```rust,ignore
let supported = renderer.set_experimental_scroll_reuse(true);
// A false result means the normal full-redraw path remains active.
```

The default is full redraw. This first experiment only enables native
Vulkan with an RGBA8/BGRA8 UNORM surface that supports both texture copy
directions and does not require a separate straight-alpha presentation pass.
Other backends (including WebGL, WebGPU and native D3D11) use full redraw.

It can reuse previous viewport pixels only for an unchanged retained
recording/lowering and exactly one static translation slot, a hard,
pixel-aligned viewport clip, integral device movement and solid
pixel-aligned square fills or snapped glyphs with opaque ink. Fixed
rectangles must precede the moving content and either miss the viewport
or uniformly cover it with an opaque color. The rest of the window
continues to redraw. Fractional motion/edges, rotated/scaled placement,
nested clips, opacity groups, nonuniform static content, overlays,
images, destination reads, effects, and running animations use the
ordinary renderer. Changed content, scene/texture generation, resized or
lost surfaces, origin changes and trim/pressure discard prior validity.

An eligible frame clears the new target and redraws the newly exposed
strip(s); it copies the overlap from a distinct history texture, then
copies the fully initialized viewport back into that texture. The second
strip of diagonal movement needs an extra load pass. The history is
bounded to 8 MiB of nominal RGBA texels and is released on idle trim or
memory pressure, on disabling the experiment, and after failed/skipped
frames. No assumption is made about persistence of swapchain contents.
Capture reads the completed frame after the copies.

Compare `GpuCounters::scroll_reused_frames`, `scroll_reused_pixels`,
`scroll_redrawn_pixels`, `scroll_copy_bytes`, `scroll_extra_passes` and
`slot_instances_skipped`; the pixel counters describe the viewport's
regions, not actual fragment shader invocation counts. The memory report
lists the history texture separately. This trades texture copy bandwidth
and retained memory against drawing the overlap again, and is not a
general speedup or a hardware latency promise.

The focused renderer fixture is `incular_wgpu::scroll_reuse` in the shared
test binary:

```sh
cargo test --locked -j1 -p incular-tests --features vulkan --test suite -- incular_wgpu::scroll_reuse --test-threads=1
# Optional paired warmed list numbers, not a correctness threshold:
cargo test --locked -j1 -p incular-tests --features vulkan --test suite -- incular_wgpu::scroll_reuse::warmed_list_scroll_cost --ignored --nocapture --test-threads=1
```
