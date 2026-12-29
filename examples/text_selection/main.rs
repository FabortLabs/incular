//! Read-only text that can be selected. Drag across the paragraphs, extend
//! the selection with Shift and the arrow keys, and copy it with Ctrl+C or
//! Cmd+C.

use incular::material_prelude::{SelectableText, SelectionArea};
use incular::prelude::*;
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const PARAGRAPHS: [&str; 3] = [
    "A selection can start in one paragraph and end in another. \
     Everything between the two points is part of it.",
    "Lines that mix directions work as well: עברית, English and 世界 \
     share this one, and the selection follows the order in which you read.",
    "The text is read-only, so there is no caret and no keyboard on a phone.",
];

fn main() {
    let mut options = WindowOptions::new("Text selection");
    options.initial_logical_size = Size::new(720.0, 560.0);
    let app = Application::new_with_options(options, |cx| {
        let ui = Ui::new(cx);
        let paragraph =
            ui::style(16.0, FontWeight::W400, ui.colors.on_surface).line_height_multiplier(1.6);
        let paragraphs =
            PARAGRAPHS.map(|text| SelectableText::new(text).style(paragraph.clone()).into());
        ui.page(
            "Text selection",
            "Drag across the text to select it.",
            [
                ui.card(SelectionArea::new(ui.stack(paragraphs))),
                ui.section(
                    "Keyboard",
                    "Once something is selected.",
                    ui.stack([
                        ui.fact("Extend the selection", "Shift + arrow keys"),
                        ui.fact("Copy", "Ctrl + C, or Cmd + C on a Mac"),
                    ]),
                ),
            ],
        )
    })
    .expect("valid selection application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native selection application");
}
