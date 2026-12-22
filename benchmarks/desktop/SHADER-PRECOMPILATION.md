# Build-time shader parsing

The linker map identified approximately 1.17 MB of Naga machine code, 1.04 MB of WGPU core and 0.85 MB of WGPU HAL. These are approximate adjacent-symbol sizes after ThinLTO, not exact removable bytes; Naga includes required validation and multiple native code generators.

The original 12 rendering shaders and AMD presentation bootstrap are ordinary WGSL files under `crates/incular-wgpu/src/shaders`. The build script parses and validates them and serializes complete Naga modules. The renderer decodes modules instead of parsing source, then WGPU performs normal device validation and backend compilation. This preserves rectangles, text, images, paths, clipping, blending, blur and other existing effects. No new effects are claimed.

WGPU 30 also parses internal validation shaders at runtime, forcing the WGSL frontend on regardless of the application's input. Vendored WGPU/WGPU-core patches move those shaders through the same build-time parsing approach. Indirect draw and dispatch validation remain active, including device-specific workgroup bounds. Timestamp normalization remains available. The public WGSL feature can still enable arbitrary runtime source shaders for consumers that need it.

See [the dependency patch and maintenance requirements](../../vendor/wgpu/INCULAR-PATCH.md). This approach adds a dependency-maintenance obligation. It does not disable shader validation, remove native backends, strip application controls, reduce supported image formats or remove localization/accessibility.

The original validation used source-versus-embedded-module equivalence for all 13 renderer shaders; DX12, Vulkan and OpenGL shader module validation; indirect GPU dispatch with valid and oversized workgroup counts; timestamp readback when supported; native effect recovery, image tint, two-window resources and resize; and five pixel-identical application captures. No full workspace test suite is rerun for this change. Cross-platform execution on macOS/Linux is not covered by the Windows hardware runs.

[Latest bundle manifest](results/bundle-dist/bundle-manifest.json), [pixel identity](results/bundle-dist/pixel-identity.json), [code attribution](results/bundle-dist/code-attribution.json).

The Vulkan test on this AMD host returns zero timestamp values, including an unpatched upstream WGPU-core 30.0.1 comparison. Zero is recorded as a timing limitation, not a successful nonzero timing measurement. DX12 returns nonzero timestamps. Shader module validation and indirect-dispatch output checks pass independently.

## Compressed fallback modules

The current desktop shader build emits 25 independently compressed Naga modules.
For the native desktop layouts, their serialized payload falls from 508,867 to
308,548 bytes, a 200,319-byte reduction including the length headers. All 25
inflated files matched the previous producer's bytes, including the image-table
and compute modules. The largest module uses 42,535 bytes of temporary
decompression space. The renderer releases that scratch after decoding into
Naga IR; precompiled Metal and DXIL hits do not inflate the fallback.

The two shader regression tests validated all 25 WGPU modules on software
Vulkan (llvmpipe). Payload sizes are not final executable or bundle sizes.

## Shared native stages

Native pipelines still match their original resources and entry points. The
build only shares artifacts whose emitted MSL or HLSL, entry point, and compiler
profile match. On the desktop source generation pass, there were 50 stage
references: 42 distinct Metal sources by stage and 44 distinct DX12 sources by
stage. Compiler stand-ins verified every DX12 and Metal pipeline linked to a stage
generated from its exact emitted source. These
are build-output counts, not measurements of signed packages, final linked
executables, Xcode/DXC compile latency, or native GPU execution.

## Default Windows D3D11 fallback

The D3D11-only backend embeds what the build host could prepare. With FXC (a
Windows host), that is each entry point's bytecode, compressed on its own and
inflated when a pipeline is created; the HLSL and the runtime compiler are
left out, so the app does not load `d3dcompiler_47.dll`. From any other host,
it is the compressed Shader Model 5 HLSL, compiled with FXC on first use.

