//! What DevTools hears of each frame that a shell has shown.

use super::{overlay::FrameSample, runner::DevToolsState};
use incular_platform::WindowId;
use incular_runtime::Application;

impl DevToolsState {
    /// Streams the record of a frame that `id` has shown, with the trace of a
    /// deep recording. `refresh_rate` is the display's, in millihertz.
    #[expect(clippy::too_many_arguments, reason = "one frame, from three sources")]
    pub fn frame_presented(
        &mut self,
        application: &mut Application,
        id: WindowId,
        refresh_rate: Option<u32>,
        frame: &incular_runtime::FrameStats,
        stats: &incular_wgpu::RenderStats,
        gpu: Option<incular_wgpu::GpuFrameTimings>,
        sources: &[incular_wgpu::DrawSource],
    ) {
        let budget_us = refresh_rate
            .filter(|rate| *rate > 0)
            .map(|rate| u32::try_from(1_000_000_000_u64 / u64::from(rate)).unwrap_or(u32::MAX));
        let cpu_total = frame
            .timings
            .cpu_total
            .saturating_add(stats.prepare_us)
            .saturating_add(stats.encode_us)
            .saturating_add(stats.submit_us);
        let gpu_us = gpu.map(|timing| timing.main_pass_us);
        self.record_frame_sample(
            id,
            FrameSample {
                cpu_us: cpu_total,
                gpu_us: gpu_us.map(|us| us.max(0.).round() as u32),
                budget_us,
            },
        );
        let frame_id = self.next_frame();
        let _ = self.push_frame(incular_devtools_protocol::TargetEvent::FrameRecord(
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
        if self.note_recorded_frame()
            && self.deep_recording()
            && let Some(trace) = application.devtools_take_deep_trace(id, frame_id)
        {
            let _ = self.push_frame(incular_devtools_protocol::TargetEvent::DeepTrace(trace));
        }
    }
}

/// `sources` with each picture named by the widget that paints it.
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
