//! Text shaping, font fallback and glyph quality from 12 to 56 pixels.

use incular::prelude::*;
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const SIZES: [(f32, &str); 7] = [
    (12.0, "H E F   O C S G   A V W M   0123456789"),
    (14.0, "The quick brown fox jumps over the lazy dog."),
    (16.0, "H E F   O C S G   A V W M"),
    (20.0, "Smooth grayscale coverage"),
    (28.0, "Curves O C S G, diagonals A V W M"),
    (40.0, "Incular text"),
    (56.0, "AVOCS"),
];

const SCRIPTS: [(&str, &str); 8] = [
    ("Latin", "café, naïve, Straße"),
    ("Greek", "Ελληνικά"),
    ("Cyrillic", "Привет"),
    ("Hebrew", "שלום"),
    ("Arabic", "مرحبا"),
    ("Devanagari", "नमस्ते"),
    ("Thai", "สวัสดี"),
    ("Japanese and emoji", "日本語 世界 🙂"),
];

fn main() {
    let mut options = WindowOptions::new("Typography");
    options.initial_logical_size = Size::new(880.0, 760.0);
    let app = Application::new_with_options(options, |cx| {
        let ui = Ui::new(cx);
        ui.page(
            "Typography",
            "Small text wraps in logical pixels; the glyph cache uses physical ones.",
            [sizes(&ui), scripts(&ui), inverted(&ui)],
        )
    })
    .expect("valid typography application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native typography application");
}

/// A sample with nothing but a size and a color set, beside its label.
fn sample(ui: &Ui, label: String, text: &str, size: f32) -> Widget {
    let sample = Text::new(text).style(TextStyle {
        inherit: false,
        size,
        color: ui.colors.on_surface,
        ..TextStyle::default()
    });
    if ui.compact {
        return Column::new([ui.label(label), sample])
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .into();
    }
    Row::new([
        SizedBox::new().width(140.0).child(ui.label(label)).into(),
        Widget::from(Expanded::new(sample)),
    ])
    .into()
}

fn sizes(ui: &Ui) -> Widget {
    ui.section(
        "Sizes",
        "Straight stems, curves and diagonals at every size.",
        ui.stack(SIZES.map(|(size, text)| sample(ui, format!("{size} px"), text, size))),
    )
}

fn scripts(ui: &Ui) -> Widget {
    ui.section(
        "Scripts",
        "Fonts for other scripts are found by themselves.",
        ui.stack(SCRIPTS.map(|(name, text)| sample(ui, name.to_owned(), text, 20.0))),
    )
}

fn inverted(ui: &Ui) -> Widget {
    let line = |text: &str, background, color| {
        DecoratedBox::new(Padding::all(
            16.0,
            Text::new(text).style(ui::style(18.0, FontWeight::W400, color)),
        ))
        .background(background)
        .radius(8.0)
        .into()
    };
    let ink = Color::rgba(25, 30, 40, 255);
    ui.section(
        "Contrast",
        "The same weight on light and on dark.",
        ui.stack([
            line(
                "Dark text on a light rectangle",
                Color::rgba(240, 242, 246, 255),
                ink,
            ),
            line(
                "Light text on a dark rectangle",
                ink,
                Color::rgba(240, 242, 246, 255),
            ),
        ]),
    )
}