The 41 stages take 88,581 bytes instead of 386,796, and dropping the unused
HLSL saves another 91,671.

For the Windows x64 target's D3D11 shader layout, the generator emits 19 HLSL
payloads. Comparing independent baseline and candidate generators, all 19
decoded files matched the baseline exactly. Embedded source payload bytes
fell from 385,879 to 91,671 including length headers (294,208 fewer). The
largest transient buffer is 67,184 bytes, released after the fallback call.
These are shader payload counts, not signed or installed Windows executable
sizes. The original DXBC compiler flags and shader entry points are unchanged.

## Shared dictionary experiment

The portable Naga container uses a small shared, immutable dictionary taken
from the assembled composite shader. Each module is a separate stream.
When the shared set is smaller, individual streams use the dictionary only
where they beat independent compression. Decoding validates the format,
length, full input consumption and checksum. History is capped at 32 KiB
and each module at 1 MiB. Only the active module's scratch is allocated;
neither the source buffer nor a decompressed dictionary is retained on the heap.
Native precompiled shader artifacts and the D3D11 HLSL fallback are unchanged.

On native desktop layouts, all 25 generated modules still round-trip exactly.
Their combined embedded payload including the dictionary and format headers
falls from 308,548 to 206,777 bytes. This is independent of how the linker
lays out the executable or how a download archive compresses it. For example,
a previous paired Linux distribution had 224,640 fewer linked bytes yet
66,276 more gzip bytes; masking only the 24 linked shader payloads in both
files reversed the gzip delta to −12,538 bytes. Test installed sizes and
download archives separately.

## Keep shared shader functions within reach

The 32 KiB DEFLATE window must hold both the history and the part of the
current shader already decoded. The generator now takes at most the first
24 KiB of the composite module as its history. That leaves 8 KiB of room
for differing shader preambles. The runtime decoder, format, checksums and
independent-stream fallback are unchanged.

| Embedded portable IR including history | Before | After |
| --- | ---: | ---: |
| Desktop, 25 modules | 206,777 B | 167,851 B |
| Web, 25 modules | 213,862 B | 167,905 B |
| D3D11 layout, 21 modules | 95,059 B | 95,059 B |

Against #116, all 121 decoded modules across Linux, DX12, Metal, Web and
D3D11 layouts matched byte-for-byte. The generated HLSL, MSL and D3D11
fallbacks matched, too. These are generation checks, not native runs on
other platforms. The focused `incular_wgpu::built_in_shaders` tests
checked the portable modules against their sources on Linux with software
Vulkan. The new size guard counts the history once and includes both image
tables and the two compute shaders.

The largest desktop decode buffer (history plus output) fell from
71,194 to 67,111 bytes. The decoder alone took 2.086 → 1.743 ms to inflate
all 25 streams once, and 386 → 337 µs for just rectangle, text, rounded
rectangle, image and composite. The prefix is not better for every stream:
rectangle, text and composite individually took about 6, 8 and 8 µs more,
respectively. These are median-of-three timings, each from 160 alternating
pairs after 10 warmups, using the production inflater on cached inputs.
Pipeline creation incurs this cost on demand, not on every draw. These
numbers do not measure app startup or frame rate.

Paired Linux x86-64 Issue Tracker builds (Rust 1.100.1, locked `dist`,
no defaults, `desktop,controls`, no probes or RELR), packaged using the
[normalized tar method](BUNDLE-SIZE.md#optional-linux-x86-64-download-archive):

| Shipping bytes | #116 | Prefix |
| --- | ---: | ---: |
| 24 linked modules plus dictionary | 206,646 | 167,705 |
| Stripped executable | 22,786,360 | 22,747,320 |
| tar.gz | 11,257,890 | 11,219,355 |
| x86-filtered tar.xz | 8,343,024 | 8,306,752 |

The bootstrap shader is absent from both executables. Both archives for
each build extracted to the original executable byte-for-byte.
