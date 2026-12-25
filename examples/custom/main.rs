//! A starting point for an app of your own: one signal, one button from
//! `incular-controls`, and a page that rebuilds when the signal changes.

use incular::prelude::*;
use incular_controls::Button;
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

fn main() {
    // State lives outside the builder. The builder runs again on every change,
    // so a signal made inside it would start over each time.
    let pressed = Signal::new(false);

    let mut options = WindowOptions::new("Custom app");
    options.initial_logical_size = Size::new(640.0, 420.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        let on = pressed.get();
        // Printed once per build. Work with effects outside the app, such as
        // network requests, does not belong here.
        println!("Build: pressed={on}");
        let toggle = pressed.clone();
        let state = if on {
            ui.tag("On", ui::GREEN)
        } else {
            ui.tag("Off", ui.colors.on_surface_variant)
        };
        ui.page(
            "Your app",
            "Copy this directory, change the page, and run it.",
            [ui.section(
                "A button and a signal",
                "The button writes the signal, which rebuilds this page.",
                Row::new([
                    Button::new("Press me")
                        .on_click(move || {
                            toggle.update(|pressed| *pressed = !*pressed);
                            println!("Click: pressed={}", toggle.get());
                        })
                        .into(),
                    state,
                ])
                .spacing(12.0),
            )],
        )
    })
    .expect("valid application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native custom application");
}
