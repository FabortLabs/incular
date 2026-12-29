//! Gaussian blur and drop shadows of whole subtrees, animated without
//! rebuilding what they cover.

use incular::material::{FilledButton, OutlinedButton};
use incular::prelude::*;
use incular::time::Instant;
use incular::widgets::internal::{Blur, BlurController, DropShadow, DropShadowController};
use std::{cell::Cell, rc::Rc, time::Duration};
use ui::{Ui, icons};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const DURATION: Duration = Duration::from_millis(700);

fn main() {
    let blur = BlurController::new(3.0);
    let shadow = DropShadowController::new(Offset::new(0.0, 10.0), 10.0, Color::rgba(0, 0, 0, 110));
    let blurred = Rc::new(Cell::new(false));
    let lifted = Rc::new(Cell::new(false));

    let mut options = WindowOptions::new("Effects");
    options.initial_logical_size = Size::new(800.0, 760.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        let animate_blur = {
            let (blur, blurred) = (blur.clone(), blurred.clone());
            move || {
                let radius = if blurred.get() { 2.0 } else { 18.0 };
                blurred.set(!blurred.get());
                blur.animate_to(radius, DURATION, Instant::now());
            }
        };
        let move_shadow = {
            let (shadow, lifted) = (shadow.clone(), lifted.clone());
            move || {
                let distance = if lifted.get() { 4.0 } else { 22.0 };
                lifted.set(!lifted.get());
                shadow.animate_offset_to(Offset::new(0.0, distance), DURATION, Instant::now());
            }
        };
        ui.page(
            "Effects",
            "Blur and shadow apply to any subtree, text and icons included.",
            [
                ui.pair(
                    ui.section(
                        "Drop shadow",
                        "Follows the shape of what casts it.",
                        ui.stack([
                            stage(DropShadow::controlled(
                                shadow.clone(),
                                pass("Shadow", "Its distance animates"),
                            )),
                            ui.flow([OutlinedButton::new("Move shadow")
                                .on_click(move_shadow)
                                .into()]),
                        ]),
                    ),
                    ui.section(
                        "Gaussian blur",
                        "The radius changes on the GPU.",
                        ui.stack([
                            stage(Blur::controlled(
                                blur.clone(),
                                pass("Blur", "From sharp to frosted"),
                            )),
                            ui.flow([FilledButton::new("Animate blur")
                                .on_click(animate_blur)
                                .into()]),
                        ]),
                    ),
                ),
                ui.pair(
                    ui.section(
                        "Mixed content",
                        "Icons and text under a radius of 4.",
                        stage(Blur::new(4.0, mixed(&ui))),
                    ),
                    ui.section(
                        "Large radius",
                        "A radius of 48 leaves only a glow.",
                        ClipRRect::new(
                            8.0,
                            stage(Blur::new(48.0, pass("Glow", "Colors without edges"))),
                        ),
                    ),
                ),
            ],
        )
    })
    .expect("valid effects application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native effects application");
}

/// Room around a sample for what the effect paints outside of it.
fn stage(sample: impl Into<Widget>) -> Widget {
    Container::new()
        .height(140.0)
        .alignment(Alignment::CENTER)
        .child(sample)
        .into()
}

/// A gradient card with two lines of text.
fn pass(title: &str, note: &str) -> Widget {
    let size = Size::new(220.0, 92.0);
    let stop = |offset, color| GradientStop { offset, color };
    let gradient = LinearGradient {
        start: Offset::ZERO,
        end: Offset::new(size.width, size.height),
        stops: GradientStops::new(vec![
            stop(0.0, Color::rgba(56, 104, 232, 255)),
            stop(1.0, Color::rgba(16, 124, 134, 255)),
        ]),
        tile_mode: Default::default(),
    };
    let line =
        |text: &str, size, weight| Text::new(text).style(ui::style(size, weight, Color::WHITE));
    DecoratedBox::new(Padding::all(
        18.0,
        Column::new([
            line(title, 16.0, FontWeight::W600),
            line(note, 13.0, FontWeight::W400),
        ])
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Start),
    ))
    .size(size)
    .background(gradient)
    .radius(12.0)
    .into()
}

fn mixed(ui: &Ui) -> Widget {
    Row::new([
        icons::icon(icons::HEART, 40.0, ui::ROSE),
        icons::icon(icons::STAR, 40.0, ui::AMBER),
        Widget::from(ui.heading("Text")),
    ])
    .main_axis_size(MainAxisSize::Min)
    .spacing(16.0)
    .into()
}
