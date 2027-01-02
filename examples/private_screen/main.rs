//! A card number that only its user sees: while it shows, screenshots,
//! recordings and shared screens don't get the window.
use incular::{material::FilledButton, prelude::*};
use std::{cell::RefCell, rc::Rc};
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

/// Empty until the application exists, which builds its window first.
type Window = Rc<RefCell<Option<WindowHandle>>>;

fn main() {
    let window = Window::default();
    let (is_shown, shared) = (Signal::new(false), window.clone());
    let mut options = WindowOptions::new("Private screen");
    options.initial_logical_size = Size::new(560.0, 420.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        ui.page(
            "Private screen",
            "Take a screenshot before and after you show the number.",
            [card(&ui, &is_shown, &shared)],
        )
    })
    .expect("valid application");
    *window.borrow_mut() = app.window_handle(app.primary_window());
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("private screen application");
}

fn card(ui: &Ui, is_shown: &Signal<bool>, window: &Window) -> Widget {
    let toggle = is_shown.clone();
    let (label, number, protection) = if is_shown.get() {
        // Where the system can hide the window, the number shows once it does.
        let number = SensitiveContent::new(ui.code("4000 0012 3456 7899"));
        ("Hide the number", number.into(), protection(window))
    } else {
        ("Show the number", ui.code("•••• •••• •••• 7899").into(), "")
    };
    ui.section(
        "Card",
        "The window hides only while it holds something private.",
        ui.stack([
            number,
            ui.flow([FilledButton::new(label)
                .on_click(move || toggle.update(|is_shown| *is_shown = !*is_shown))
                .into()]),
            ui.muted(protection).into(),
        ]),
    )
}

fn protection(window: &Window) -> &'static str {
    let support = window.borrow().as_ref().map(WindowHandle::capabilities);
    match support.map(|support| support.window.content_sensitivity) {
        Some(CapabilitySupport::Supported) => "This system keeps the window private.",
        Some(CapabilitySupport::Unsupported) => "This system shows the window to everyone.",
        _ => "This system was asked, and may show the window all the same.",
    }
}
