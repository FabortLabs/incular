# incular-host

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Shell-independent window presentation, retry pacing and GPU diagnostics shared by every host shell. |
| API class | backend; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Used by the Winit shell (desktop, web) and the mobile embedder shell. |

Host core for Incular. A `HostSurface` owns one window's WGPU renderer, the
metrics its content was laid out for, and the `PresentationRetry` pacing for
skipped frames. `HostSurface::present` renders a display list and settles
presentation, render metrics and simulation captures with the runtime.

Pass the UI frame start to `HostSurface::present_at` to include build time
and queue latency in the preparation budget. The observed frame interval is
clamped to 4–16.67 ms, reserving the last eighth for host and upload work.
The Winit shell further caps this by the monitor interval at creation and
on moves. `note_input_at` accounts for time since the first input in a burst.
It and `begin_visible_work` invalidate older optional passes across the shared
worker, even before a new frame is submitted. Neither signal creates a job,
changes retry pacing or needs to be cleared if no frame follows. Capture
waiters and queued presentations always take priority over speculative work.

On native targets a `Compositor` renders and presents frames on its own
thread. A surface made with `HostSurface::threaded` queues each display list
there and settles it with `HostSurface::settle` once the frame finished, so
the UI thread no longer waits for the swapchain. At most two frames per window
are queued or presenting (`HostSurface::ready_for_frame`), so presentation
still paces the application. Set `INCULAR_COMPOSITOR_THREAD=0` to present on
the UI thread instead; browsers and the mobile embedder always do.

The native Winit shell uses `Compositor::from_env_coalesced`: one event
covers all results waiting for the UI thread. Drain `take_completion` until
it returns `None` to rearm notification. No frames are merged or discarded.
`Compositor::new` and `Compositor::from_env` still notify per frame.

This crate has no Winit, raw-window-handle or operating-system dependency.
Shells supply an `incular_wgpu::WindowSurfaceTarget`, native events and frame
ticks; see the [mobile spec](https://github.com/FabortLabs/incular/blob/master/system-design/MOBILE.md)
for how the Winit and embedder shells share it.
