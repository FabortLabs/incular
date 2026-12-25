//! What the neutral widgets do when nothing is set: how large they become,
//! where they put a child, and what they paint, which is nothing. The colors
//! on this page are set by the example to make the boxes visible.

#[cfg(feature = "material")]
use incular::material_prelude::RawMaterialButton;
use incular::prelude::*;
use plain::Plain;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "../ui/plain.rs"]
mod plain;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;

fn main() {
    let mut options = WindowOptions::new("Widget defaults");
    options.initial_logical_size = Size::new(800.0, 760.0);
    let app = Application::new_with_options(options, |cx| {
        let look = Plain::new(cx);
        let content = Column::new([
            look.heading("Widget defaults").into(),
            look.note("How the neutral widgets behave before you style them.")
                .into(),
            SizedBox::new().height(8.0).into(),
            container(look),
            boxes(look),
            align(look),
            action_surface(look),
        ])
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .spacing(16.0);
        let page = ConstrainedBox::new(
            Constraints::new(0.0, 880.0, 0.0, f32::INFINITY),
            Padding::new(look.margins(), content),
        );
        look.app(SingleChildScrollView::new(
            Align::new(Alignment::TOP_CENTER, page).height_factor(1.0),
        ))
    })
    .expect("valid Core Widget Defaults application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native Core Widget Defaults application");
}

fn container(look: Plain) -> Widget {
    look.section(
        "Container",
        "Takes the whole width it is offered and paints nothing of its own.",
        // The builder and the fluent API make the same widget.
        Container::builder()
            .height(60.0)
            .color(look.fill)
            .alignment(Alignment::CENTER)
            .child(look.note("Full width, child in the center"))
            .build(),
    )
}

fn boxes(look: Plain) -> Widget {
    let filled = |text: &str| {
        Container::new()
            .color(look.fill)
            .alignment(Alignment::CENTER)
            .child(look.note(text))
    };
    look.section(
        "SizedBox and ConstrainedBox",
        "One sets the size, the other only its limits. This child grows to the upper one.",
        Row::new([
            SizedBox::new()
                .width(120.0)
                .height(40.0)
                .child(filled("120 × 40"))
                .into(),
            Widget::from(ConstrainedBox::new(
                Constraints::new(80.0, 160.0, 40.0, 40.0),
                filled("80 to 160 wide"),
            )),
        ])
        .spacing(12.0),
    )
}

fn align(look: Plain) -> Widget {
    look.section(
        "Align and Center",
        "Fill the height of this row and place the child in it.",
        Container::new().height(88.0).color(look.fill).child(
            Row::new([
                Align::new(Alignment::TOP_LEFT, look.note("TOP_LEFT")).into(),
                Widget::from(Center::new(look.note("Center"))),
                Align::new(Alignment::BOTTOM_RIGHT, look.note("BOTTOM_RIGHT")).into(),
            ])
            .main_axis_alignment(MainAxisAlignment::SpaceBetween),
        ),
    )
}

/// The lowest Material layer, present when the optional feature is on.
#[cfg(feature = "material")]
fn action_surface(look: Plain) -> Widget {
    look.section(
        "RawMaterialButton",
        "Adds the press, the focus and the semantics. Color and padding come from its child.",
        Row::new([
            RawMaterialButton::with_child(look.button_face("A styled Container", true))
                .on_click(|| println!("Material action surface clicked!")),
        ]),
    )
}

#[cfg(not(feature = "material"))]
fn action_surface(look: Plain) -> Widget {
    look.section(
        "RawMaterialButton",
        "Turn the material feature on to see the lowest layer of its buttons.",
        SizedBox::shrink(),
    )
}
