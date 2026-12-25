//! One preferred language, resolved against the ones the app has texts for,
//! and numbers and dates in every language ICU knows.

use incular::material::ChoiceChip;
use incular::prelude::*;
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

/// The texts of the app, in the languages it is translated to.
struct Catalog {
    supported: Vec<Locale>,
}

impl LocalizationCatalog for Catalog {
    fn supported_locales(&self) -> &[Locale] {
        &self.supported
    }

    fn message(&self, locale: &Locale, key: &str) -> Option<&str> {
        match (locale.to_string().as_str(), key) {
            ("en", "greeting") => Some("Welcome back"),
            ("fr", "greeting") => Some("Bon retour"),
            ("ar", "greeting") => Some("مرحبًا بعودتك"),
            _ => None,
        }
    }
}

/// What a user may have set. The app has no text for the Canadian and
/// Egyptian variants, so ICU falls back to French and Arabic. Of Japanese it
/// has nothing, and the first supported language steps in.
const PREFERRED: [(&str, &str); 4] = [
    ("fr-CA", "Français (Canada)"),
    ("ar-EG", "العربية (مصر)"),
    ("en-GB", "English (UK)"),
    ("ja", "日本語"),
];

const FORMATTED: [(&str, &str); 5] = [
    ("en", "English"),
    ("fr", "Français"),
    ("ar", "العربية"),
    ("bn", "বাংলা"),
    ("ja", "日本語"),
];

fn main() {
    let catalog = Catalog {
        supported: ["en", "fr", "ar"].map(locale).to_vec(),
    };
    let choice = Signal::new(0_usize);

    let mut options = WindowOptions::new("Localization");
    options.initial_logical_size = Size::new(720.0, 760.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        ui.page(
            "Localization",
            "Texts, reading direction, numbers and dates that follow the language of the user.",
            [messages(&ui, &catalog, &choice), formats(&ui)],
        )
    })
    .expect("valid localization application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native localization application");
}

fn messages(ui: &Ui, catalog: &Catalog, choice: &Signal<usize>) -> Widget {
    let selected = choice.get();
    let chips = PREFERRED.iter().enumerate().map(|(index, (_, name))| {
        let choice = choice.clone();
        ChoiceChip::new(*name, index == selected)
            .on_selected(move |_| {
                choice.set(index);
            })
            .into()
    });

    let (tag, _) = PREFERRED[selected];
    let preferred = [locale(tag)];
    let resolved = LocaleResolver::resolve(&preferred, catalog.supported_locales())
        .expect("the catalog supports a language");
    let greeting = LocaleResolver::resolve_message(&preferred, catalog, "greeting")
        .expect("every supported language has the text")
        .value
        .to_owned();
    let direction = LocaleResolver::text_direction(&resolved);
    let greeting = Directionality::new(
        direction,
        Align::new(AlignmentDirectional::CENTER_START, ui.heading(greeting)).height_factor(1.0),
    );
    ui.section(
        "Messages",
        "The app is translated to English, French and Arabic. Pick what the user prefers.",
        ui.stack([
            ui.flow(chips),
            ui.well(greeting),
            ui.fact("Preferred", tag),
            ui.fact("Shown", resolved.to_string()),
            ui.fact("Reading direction", reading(direction)),
        ]),
    )
}

fn formats(ui: &Ui) -> Widget {
    let mut rows = Vec::new();
    for (tag, name) in FORMATTED {
        let locale = locale(tag);
        let number =
            LocaleResolver::format_integer(&locale, 1_000_007).expect("ICU's data for numbers");
        let date =
            LocaleResolver::format_iso_date(&locale, 2026, 8, 18).expect("ICU's data for dates");
        let direction = LocaleResolver::text_direction(&locale);
        if !rows.is_empty() {
            rows.push(ui.divider());
        }
        let name = Column::new([ui.strong(name), ui.muted(reading(direction))])
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Start);
        // Arabic dates only read correctly in their own direction.
        let date = Directionality::new(direction, ui.muted(date));
        let values = Column::new([ui.strong(number).into(), Widget::from(date)])
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::End);
        rows.push(
            Row::new([Expanded::new(name).into(), Widget::from(values)])
                .spacing(16.0)
                .into(),
        );
    }
    ui.section(
        "Numbers and dates",
        "The same number and the same day in five languages.",
        ui.stack(rows),
    )
}

fn locale(tag: &str) -> Locale {
    tag.parse().expect("a valid language tag")
}

fn reading(direction: TextDirection) -> &'static str {
    match direction {
        TextDirection::Ltr => "Left to right",
        TextDirection::Rtl => "Right to left",
    }
}
