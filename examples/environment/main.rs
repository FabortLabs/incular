//! What the app knows about its window and its user. Resize the window or
//! change the scale, the language or the theme of the system, and the values
//! that changed update by themselves.

use incular::prelude::*;
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

fn main() {
    let mut options = WindowOptions::new("Environment");
    options.initial_logical_size = Size::new(800.0, 620.0);
    let app =
        Application::new_with_options(options, |cx| {
            let ui = Ui::new(cx);
            let environment = cx.environment();
            let locale = environment
                .primary_locale()
                .map_or_else(|| "System default".into(), ToString::to_string);
            let insets = environment.safe_insets;

            let window = ui.stack([
                ui.fact(
                    "Logical size",
                    format!(
                        "{:.0} × {:.0}",
                        environment.viewport.width, environment.viewport.height
                    ),
                ),
                ui.fact(
                    "Physical size",
                    format!(
                        "{} × {} px",
                        environment.physical_width, environment.physical_height
                    ),
                ),
                ui.fact("Scale", format!("{:.2}×", environment.scale_factor)),
            ]);
            let preferences = ui.stack([
                ui.fact("Brightness", format!("{:?}", environment.brightness)),
                ui.fact("Text size", format!("{:.2}×", environment.text_scale)),
                ui.fact("Language", locale),
                ui.fact(
                    "Reading direction",
                    match environment.text_direction {
                        TextDirection::Ltr => "Left to right",
                        TextDirection::Rtl => "Right to left",
                    },
                ),
            ]);
            // `safe_area` keeps its child away from notches and system bars, and
            // here at least 16 px from the edge of the frame everywhere.
            let safe = cx.safe_area(
                SafeArea::new(ui.well(ui.fact(
                    "Left, top, right, bottom",
                    format!(
                        "{:.0}, {:.0}, {:.0}, {:.0}",
                        insets.left, insets.top, insets.right, insets.bottom
                    ),
                )))
                .minimum(EdgeInsets::all(16.0)),
            );
            ui.page(
            "Environment",
            "What the app knows about its window and its user.",
            [
                ui.pair(
                    ui.section("Window", "Updates while you resize.", window),
                    ui.section("Preferences", "From the settings of the system.", preferences),
                ),
                ui.section(
                    "Safe area",
                    "The blue frame is what notches, system bars and the minimum of 16 px take.",
                    DecoratedBox::new(safe)
                        .background(ui.colors.primary_container)
                        .radius(8.0),
                ),
            ],
        )
        })
        .expect("valid environment application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native environment application");
}
