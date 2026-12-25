//! A card moved by a controller. The compositor moves the painted card, so its
//! text is neither laid out nor painted again while it travels.

use incular::material::FilledButton;
use incular::prelude::*;
use incular::time::Instant;
use incular::widgets::internal::TranslationController;
use std::time::Duration;
use ui::{Ui, icons};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const CARD: Size = Size {
    width: 220.0,
    height: 88.0,
};

fn main() {
    let translation = TranslationController::new();
    let away = Signal::new(false);
    let app = Application::new(move |cx| {
        let ui = Ui::new(cx);
        let trigger = translation.clone();
        let moved = away.clone();
        // The way the card can go, inside the margins of the page and the card.
        let margins = if ui.compact { 64.0 } else { 104.0 };
        let track = cx.viewport().width.min(880.0) - margins - CARD.width;
        let move_card = move || {
            let next = !moved.get();
            let x = if next { track.max(0.0) } else { 0.0 };
            trigger.animate_to(
                Offset::new(x, 0.0),
                Duration::from_millis(900),
                Instant::now(),
            );
            moved.set(next);
        };
        ui.page(
            "Animation",
            "Move a painted card without laying it out again.",
            [ui.section(
                "Translation",
                "The card crosses the track in 900 ms.",
                ui.stack([
                    Align::new(
                        Alignment::CENTER_LEFT,
                        Widget::translate(translation.clone(), card()),
                    )
                    .height_factor(1.0)
                    .into(),
                    ui.flow([FilledButton::new("Move").on_click(move_card).into()]),
                ]),
            )],
        )
    })
    .expect("valid animation application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native animation application");
}

fn card() -> Widget {
    let line = |text: &str, weight| Text::new(text).style(ui::style(14.0, weight, Color::WHITE));
    Container::new()
        .width(CARD.width)
        .height(CARD.height)
        .padding(EdgeInsets::symmetric(16.0, 0.0))
        .decoration(
            BoxDecoration::new()
                .color(ui::BLUE)
                .border_radius(BorderRadius::circular(10.0)),
        )
        .child(
            Row::new([
                icons::icon(icons::LAYERS, 22.0, Color::WHITE),
                Column::new([
                    line("Retained card", FontWeight::W600),
                    line("Text moves along", FontWeight::W400),
                ])
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Start)
                .into(),
            ])
            .spacing(14.0),
        )
        .into()
}
