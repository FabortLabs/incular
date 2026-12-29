//! The neutral building blocks: text, containers and constraints, a split
//! view, and buttons from the optional controls and Material features. Turn
//! those features off and the page still builds.

#[cfg(feature = "controls")]
use incular::controls_prelude::PrimaryButton;
#[cfg(feature = "material")]
use incular::material_prelude::RawMaterialButton;
use incular::prelude::*;
use incular::widgets::internal::SplitView;
use plain::{Plain, style};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "../ui/plain.rs"]
mod plain;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;

fn main() {
    let mut options = WindowOptions::new("Widget basics");
    options.initial_logical_size = Size::new(900.0, 640.0);
    let app = Application::new_with_options(options, |cx| {
        let look = Plain::new(cx);
        let content = look.app(panes(look));
        #[cfg(feature = "controls")]
        let content = incular::controls::ControlThemeScope::new(controls(cx), content).into();
        content
    })
    .expect("valid basics app");

    example_support::spawn_if_requested(app.simulation(), simulations::run);
    if let Err(err) = incular::run(app) {
        eprintln!("Error running widget basics example: {err:?}");
    }
}

/// The accent of the page for the buttons that come from the controls.
#[cfg(feature = "controls")]
fn controls(cx: &BuildContext) -> incular::controls::ControlTheme {
    use incular::controls::ControlTheme;
    let look = Plain::new(cx);
    let mut theme = match plain::brightness(cx) {
        Brightness::Light => ControlTheme::light(),
        Brightness::Dark => ControlTheme::dark(),
    };
    theme.colors.accent = look.accent;
    theme.colors.accent_hover = look.accent.lerp(&look.ink, 0.12);
    theme.colors.accent_active = look.accent.lerp(&look.ink, 0.24);
    theme.colors.accent_foreground = look.on_accent;
    theme
}

fn panes(look: Plain) -> Widget {
    let main = SingleChildScrollView::new(Padding::new(look.margins(), samples(look)));
    if look.compact {
        return main.into();
    }
    let side = Container::new()
        .padding(EdgeInsets::symmetric(24.0, 44.0))
        .color(look.surface)
        .alignment(Alignment::TOP_LEFT)
        .child(outline(look));
    SplitView::horizontal(main, side)
        .second_extent(280.0)
        .divider_thickness(1.0)
        .divider_color(look.line)
        .into()
}

/// The fixed pane at the side.
fn outline(look: Plain) -> Widget {
    let part = |name: &str, note: &str| {
        Column::new([look.body(name), look.note(note)])
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .into()
    };
    Column::new([
        Widget::from(look.title("This pane")),
        part(
            "SplitView",
            "It stays 280 px wide; the other pane takes the rest.",
        ),
        part("Container", "Color, padding and alignment of the pane."),
        part("Column", "The lines you read, 16 px apart."),
    ])
    .main_axis_size(MainAxisSize::Min)
    .cross_axis_alignment(CrossAxisAlignment::Start)
    .spacing(16.0)
    .into()
}

fn samples(look: Plain) -> Widget {
    let lines = Text::new(
        "Each line is one and a half times as tall as its letters.\n\
         So the lines keep their distance\n\
         and never overlap.",
    )
    .style(style(14.0, FontWeight::W400, look.ink).line_height_multiplier(1.5));

    // A typed Container can hold text, a control and a Material widget: every
    // child is just a `Widget`.
    let composition = Container::builder()
        .padding(EdgeInsets::all(16.0))
        .color(look.canvas)
        .child(
            Column::builder()
                .children(vec![
                    look.body("Container::builder()").into(),
                    control_button(look),
                    material_button(look),
                ])
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Start)
                .spacing(10.0)
                .build(),
        )
        .build();

    Column::new([
        look.heading("Widget basics").into(),
        look.note("Everything here is a neutral widget unless its label says otherwise.")
            .into(),
        SizedBox::new().height(8.0).into(),
        look.section(
            "Buttons",
            "One takes the size of its text, the other wraps a styled container.",
            Wrap::new([neutral_button(look), styled_button(look)])
                .spacing(12.0)
                .run_spacing(12.0)
                .cross_axis_alignment(WrapCrossAlignment::Center),
        ),
        look.section("Line height", "A multiplier of the font size.", lines),
        look.section(
            "Composition",
            "Widgets of every layer in one container.",
            composition,
        ),
    ])
    .main_axis_size(MainAxisSize::Min)
    .cross_axis_alignment(CrossAxisAlignment::Stretch)
    .spacing(14.0)
    .into()
}

#[cfg(feature = "material")]
fn raw_button(child: impl Into<Widget>, message: &'static str) -> Widget {
    RawMaterialButton::with_child(child)
        .on_click(move || println!("{message}"))
        .into()
}

#[cfg(feature = "material")]
fn neutral_button(look: Plain) -> Widget {
    raw_button(
        look.body("Neutral Button (Unstyled)"),
        "Clicked unstyled button",
    )
}

#[cfg(all(not(feature = "material"), feature = "controls"))]
fn neutral_button(_: Plain) -> Widget {
    PrimaryButton::builder()
        .label("Neutral Button (Control)")
        .on_click(|| println!("Clicked control button"))
        .build()
        .into()
}

#[cfg(not(any(feature = "material", feature = "controls")))]
fn neutral_button(look: Plain) -> Widget {
    look.note("Neutral Button (optional features disabled)")
        .into()
}

#[cfg(feature = "material")]
fn styled_button(look: Plain) -> Widget {
    raw_button(
        look.button_face("Styled Action Button", true),
        "Clicked styled action button",
    )
}

#[cfg(all(not(feature = "material"), feature = "controls"))]
fn styled_button(look: Plain) -> Widget {
    PrimaryButton::builder()
        .child(look.button_face("Styled Action Button", true))
        .on_click(|| println!("Clicked styled control button"))
        .build()
        .into()
}

#[cfg(not(any(feature = "material", feature = "controls")))]
fn styled_button(look: Plain) -> Widget {
    look.button_face("Styled Action Button", true).into()
}

#[cfg(feature = "controls")]
fn control_button(look: Plain) -> Widget {
    PrimaryButton::builder()
        .child(Text::new("Typed control button").style(style(
            13.0,
            FontWeight::W500,
            look.on_accent,
        )))
        .on_click(|| println!("Clicked typed control button"))
        .build()
        .into()
}

#[cfg(not(feature = "controls"))]
fn control_button(look: Plain) -> Widget {
    look.note("Controls feature disabled").into()
}

#[cfg(feature = "material")]
fn material_button(look: Plain) -> Widget {
    raw_button(
        look.body("Raw Material action"),
        "Clicked raw Material action",
    )
}

#[cfg(not(feature = "material"))]
fn material_button(look: Plain) -> Widget {
    look.note("Material feature disabled").into()
}
