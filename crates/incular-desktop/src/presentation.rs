//! Per-window GPU submission through the shared host core, plus the desktop
//! diagnostics that need Winit (monitor refresh rate) or the DevTools agent.
use crate::window_host::NativeWindowState;
use incular_host::PresentOutcome;
use incular_rendering::DisplayList;
use incular_runtime::Application;
use incular_wgpu::RendererError;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Presentation {
    Pending,
    Settled,
    Presented,
}

/// Presents `list`, inline or by queueing it on the compositor thread.
/// Distinguish a real present from an unchanged or failed frame.
pub(crate) fn present_window(
    application: &mut Application,
    state: &mut NativeWindowState,
    list: DisplayList,
    started: incular_core::time::Instant,
    #[cfg(feature = "devtools")] frame: incular_runtime::FrameStats,
    #[cfg(feature = "devtools")] devtools: &mut crate::devtools_runner::DevToolsState,
) -> Presentation {
    #[cfg(feature = "devtools")]
    state
        .surface
        .set_draw_attribution(devtools.streams_frames());
    let outcome = state.surface.present_at(application, list, started);
    if matches!(outcome, PresentOutcome::Queued) {
        #[cfg(feature = "devtools")]
        state.pending_frames.push_back(frame);
        return Presentation::Pending;
    }
    settle_window(
        application,
        state,
        outcome,
        #[cfg(feature = "devtools")]
        &frame,
        #[cfg(feature = "devtools")]
        devtools,
    )
}

/// Settles a frame the compositor thread finished for this window.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn settle_compositor_frame(
    application: &mut Application,
    state: &mut NativeWindowState,
    completion: incular_host::Completion,
    #[cfg(feature = "devtools")] devtools: &mut crate::devtools_runner::DevToolsState,
) -> Presentation {
    #[cfg(feature = "devtools")]
    let replay_failure = completion.is_replay_failure();
    let outcome = state.surface.settle(application, completion);
    #[cfg(feature = "devtools")]
    let frame = if replay_failure {
        Default::default()
    } else {
        state.pending_frames.pop_front().unwrap_or_default()
    };
    settle_window(
        application,
        state,
        outcome,
        #[cfg(feature = "devtools")]
        &frame,
        #[cfg(feature = "devtools")]
        devtools,
    )
}

fn settle_window(
    application: &mut Application,
    state: &mut NativeWindowState,
    outcome: PresentOutcome,
    #[cfg(feature = "devtools")] frame: &incular_runtime::FrameStats,
    #[cfg(feature = "devtools")] devtools: &mut crate::devtools_runner::DevToolsState,
) -> Presentation {
    // The first frame that reaches the screen, or a renderer failure that
    // ends the wait, shows a window held hidden for it.
    if matches!(
        outcome,
        PresentOutcome::Presented { .. } | PresentOutcome::Unchanged | PresentOutcome::Failed(_)
    ) {
        state.first_frame_ready = true;
    }
    match outcome {
        PresentOutcome::Presented {
            stats,
            gpu,
            sources,
        } => {
            #[cfg(feature = "devtools")]
            {
                let refresh_rate = state
                    .window
                    .current_monitor()
                    .and_then(|monitor| monitor.refresh_rate_millihertz());
                devtools.frame_presented(
                    application,
                    state.surface.id(),
                    refresh_rate,
                    frame,
                    &stats,
                    gpu,
                    &sources,
                );
            }
            #[cfg(not(feature = "devtools"))]
            let _ = (stats, gpu, sources, state, application);
            Presentation::Presented
        }
        PresentOutcome::Queued => Presentation::Pending,
        PresentOutcome::Unchanged => Presentation::Settled,
        // The event loop replaces the device when it comes to rest.
        PresentOutcome::Skipped | PresentOutcome::DeviceLost => Presentation::Pending,
        PresentOutcome::Failed(error) => {
            let message = match error {
                RendererError::OutOfMemory => "renderer stopped: out of GPU memory".to_owned(),
                error => format!("renderer error: {error}"),
            };
            incular_core::FlutterError::report_unhandled(
                "incular-desktop",
                format!("Incular {message}"),
            );
            #[cfg(feature = "devtools")]
            let _ = devtools.push_frame(incular_devtools_protocol::TargetEvent::Log {
                level: "error".into(),
                target: "incular::renderer".into(),
                message,
            });
            // A terminal render error is settled too: readiness listeners
            // must not wait forever for an attempt that will not retry.
            Presentation::Settled
        }
    }
}
