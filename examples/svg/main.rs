//! SVG pictures: sharp at any size, in their own colors or the app's.

use incular::prelude::*;
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const ROCKET: &str = include_str!("pictures/rocket.svg");
const BADGE: &str = include_str!("pictures/badge.svg");
const EVENING: &str = include_str!("pictures/evening.svg");

fn main() {
    let mut options = WindowOptions::new("SVG pictures");
    options.initial_logical_size = Size::new(800.0, 820.0);
    let app = Application::new_with_options(options, |cx| {
        let ui = Ui::new(cx);
        let sizes = [24.0, 48.0, 96.0, 144.0].map(|side| Svg::text(BADGE).size(side).into());
        let accent = ui.colors.primary;
        let colors = [
            // `currentColor` in the file is the icon color of the app.
            ("Theme", Svg::text(ROCKET)),
            ("One color", Svg::text(ROCKET).current_color(accent)),
            ("Own colors", Svg::text(BADGE)),
            ("Tinted", Svg::text(BADGE).color(accent)),
        ]
        .map(|(name, picture)| {
            Column::new([picture.size(56.0).into(), Widget::from(ui.muted(name))])
                .main_axis_size(MainAxisSize::Min)
                .spacing(8.0)
                .into()
        });
        ui.page(
            "SVG pictures",
            "Drawn as shapes, so they are sharp at any size.",
            [
                ui.section("Size", "One file at four sizes.", row(sizes)),
                ui.section(
                    "Color",
                    "Icons take the color of the app; any picture takes a tint.",
                    row(colors),
                ),
                ui.section(
                    "Fit",
                    "Gradients, a clip and a mask, as wide as there is room.",
                    ClipRRect::new(12.0, Svg::text(EVENING).height(200.0).fit(BoxFit::Cover)),
                ),
            ],
        )
    });
    let app = app.expect("build SVG app");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("run SVG example");
}

/// Side by side, and on more lines where there isn't room.
fn row(samples: [Widget; 4]) -> Widget {
    Wrap::new(samples)
        .spacing(32.0)
        .run_spacing(24.0)
        .cross_axis_alignment(WrapCrossAlignment::Center)
        .into()
}
