//! Who gets a gesture: a drag that a parent and its child both listen for, and
//! overlays that let taps through (`IgnorePointer`) or stop them
//! (`AbsorbPointer`). A gesture that has a winner keeps its pointer until the
//! finger lifts, also outside the widget.

use incular::material::OutlinedButton;
use incular::prelude::*;
use ui::{Ui, icons};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const WAITING: &str = "Nobody yet";

/// What the page counts. The handles are cheap to clone into callbacks.
#[derive(Clone)]
struct Counts {
    sideways: Signal<u32>,
    vertical: Signal<u32>,
    scale: Signal<f32>,
    winner: Signal<&'static str>,
    ignored: Signal<u32>,
    absorbed: Signal<u32>,
}

impl Counts {
    fn reset(&self) {
        self.sideways.set(0);
        self.vertical.set(0);
        self.scale.set(1.0);
        self.winner.set(WAITING);
        self.ignored.set(0);
        self.absorbed.set(0);
    }
}

fn main() {
    let counts = Counts {
        sideways: Signal::new(0),
        vertical: Signal::new(0),
        scale: Signal::new(1.0),
        winner: Signal::new(WAITING),
        ignored: Signal::new(0),
        absorbed: Signal::new(0),
    };

    let mut options = WindowOptions::new("Gesture arbitration");
    options.initial_logical_size = Size::new(800.0, 880.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        ui.page(
            "Gesture arbitration",
            "Every gesture has one winner, and overlays decide what is below them.",
            [
                arena(&ui, &counts),
                ui.pair(
                    ui.section(
                        "IgnorePointer",
                        "Taps go through the overlay.",
                        covered(&ui, &counts.ignored, |cover| {
                            IgnorePointer::new(cover).into()
                        }),
                    ),
                    ui.section(
                        "AbsorbPointer",
                        "The overlay stops taps, also for itself.",
                        covered(&ui, &counts.absorbed, |cover| {
                            AbsorbPointer::new(cover).into()
                        }),
                    ),
                ),
            ],
        )
    })
    .expect("valid interaction gallery application");

    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native interaction gallery application");
}

/// A child that wants sideways drags and pinches inside a parent that wants
/// vertical drags.
fn arena(ui: &Ui, counts: &Counts) -> Widget {
    let Counts {
        sideways,
        vertical,
        scale,
        winner,
        ..
    } = counts.clone();
    let facts = [
        ui.fact("Winner", winner.get()),
        ui.fact("Sideways moves", sideways.get().to_string()),
        ui.fact("Vertical moves", vertical.get().to_string()),
        ui.fact("Scale", format!("{:.2}×", scale.get())),
        ui.flow([OutlinedButton::new("Reset interaction status")
            .on_click({
                let counts = counts.clone();
                move || counts.reset()
            })
            .into()]),
    ];

    let (pinched, moved_up) = (winner.clone(), winner.clone());
    let child = GestureDetector::new(area(
        ui::BLUE,
        Color::WHITE,
        "Child",
        "Drag sideways, or pinch",
    ))
    .on_horizontal_drag_update(move |_| {
        sideways.update(|moves| *moves += 1);
        winner.set("Child, sideways drag");
    })
    .on_scale_update(move |details| {
        scale.set(details.scale);
        pinched.set("Child, pinch");
    });
    let parent = GestureDetector::new(ui.well(ui.stack([
        ui.strong("Parent").into(),
        ui.muted("Drag up or down, also from the child").into(),
        child.into(),
    ])))
    .on_vertical_drag_update(move |_| {
        vertical.update(|moves| *moves += 1);
        moved_up.set("Parent, vertical drag");
    });
    ui.section(
        "Gesture arena",
        "The first few pixels of a drag decide between the child and its parent.",
        ui.stack([parent.into()].into_iter().chain(facts)),
    )
}

/// A target that counts its taps, half hidden by an overlay.
fn covered(ui: &Ui, taps: &Signal<u32>, overlay: impl Fn(Widget) -> Widget) -> Widget {
    let count = taps.clone();
    let target = GestureDetector::new(area(
        ui.colors.primary_container,
        ui.colors.on_primary_container,
        "Target",
        "Tap me",
    ))
    .on_tap(move || count.update(|taps| *taps += 1));
    let cover = Container::new()
        .padding(EdgeInsets::symmetric(12.0, 0.0))
        .alignment(Alignment::CENTER_LEFT)
        .decoration(
            BoxDecoration::new()
                .color(ui::fade(ui.colors.surface_container_highest, 235))
                .border(ui.hairline())
                .border_radius(BorderRadius::circular(8.0)),
        )
        .child(
            Row::new([
                icons::icon(icons::LAYERS, 16.0, ui.colors.on_surface),
                Widget::from(ui.body("Overlay")),
            ])
            .main_axis_size(MainAxisSize::Min)
            .spacing(8.0),
        );
    let stack = Stack::new([
        target.into(),
        Widget::from(
            Positioned::new(overlay(cover.into()))
                .left(0.0)
                .right(0.0)
                .bottom(0.0)
                .height(44.0),
        ),
    ]);
    ui.stack([
        stack.into(),
        ui.fact("Taps on the target", taps.get().to_string()),
    ])
}

/// A colored area with two lines at its top.
fn area(fill: Color, ink: Color, title: &str, note: &str) -> Widget {
    let line = |text: &str, weight| Text::new(text).style(ui::style(14.0, weight, ink));
    Container::new()
        .height(104.0)
        .padding(EdgeInsets::all(12.0))
        .alignment(Alignment::TOP_LEFT)
        .decoration(
            BoxDecoration::new()
                .color(fill)
                .border_radius(BorderRadius::circular(8.0)),
        )
        .child(
            Column::new([line(title, FontWeight::W600), line(note, FontWeight::W400)])
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Start),
        )
        .into()
}
