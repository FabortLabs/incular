//! Taps, drags and pinches on one `GestureDetector`. The callbacks write to
//! signals, and the page shows their values.

use incular::material::OutlinedButton;
use incular::prelude::*;
use incular::widgets::internal::{GestureCallbacks, TranslationController};
use std::rc::Rc;
use ui::{Ui, icons};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

fn main() {
    let taps = Signal::new(0_u32);
    let pan = Signal::new(Offset::ZERO);
    let scale = Signal::new(1.0_f32);
    let translation = TranslationController::new();

    let mut options = WindowOptions::new("Gestures");
    options.initial_logical_size = Size::new(800.0, 760.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        let callbacks = GestureCallbacks {
            on_tap: Some(Rc::new({
                let taps = taps.clone();
                move || taps.update(|count| *count += 1)
            })),
            // An update carries the movement since the one before it.
            on_pan_update: Some(Rc::new({
                let (pan, translation) = (pan.clone(), translation.clone());
                move |details| {
                    let moved = pan.get() + details.delta;
                    pan.set(moved);
                    translation.set_offset(moved);
                }
            })),
            on_scale_update: Some(Rc::new({
                let scale = scale.clone();
                move |details| {
                    scale.set(details.scale);
                }
            })),
            ..GestureCallbacks::default()
        };
        let reset = {
            let (pan, scale, translation) = (pan.clone(), scale.clone(), translation.clone());
            move || {
                pan.set(Offset::ZERO);
                scale.set(1.0);
                translation.set_offset(Offset::ZERO);
            }
        };
        let offset = pan.get();
        let area = Container::new()
            .height(300.0)
            .decoration(
                BoxDecoration::new()
                    .color(ui.canvas)
                    .border(ui.hairline())
                    .border_radius(BorderRadius::circular(8.0)),
            )
            .child(ClipRRect::new(
                8.0,
                Stack::aligned(
                    Alignment::CENTER,
                    [
                        SizedBox::expand().into(),
                        Widget::translate(translation.clone(), target(scale.get())),
                    ],
                ),
            ));
        ui.page(
            "Gestures",
            "Tap the area, drag in it, or pinch with two fingers on a touchscreen.",
            [ui.section(
                "GestureDetector",
                "The arena decides which gesture a movement becomes.",
                ui.stack([
                    GestureDetector::new(area).callbacks(callbacks).into(),
                    ui.fact("Taps", taps.get().to_string()),
                    ui.fact("Drag", format!("{:.0}, {:.0}", offset.x, offset.y)),
                    ui.fact("Scale", format!("{:.2}×", scale.get())),
                    ui.flow([OutlinedButton::new("Reset interaction")
                        .on_click(reset)
                        .into()]),
                ]),
            )],
        )
    })
    .expect("valid gesture gallery application");

    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native gesture gallery application");
}

/// The card that follows the drag and grows with the pinch.
fn target(scale: f32) -> Widget {
    let scale = scale.clamp(0.5, 2.0);
    let label = Text::new("Drag me").style(ui::style(15.0, FontWeight::W600, Color::WHITE));
    Container::new()
        .width(150.0 * scale)
        .height(72.0 * scale)
        .alignment(Alignment::CENTER)
        .decoration(
            BoxDecoration::new()
                .color(ui::BLUE)
                .border_radius(BorderRadius::circular(12.0)),
        )
        .child(
            Row::new([
                icons::icon(icons::MOVE, 20.0, Color::WHITE),
                Widget::from(label),
            ])
            .main_axis_size(MainAxisSize::Min)
            .spacing(10.0),
        )
        .into()
}
