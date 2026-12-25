//! A declarative native counter: no element IDs, action IDs, or runtime wiring.
#[cfg(feature = "controls")]
use incular::controls::ButtonStyle;
#[cfg(all(not(feature = "material"), feature = "controls"))]
use incular::controls::PrimaryButton as FilledButton;
#[cfg(feature = "material")]
use incular::material::FilledButton;
use incular::prelude::*;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;

#[cfg(feature = "controls")]
const ACCENT: Color = Color::rgba(43, 98, 227, 255);
/// The page, the text and the secondary text.
const LIGHT: [Color; 3] = [
    Color::WHITE,
    Color::rgba(24, 26, 31, 255),
    Color::rgba(95, 102, 115, 255),
];
const DARK: [Color; 3] = [
    Color::rgba(25, 26, 30, 255),
    Color::rgba(236, 237, 240, 255),
    Color::rgba(155, 161, 174, 255),
];

// Material and Incular's own controls share this button's name and style.
#[cfg(feature = "controls")]
fn increment_button(on_click: impl Fn() + 'static) -> Widget {
    FilledButton::new("Increment")
        .style(
            ButtonStyle::new()
                .background(ACCENT)
                .shape(BorderRadius::circular(8.0)),
        )
        .on_click(on_click)
        .into()
}

#[cfg(not(feature = "controls"))]
fn increment_button(on_click: impl Fn() + 'static) -> Widget {
    GestureDetector::new(Text::new("Increment"))
        .on_tap(on_click)
        .into()
}

fn main() {
    let mut options = WindowOptions::new("Counter");
    options.initial_logical_size = Size::new(440.0, 280.0);
    // State lives outside the build closure and survives every rebuild.
    let count = Signal::new(0_u32);
    let app = Application::new_with_options(options, move |cx| -> Widget {
        let [page, ink, muted] = match cx.brightness() {
            Brightness::Light => LIGHT,
            Brightness::Dark => DARK,
        };
        let clicks = count.clone();
        // Reading the signal subscribes this build to it.
        let content = Column::builder()
            .children(vec![
                Text::new("Incular Counter")
                    .style(TextStyle::new().font_size(14.0).color(muted))
                    .into(),
                Text::new(count.get().to_string())
                    .style(TextStyle::new().font_size(64.0).bold().color(ink))
                    .into(),
                increment_button(move || clicks.update(|count| *count += 1)),
            ])
            .main_axis_size(MainAxisSize::Min)
            .spacing(12.0)
            .build();
        let window = Container::builder()
            .alignment(Alignment::CENTER)
            .color(page)
            .child(content)
            .build();
        Directionality::new(TextDirection::Ltr, window).into()
    })
    .expect("valid application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native counter application");
}
