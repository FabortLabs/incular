# FadeInImage timing, paint order and retained playback

In the default sequential transition, the resident placeholder stays
opaque while the target is loading. After the first target frame,
the placeholder fades out before the target fades in. Mounted tests
sample both 50ms linear phases every 10ms. They check resource
identity, before/after paint order and the group's applied opacity,
not only the declared durations.

A zero-duration fade-out hides the placeholder immediately when the
target loads. A zero-duration fade-in places an opaque target below
the fading placeholder instead of withholding it until the end.
With both durations zero, only the target remains. A synchronously
cached target also skips the transition. A zero-sized host lays out
without emitting image paint.

In `FadeInOver`, the placeholder paints **under** the target at full
opacity and the target animates across its fade-in interval without
any added fade-out duration. The exact endpoint is fully opaque; after
the animation settles, the placeholder leaves the tree. Zero-time and
synchronously cached targets both appear outright. Changing modes while
the target is pending retains the placeholder. The debug constructor
equivalent rejects explicit fade-out time or curve in overlap mode.

## Gapless provider changes

The target and placeholder retain their last decoded image separately
across provider replacement. An initially cached or asynchronous target
remains opaque until a new provider supplies a frame. Replacing a
pending placeholder keeps its mounted state and draws its old decoded
pixels until the replacement is ready. These are actual provider
streams and retained paint commands.

The upstream filter-quality cases ran but are not credited as matches.
The placeholder uses the target's requested quality unless overridden;
native raw image paints still map the medium/high settings to the same
bilinear sampling mode. Memory/network convenience constructors and
isolated semantics cases are separate.

## Verification

The active sequential run finishes on its original timeline if both
duration settings change midway. Removing the mounted fade midway
leaves no image paint on subsequent frames. The mandatory Mesa Vulkan
readback also exercises opaque blue, half red over blue with alpha 255,
and opaque red at the exact final-time frame.

Twenty-one unchanged upstream registrations matched. Seventeen focused
native widget tests, the existing tint control, and the wgpu readback passed.

## Semantics and paint options

The mounted accessibility tree exposes exactly one image and retains
its identity from loading through completion. The target's accessible
label also describes the placeholder; if no label is supplied it
stays empty. A supplied label gives the fade its own semantics boundary.
Exclusion omits the image from accessibility without removing paint.

The placeholder inherits the target's cover fit unless explicitly
overridden. Actual display-list source rectangles distinguish a
centered cover crop from stretching the whole source with fill. The
target keeps its own cover fit, color, and blend even when the
placeholder has different values. Seven additional pinned registrations
and all 21 focused native widget tests passed.

## Memory/network and asset/network constructors

Eight additional originals passed on pinned Flutter. Native construction
uses the same provider path as Image, and the paired fixtures hold a
queued network completion while decoding an actual 50×50 placeholder.
They then allow only the test transport to return the target image;
no external request is made.

- :452: placeholder requests 20×30 physical pixels and the target
  independently requests 40×50. Each real decoded texture is observed
  as that image becomes visible, while presentation remains 75×60.
- :502: missing cache dimensions leave both real source decodes at
  50×50 even with logical cache sizing enabled. Different retained
  image identities distinguish the final target from the placeholder.
- :545 and :568: both constructors use the same logical-size flag for
  both providers. At DPR 2 the requested placeholder and target decode
  sizes double without changing the destination. The asset path uses
  its mounted bundle; the memory path decodes the supplied bytes.
- :1090, :1102, :1114, :1126: both convenience paths reject explicit
  fade-out time or curve in FadeInOver without resolving a provider.
  Rust's builder applies the diagnostic when converted into a widget.

A supplemental test also rechecks the unhandled target-error path.
In debug, pinned Flutter reports the provider error and renders its
diagnostic Placeholder instead of the fade branch on the next frame.
The Rust regression now checks the same actual diagnostic paint. The
previous test expected the release behavior even in debug.

Twenty-nine focused native fade and image-constructor checks passed.
