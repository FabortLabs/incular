//! Masked runtime performance diagnostics. The retained UI only gathers
//! display samples when a selected overlay observes the performance hub.

use std::collections::VecDeque;

use incular_config::StackFit;
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Canvas, DisplayList};
use incular_widgets::{
    Column, CustomPaint, CustomPainter, PerformanceOverlay, PerformanceOverlayOption as OptionBit,
    Positioned, SizedBox, Stack, Text, TextStyle, Widget,
};

use crate::profiling::PerformanceSnapshot;

const HISTORY: usize = 60;
const BACKGROUND: Color = Color::rgba(12, 14, 18, 216);
const WITHIN_BUDGET: Color = Color::rgba(81, 200, 137, 255);
const OVER_BUDGET: Color = Color::rgba(239, 98, 105, 255);

#[derive(Default)]
struct Samples {
    last_frame: Option<u64>,
    times: VecDeque<f64>,
}

impl Samples {
    fn record(&mut self, frame: u64, us: f64) {
        if self.last_frame == Some(frame) || !us.is_finite() || us < 0. {
            return;
        }
        self.last_frame = Some(frame);
        if self.times.len() == HISTORY {
            self.times.pop_front();
        }
        self.times.push_back(us);
    }
}

#[derive(Default)]
pub(super) struct MaskedPerformanceOverlay {
    engine: Samples,
    raster: Samples,
}

impl MaskedPerformanceOverlay {
    pub(super) fn build(&mut self, snapshot: &PerformanceSnapshot, mask: u32) -> Widget {
        if let Some(window) = snapshot.windows.first() {
            if let Some(frame) = window.latest {
                self.engine
                    .record(frame.frame, f64::from(frame.timings.cpu_total));
            } else {
                self.engine = Samples::default();
            }
            if let Some(gpu) = window.gpu.filter(|sample| sample.supported) {
                self.raster.record(gpu.frame, gpu.main_pass_us);
            } else {
                self.raster = Samples::default();
            }
        } else {
            *self = Self::default();
        }
        let mut children = Vec::with_capacity(2);
        for (name, samples, display, visualize) in [
            (
                "GPU main pass",
                &self.raster,
                OptionBit::DisplayRasterizerStatistics,
                OptionBit::VisualizeRasterizerStatistics,
            ),
            (
                "Frame CPU",
                &self.engine,
                OptionBit::DisplayEngineStatistics,
                OptionBit::VisualizeEngineStatistics,
            ),
        ] {
            let display = mask & display.mask() != 0;
            let visualize = mask & visualize.mask() != 0;
            if display || visualize {
                children.push(row(name, samples, display, visualize, snapshot));
            }
        }
        Column::new(children).into()
    }
}

fn row(
    name: &str,
    samples: &Samples,
    display: bool,
    visualize: bool,
    snapshot: &PerformanceSnapshot,
) -> Widget {
    let budget_us = snapshot
        .budget
        .budget_us
        .filter(|us| us.is_finite() && *us > 0.);
    let graph = Graph {
        budget_us,
        times: if visualize {
            samples.times.iter().copied().collect()
        } else {
            Vec::new()
        },
        ungraphable_header: if display { 18. } else { 0. },
    };
    let mut children: Vec<Widget> = vec![CustomPaint::from_painter_filling(graph).into()];
    if display {
        let mut label = samples.times.back().map_or_else(
            || format!("{name}: timing unavailable"),
            |us| format!("{name}: {:.2} ms", us / 1000.),
        );
        if let Some(fps) = snapshot.fps.filter(|fps| fps.is_finite()) {
            use std::fmt::Write;
            let _ = write!(label, " | {fps:.1} FPS");
        }
        let text = Text::new(label).style(TextStyle::new().font_size(11.).color(Color::WHITE));
        children.push(Positioned::new(text).left(4.).right(4.).top(2.).into());
    }
    SizedBox::new()
        .width(f32::INFINITY)
        .height(PerformanceOverlay::GRAPH_HEIGHT)
        .child(Stack::new(children).fit(StackFit::Expand))
        .into()
}

#[derive(PartialEq)]
struct Graph {
    budget_us: Option<f64>,
    times: Vec<f64>,
    ungraphable_header: f32,
}

impl CustomPainter for Graph {
    fn paint(&self, size: Size) -> DisplayList {
        let mut canvas = Canvas::default();
        if size.width == 0. || size.height == 0. {
            return canvas.finish();
        }
        canvas.rect(Rect::from_origin_size(Offset::ZERO, size), BACKGROUND);
        let available = (size.height - self.ungraphable_header).max(0.);
        let width = size.width / HISTORY as f32;
        let denominator = self.budget_us.unwrap_or(16_666.666_7);
        for (i, time) in self.times.iter().enumerate() {
            let height = (*time / (2. * denominator)).min(1.) as f32 * available;
            if height > 0. {
                let x = (HISTORY - self.times.len() + i) as f32 * width;
                let color = if self.budget_us.is_some_and(|budget| *time > budget) {
                    OVER_BUDGET
                } else {
                    WITHIN_BUDGET
                };
                canvas.rect(
                    Rect::from_origin_size(
                        Offset::new(x, size.height - height),
                        Size::new(width, height),
                    ),
                    color,
                );
            }
        }
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }
}
