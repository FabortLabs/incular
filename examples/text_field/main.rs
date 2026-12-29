//! Native editing: a validated single-line field and a multiline note.

use incular::prelude::*;
use incular::widgets::{AutovalidateMode, Form, internal::TextEditingController};
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

fn main() {
    let name = TextEditingController::with_text("Ada");
    let note = TextEditingController::with_text("Bring the draft\nAsk about the date\n");
    let (name_focus, note_focus) = (FocusNode::new(), FocusNode::new());
    let form = Form::new();
    let name_field = form
        .register(name.clone())
        .validator(|value| {
            value
                .trim()
                .is_empty()
                .then(|| "Name is required".to_owned())
        })
        .autovalidate(AutovalidateMode::Always);
    let mut options = WindowOptions::new("Text fields");
    options.initial_logical_size = Size::new(720.0, 660.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        let greeting = match name_field.error() {
            Some(error) => ui.muted(error).color(ui.colors.error),
            None => ui.muted(format!("Hello, {}", name.text())),
        };
        ui.page(
            "Text fields",
            "Selection, undo, the clipboard and input methods work as in any native app.",
            [
                ui.section(
                    "Name",
                    "Checked on every change. Empty it to see the error.",
                    ui.stack([
                        ui.field(&name, &name_focus).placeholder("Name").into(),
                        greeting.into(),
                    ]),
                ),
                ui.section(
                    "Note",
                    "Enter and Shift+Enter both add a line.",
                    ui.field(&note, &note_focus)
                        .multiline(true)
                        .placeholder("Write something")
                        .size(Size::new(0.0, 160.0)),
                ),
            ],
        )
    })
    .expect("valid text field application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native text field application");
}
