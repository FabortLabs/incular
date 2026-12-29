//! Section 2: deliberate jank, rebuild storms and paint-only churn.
use super::theme::*;
use super::ui::{ROSE, TEAL, Ui};
use incular::controls_prelude::{Checkbox, Switch};
use incular::prelude::*;
use incular::time::Instant;
use std::time::Duration;

/// How the 10x10 cell grid changes every frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridMode {
    /// Built once; nothing changes.
    Still,
    /// 100 widgets are rebuilt (new colour) every frame.
    RebuildStorm,
    /// One `CustomPaint` re-records its colours; no widget rebuilds.
    RepaintOnly,
}

#[derive(Clone)]
pub struct Jank {
    pub simulate: Signal<bool>,
    pub mode: Signal<GridMode>,
    tick: AnimationController,
}

impl Jank {
    pub fn new() -> Self {
        Self {
            simulate: Signal::new(false),
            mode: Signal::new(GridMode::Still),
            tick: AnimationController::new(Duration::from_millis(1600)),
        }
    }
}

/// Burns about `millis` of wall-clock time on the calling (UI) thread.
fn busy_wait(millis: u64) -> u64 {
    let start = Instant::now();
    let mut acc = 0_u64;
    while start.elapsed() < Duration::from_millis(millis) {
        acc = acc.wrapping_mul(6364136223846793005).wrapping_add(1);
    }
    acc
}

const CELL: f32 = 26.;
const SIDE: usize = 10;

fn cell_color(index: usize, phase: f32) -> Color {
    cycle(phase + index as f32 / (SIDE * SIDE) as f32)
}

fn storm_grid(phase: f32) -> Widget {
    let rows = (0..SIDE).map(|row| {
        Widget::from(Row::new((0..SIDE).map(move |column| {
            let index = row * SIDE + column;
            Container::new()
                .width(CELL)
                .height(CELL)
                .margin(EdgeInsets::all(1.))
                .radius(4.)
                .color(cell_color(index, phase))
        })))
    });
    Column::new(rows).into()
}

fn paint_grid(phase: f32) -> Widget {
    let mut list = DisplayList::default();
    for row in 0..SIDE {
        for column in 0..SIDE {
            let index = row * SIDE + column;
            list.push(incular::rendering::PaintCommand::Rect {
                rect: Rect::from_origin_size(
                    Offset::new(
                        column as f32 * (CELL + 2.) + 1.,
                        row as f32 * (CELL + 2.) + 1.,
                    ),
                    Size::new(CELL, CELL),
                ),
                color: cell_color(index, phase),
            });
        }
    }
    RepaintBoundary::new(CustomPaint::new(
        Size::new(SIDE as f32 * (CELL + 2.), SIDE as f32 * (CELL + 2.)),
        list,
    ))
    .into()
}

pub fn view(ui: &Ui, jank: &Jank) -> Widget {
    let on = jank.simulate.get();
    let toggle = jank.simulate.clone();
    let simulate = jank.simulate.clone();
    let janky = ticking(&jank.tick, false, move |value| {
        let on = simulate.get();
        if on {
            std::hint::black_box(busy_wait(25));
        }
        Container::new()
            .padding(EdgeInsets::all(12.))
            .radius(8.)
            .color(if on { ROSE } else { TEAL })
            .child(on_tone(format!("Janky widget, phase {value:.2}")))
            .into()
    });
    let jank_card = ui.section(
        "Simulate jank",
        "Keeps the build of the widget below busy for about 25 ms in every frame.",
        ui.stack([
            Row::new([
                Widget::from(Switch::new(on).on_changed(move |on| {
                    toggle.set(on);
                }))
                .accessibility_label("Simulate jank"),
                ui.body(if on { "Jank is on" } else { "Jank is off" })
                    .into(),
            ])
            .spacing(12.)
            .into(),
            janky,
        ]),
    );

    let mode = jank.mode.get();
    let choose = |label: &'static str, target: GridMode| {
        let signal = jank.mode.clone();
        Checkbox::new(mode == target)
            .label(label)
            .on_changed(move |on| {
                signal.set(if on { target } else { GridMode::Still });
            })
            .into()
    };
    let (note, grid) = match mode {
        GridMode::Still => ("Nothing changes", storm_grid(0.)),
        GridMode::RebuildStorm => (
            "100 cells are rebuilt in every frame",
            ticking(&jank.tick, false, storm_grid),
        ),
        // The ticking wrapper rebuilds one stateful builder; the CustomPaint
        // inside changes only its recorded colours.
        GridMode::RepaintOnly => (
            "One custom painter records again in every frame",
            ticking(&jank.tick, false, paint_grid),
        ),
    };
    let grid_card = ui.section(
        "Rebuild storm and repaint only",
        "Pick a mode, then turn on rebuild flashes or the repaint rainbow in the DevTools overlays.",
        ui.stack([
            ui.flow([
                choose("Rebuild storm", GridMode::RebuildStorm),
                choose("Repaint only", GridMode::RepaintOnly),
            ]),
            ui.muted(note).into(),
            Align::new(Alignment::CENTER_LEFT, grid)
                .height_factor(1.)
                .into(),
        ]),
    );
    page(
        ui,
        "Jank lab",
        "Provoke slow frames, heavy rebuilds and paint-only changes on demand.",
        vec![jank_card, grid_card],
    )
}
