# Custom shader warm-up on wgpu

The unchanged pinned `painting/shader_warm_up_test.dart:11 ShaderWarmUp`
registration passed. Native renderer initialization runs its configured
asynchronous recorder once, yields and resumes, then submits the real
offscreen scene and invokes the requested capture exactly once. The
captured 100 × 100 RGBA8 image has the exact rectangle color at an inside
pixel and a different value outside the rectangle, so callback execution
alone cannot pass.

Incular uses its wgpu pipelines and queue, not Flutter's Skia/Impeller
implementation. The focused comparison used this cloud computer's
software Vulkan adapter with the real wgpu compositor. It did not open
a native application window or measure cold-start time on a physical GPU.
The normal native-window constructor also accepts the same warm-up
configuration. Without a capture hook, rendering stays offscreen and
no CPU readback is requested.

Authored controls verify fractional sizes round up, invalid dimensions
are rejected before any user callback, and the existing partition
compositor readback still passes. Native target:
`cargo test --locked --offline -j1 -p incular-wgpu --test flutter350_shader_warm_up --test flutter350_overlay_partition_readback -- --test-threads=1`.

## No automatic warm-up

Pinned `painting/binding_test.dart:46` passed unchanged. An ordinary
headless WGPU renderer starts without presenting a frame, drawing,
running offscreen passes, or compiling a counted render pipeline.
Requesting the optional warm-up on that same renderer compiles the
rectangle pipeline and reads back (245, 101, 23, 255) inside the
rectangle and transparent black outside. No window frame is presented.
The test used real software WGPU GL, and the existing async recorder
and independent overlay readback also passed. This compares the default
absence of optional warm-up work, not a process-global Flutter hook or
the cost of device setup.
