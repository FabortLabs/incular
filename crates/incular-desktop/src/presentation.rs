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
            record_devtools_frame(application, state, &stats, gpu, &sources, frame, devtools);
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

#[cfg(feature = "devtools")]
fn record_devtools_frame(
    application: &mut Application,
    state: &NativeWindowState,
    stats: &incular_wgpu::RenderStats,
    gpu: Option<incular_wgpu::GpuFrameTimings>,
    sources: &[incular_wgpu::DrawSource],
    frame: &incular_runtime::FrameStats,
    devtools: &mut crate::devtools_runner::DevToolsState,
) {
    let id = state.surface.id();
    let budget_us = state
        .window
        .current_monitor()
        .and_then(|monitor| monitor.refresh_rate_millihertz())
        .filter(|rate| *rate > 0)
        .map(|rate| u32::try_from(1_000_000_000_u64 / u64::from(rate)).unwrap_or(u32::MAX));
    let cpu_total = frame
        .timings
        .cpu_total
        .saturating_add(stats.prepare_us)
        .saturating_add(stats.encode_us)
        .saturating_add(stats.submit_us);
    let gpu_us = gpu.map(|timing| timing.main_pass_us);
    devtools.record_frame_sample(
        id,
        crate::devtools_overlay::FrameSample {
            cpu_us: cpu_total,
            gpu_us: gpu_us.map(|us| us.max(0.).round() as u32),
            budget_us,
        },
    );
    let frame_id = devtools.next_frame();
    let _ = devtools.push_frame(incular_devtools_protocol::TargetEvent::FrameRecord(
        incular_devtools_protocol::FrameRecordEvent {
            window: incular_devtools_protocol::DevWindowId::new(
                u64::from(id.index()) + 1,
                u64::from(id.generation()),
            ),
            frame: frame_id,
            timings: incular_devtools_protocol::FrameTimingsWire {
                event_processing: frame.timings.event_processing,
                runtime_messages: frame.timings.runtime_messages,
                build: frame.timings.build,
                layout: frame.timings.layout,
                composite: frame.timings.composite,
                semantics: frame.timings.semantics,
                paint: frame.timings.paint,
                cpu_total,
                prepare: stats.prepare_us,
                encode: stats.encode_us,
                submit: stats.submit_us,
                gpu_us,
            },
            budget_us,
            over_budget: budget_us.is_some_and(|budget| cpu_total > budget),
            draw_calls: stats.draw_calls,
            instances: stats.total_instances(),
            upload_bytes: stats.upload_bytes,
            pipelines_created: stats.pipelines_created,
            draw_breakdown: draw_breakdown_wire(stats),
            draw_sources: draw_sources_wire(application, id, sources),
        },
    ));
    if devtools.note_recorded_frame()
        && devtools.deep_recording()
        && let Some(trace) = application.devtools_take_deep_trace(id, frame_id)
    {
        let _ = devtools.push_frame(incular_devtools_protocol::TargetEvent::DeepTrace(trace));
    }
}

/// `sources` with each picture named by the widget that paints it.
#[cfg(feature = "devtools")]
fn draw_sources_wire(
    application: &Application,
    window: incular_platform::WindowId,
    sources: &[incular_wgpu::DrawSource],
) -> Vec<incular_devtools_protocol::DrawSourceWire> {
    if sources.is_empty() {
        return Vec::new();
    }
    let pictures: Vec<_> = sources.iter().map(|source| source.picture).collect();
    let owners = application.devtools_picture_owners(window, &pictures);
    sources
        .iter()
        .zip(owners)
        .map(
            |(source, widget)| incular_devtools_protocol::DrawSourceWire {
                widget,
                draws: source.batches,
            },
        )
        .collect()
}

/// `stats`' draw breakdown as DevTools receives it.
#[cfg(feature = "devtools")]
fn draw_breakdown_wire(
    stats: &incular_wgpu::RenderStats,
) -> incular_devtools_protocol::DrawBreakdownWire {
    let draws = stats.draw_breakdown;
    let count = |value: u64| u32::try_from(value).unwrap_or(u32::MAX);
    incular_devtools_protocol::DrawBreakdownWire {
        rectangles: count(draws.rectangles),
        rounded_rects: count(draws.rounded_rects),
        text: count(draws.text),
        images: count(draws.images),
        paths: count(draws.paths),
        clip_masks: count(draws.clip_masks),
        layers: count(draws.layers),
        effects: count(draws.effects),
        rectangle_instances: stats.rectangle_instances,
        rounded_rect_instances: stats.rounded_rect_instances,
        glyph_instances: stats.glyph_instances,
        image_instances: stats.image_instances,
    }
}
