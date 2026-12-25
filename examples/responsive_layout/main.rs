//! Constraints, insets, alignment and wrapping at work: resize the window and
//! watch the swatches reflow, the picture keep its shape and the text column
//! stop growing.

use incular::prelude::*;
use ui::{AMBER, BLUE, GREEN, ROSE, TEAL, Ui};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

fn main() {
    let app = Application::new(move |cx| {
        let ui = Ui::new(cx);
        let width = cx.viewport().width;
        ui.page(
            "Responsive layout",
            "Resize the window to see how each part adapts.",
            [swatches(&ui), picture(&ui), values(&ui, width)],
        )
    })
    .expect("valid responsive layout application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native responsive layout application");
}

fn swatches(ui: &Ui) -> Widget {
    let swatch = |(name, color): (&str, Color)| {
        ConstrainedBox::new(
            Constraints::tight(Size::new(112.0, 56.0)),
            DecoratedBox::new(Center::new(ui.strong(name).color(Color::WHITE)))
                .background(color)
                .radius(8.0),
        )
    };
    ui.section(
        "Wrap",
        "Swatches of a fixed size move to the next line when the row is full.",
        Wrap::new(
            [
                ("Blue", BLUE),
                ("Teal", TEAL),
                ("Amber", AMBER),
                ("Rose", ROSE),
                ("Green", GREEN),
            ]
            .map(swatch),
        )
        .spacing(12.0)
        .run_spacing(12.0),
    )
}

fn picture(ui: &Ui) -> Widget {
    let caption = Padding::all(
        16.0,
        ui.strong("90% wide, always 16 : 9").color(Color::WHITE),
    );
    let gradient = LinearGradient {
        start: Offset::ZERO,
        end: Offset::new(640.0, 360.0),
        stops: GradientStops::new(vec![
            GradientStop {
                offset: 0.0,
                color: Color::rgba(34, 74, 180, 255),
            },
            GradientStop {
                offset: 1.0,
                color: Color::rgba(18, 122, 140, 255),
            },
        ]),
        tile_mode: Default::default(),
    };
    ui.section(
        "FractionallySizedBox, AspectRatio and Align",
        "The caption stays in the corner of a picture that keeps its shape.",
        FractionallySizedBox::new(AspectRatio::new(
            16.0 / 9.0,
            DecoratedBox::new(Align::new(Alignment::BOTTOM_RIGHT, caption))
                .background(gradient)
                .radius(12.0),
        ))
        .width_factor(0.9),
    )
}

fn values(ui: &Ui, width: f32) -> Widget {
    let cells: Vec<Widget> = [
        ("Window", format!("{width:.0} px wide")),
        ("Constraints", "At most 880 px for the column".to_owned()),
        (
            "Insets",
            if ui.compact {
                "16 px at the sides, 24 px above".to_owned()
            } else {
                "32 px at the sides, 40 px above".to_owned()
            },
        ),
        ("Alignment", "Bottom right for the caption".to_owned()),
    ]
    .into_iter()
    .flat_map(|(name, value)| [ui.muted(name).into(), ui.body(value).into()])
    .collect();
    ui.section(
        "Table",
        "The values this window uses right now.",
        Table::new(2, cells).column_spacing(24.0).row_spacing(10.0),
    )
}
