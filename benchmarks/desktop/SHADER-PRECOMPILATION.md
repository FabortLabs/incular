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

The D3D11-only backend now looks up precompiled FXC bytecode in each shader's
small entry-point and profile table. A hit never reads or decompresses the
fallback. When the Windows target was built on a non-Windows host, the table
is empty and the original Shader Model 5 HLSL is inflated on demand before
calling FXC. The same fallback also handles a missing stage on a native build.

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
