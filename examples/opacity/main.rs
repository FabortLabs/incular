//! `Opacity` fades a whole group at once: what overlaps inside it stays
//! solid, groups nest, and a controller fades cached content on the GPU.

use incular::material::FilledButton;
use incular::prelude::*;
use incular::time::Instant;
use incular::widgets::internal::OpacityController;
use std::{cell::Cell, rc::Rc, time::Duration};
use ui::{Ui, icons};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

fn main() {
    let fade = OpacityController::new();
    let faded = Rc::new(Cell::new(false));

    let mut options = WindowOptions::new("Opacity");
    options.initial_logical_size = Size::new(800.0, 780.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        let toggle = {
            let (fade, faded) = (fade.clone(), faded.clone());
            move || {
                faded.set(!faded.get());
                fade.animate_to(
                    if faded.get() { 0.1 } else { 1.0 },
                    Duration::from_millis(800),
                    Instant::now(),
                );
            }
        };
        ui.page(
            "Opacity",
            "A group is painted first and faded afterwards, as one picture.",
            [
                ui.pair(
                    ui.section(
                        "Opacity around the group",
                        "The circles stay solid to each other.",
                        stage(Opacity::new(0.5, circles(255))),
                    ),
                    ui.section(
                        "Alpha in each color",
                        "The circles below show through.",
                        stage(circles(128)),
                    ),
                ),
                ui.section(
                    "Animated fade",
                    "The card is painted once; only the opacity of its layer changes.",
                    ui.stack([
                        Opacity::controlled(fade.clone(), ticket(&ui)).into(),
                        ui.flow([FilledButton::new("Fade").on_click(toggle).into()]),
                    ]),
                ),
                ui.section(
                    "Nested groups",
                    "An opacity inside another one multiplies: half of 60% is 30%.",
                    ui.stack([
                        bar(&ui, "100%", 1.0, 1.0),
                        bar(&ui, "60%", 0.6, 1.0),
                        bar(&ui, "30%", 0.6, 0.5),
                    ]),
                ),
            ],
        )
    })
    .expect("valid opacity application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native opacity application");
}

fn stage(sample: impl Into<Widget>) -> Widget {
    Container::new()
        .height(120.0)
        .alignment(Alignment::CENTER)
        .child(sample)
        .into()
}

/// Three circles, each over the edge of the one before it.
fn circles(alpha: u8) -> Widget {
    let circles = [ui::BLUE, ui::TEAL, ui::AMBER].into_iter().enumerate();
    SizedBox::from_size(Size::new(208.0, 96.0))
        .child(Stack::new(circles.map(|(index, color)| {
            let circle = DecoratedBox::new(SizedBox::from_size(Size::new(96.0, 96.0)))
                .background(ui::fade(color, alpha))
                .radius(48.0);
            Positioned::new(circle).left(index as f32 * 56.0).top(0.0)
        })))
        .into()
}

fn bar(ui: &Ui, label: &str, outer: f32, inner: f32) -> Widget {
    let bar = DecoratedBox::new(SizedBox::new().height(24.0))
        .background(ui::BLUE)
        .radius(6.0);
    let label = SizedBox::new().width(56.0).child(ui.body(label));
    Row::new([
        Widget::from(label),
        Expanded::new(Opacity::new(outer, Opacity::new(inner, bar))).into(),
    ])
    .into()
}

/// Text, icons and a border, to show that the fade takes in all of them.
fn ticket(ui: &Ui) -> Widget {
    let text = Column::new([
        ui.strong("Night train to Vienna"),
        ui.muted("Coach 12, seat 64"),
    ])
    .main_axis_size(MainAxisSize::Min)
    .cross_axis_alignment(CrossAxisAlignment::Start);
    let badge = Container::new()
        .width(40.0)
        .height(40.0)
        .alignment(Alignment::CENTER)
        .decoration(
            BoxDecoration::new()
                .color(ui::BLUE)
                .border_radius(BorderRadius::circular(10.0)),
        )
        .child(icons::icon(icons::MOON, 20.0, Color::WHITE));
    ui.well(
        Row::new([
            badge.into(),
            Expanded::new(text).into(),
            ui.tag("On time", ui::GREEN),
        ])
        .spacing(12.0),
    )
}
