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

A threaded surface also keeps its last self-contained retained scene moving
when the UI thread is busy. Only explicitly timed translation and opacity
slots qualify. The worker waits for the next useful deadline, then draws with
the original slot clock and curve until the final value. No widget callbacks,
input, hit tests, semantics, or new UI frames run on that thread. This is a
fallback for gaps in submission, not an OS compositor or a guarantee of vsync.
Scenes without timed slots, unpublished lists, and scenes referencing layer
images remain submission-driven.

A new submission, resize, or close revokes the previous schedule. Call
`HostSurface::suspend_animations(true)` when the surface is hidden; after
passing `false`, submit a fresh scene to resume. A draw already in progress
can finish. Successful replays consume no UI pipeline slots, notifications,
or screenshot requests. A skipped or failed replay stops its schedule and
posts a completion for the host's existing retry/error path. Check
`Completion::is_replay_failure` before consuming per-UI-frame bookkeeping.

The native Winit shell uses `Compositor::from_env_coalesced`: one event
covers all results waiting for the UI thread. Drain `take_completion` until
it returns `None` to rearm notification. No frames are merged or discarded.
`Compositor::new` and `Compositor::from_env` still notify per submitted frame and replay failure.

When `present` or `settle` returns `PresentOutcome::DeviceLost`, or
`GpuDevice::is_lost` turns true, the renderers of every window are useless.
Call `HostSurface::detach` on all of them, drop the shared context, and give
each surface a renderer of a new one with `HostSurface::attach`. A detached
surface skips its frames. Direct3D 12 makes no new device while anything still
holds the removed one, so drop everything first.

`NativeViewHost` keeps the native views of one window on systems where Rust
makes them (iOS and macOS). It turns `PlatformViewCommand`s into calls of a
`NativeViews` toolkit, answers with what the runtime waits for, and decides
which part of a view shows. `NativeViewFactories` finds the factory of a view
type.

With the `media` feature, `install_media_player` plays videos and sounds with
`AVPlayer` on iOS and macOS. The players of the other systems use `MediaLink`,
which takes events from their threads to the controller, and `MediaFile`, which
keeps a sound from memory in a temporary file.

With a `permission-*` feature, `install_permissions` answers
`incular_platform::permissions` on iOS and macOS. Each feature holds the code of
one permission, because Apple rejects apps that contain it without the text in
`Info.plist`.

With the `devtools` feature, `devtools` is the part of DevTools that runs in the
app: it answers the commands of a connected client, records frames, draws debug
overlays and picks widgets. A shell starts the agent of `incular-devtools` and
gives it to a `DevToolsState`.

Apart from these three, this crate has no Winit, raw-window-handle or
operating-system dependency.
Shells supply an `incular_wgpu::WindowSurfaceTarget`, native events and frame
ticks; see the [mobile spec](https://github.com/FabortLabs/incular/blob/master/system-design/MOBILE.md)
for how the Winit and embedder shells share it.

### Windows presentation-only windows

A custom host can explicitly delegate movement or opacity of a paint-only
root to DirectComposition. This is **not** enabled on ordinary interactive
desktop windows. Use it for an HWND with no input, moving semantics, or child
native views. The window itself does not move and the runtime does not
interpolate hit targets. Create the window transparent with Winit's
`WindowAttributesExtWindows::with_no_redirection_bitmap(true)` and enable
`incular-wgpu/dx12`. Given its owned `Arc<Window>`, metrics and compositor:

```rust,ignore
let target = incular_wgpu::WindowSurfaceTarget::new(window).with_native_animation();
let (renderer, shared) = incular_host::create_renderer(
    None, target, metrics.physical_size,
    incular_config::TransparencyMode::Transparent,
    incular_core::Color::TRANSPARENT,
).await?;
let mut surface = incular_host::HostSurface::threaded(
    application.primary_window(), renderer, metrics, &compositor,
);
let _ = surface.present(&mut application, tree.flatten());
```

Use `LayerTree::animate_transform` (translation) or `animate_opacity` with
`SlotTiming::linear` on the root, submit its flattened scene and settle
completions as usual. The host still owns replacement, resize and capture.
While delegated the worker schedules only the end, not intermediate ticks.
Inline hosts should resubmit at the end to reclaim the extra visual; DWM
holds the final sample until another presentation. The existing compositor
thread remains the fallback, not a dependency of DirectComposition.

For the complete host example and regression test, on Windows with DWM and
DX12 set `$env:WGPU_BACKEND = "dx12"` in PowerShell and run
`cargo test -j1 -p incular-tests --test suite native_animation_host_delegates_and_restores_primary -- --ignored --test-threads=1`.
The test requires actual native activation, a capture at the original
translation, demotion and resize. It does not capture the desktop.

`FramePacer` admits scheduled animation frames using a window-local monotonic
phase, never queues catch-up frames, and contributes a deadline only while
work exists. Native desktop waits on the existing event-loop deadline;
web and mobile skip display callbacks before running frame work. Capped
desktop windows opt out of autonomous timed-scene replay so that it cannot
compete with the capped UI cadence. Automatic windows keep it unchanged.
