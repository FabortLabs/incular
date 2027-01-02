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

incular::translations! {
    /// The texts of the app. It does not compile when a language lacks one.
    Texts, "lang", ["en", "fr", "ar"]
}

/// What a user may have set. The app has no text for the Canadian and
/// Egyptian variants, so ICU falls back to French and Arabic. Of Japanese it
/// has nothing, and the first language steps in.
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
    let choice = Signal::new(0_usize);

    let mut options = WindowOptions::new("Localization");
    options.initial_logical_size = Size::new(720.0, 760.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        ui.page(
            "Localization",
            "Texts, reading direction, numbers and dates that follow the language of the user.",
            [messages(&ui, &choice), formats(&ui)],
        )
    })
    .expect("valid localization application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native localization application");
}

fn messages(ui: &Ui, choice: &Signal<usize>) -> Widget {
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
    let texts = Texts::for_locale(&locale(tag));
    let shown = Texts::localize(Some(locale(tag)), {
        let ui = ui.clone();
        Builder::new(move |cx| {
            let texts = Texts::of(cx);
            let carts = [0, 1, 2, 5, 12].map(|count| ui.muted(texts.cart(count)).into());
            let lines = [ui.heading(texts.greeting("Ada")).into(), ui.stack(carts)];
            Align::new(AlignmentDirectional::CENTER_START, ui.stack(lines))
                .height_factor(1.0)
                .into()
        })
    });
    let direction = LocaleResolver::text_direction(texts.locale());
    ui.section(
        "Messages",
        "The app is translated to English, French and Arabic. Pick what the user prefers.",
        ui.stack([
            ui.flow(chips),
            ui.well(shown),
            ui.fact("Preferred", tag),
            ui.fact("Shown", texts.locale().to_string()),
            ui.fact("Reading direction", reading(direction)),
        ]),
    )
}

fn formats(ui: &Ui) -> Widget {
    let day = CalendarDate::new(2026, 8, 18).expect("a day");
    let noon = ClockTime::new(12, 0, 0).expect("a time");
    let mut rows = Vec::new();
    for (tag, name) in FORMATTED {
        // `cx.formats()` gives those of the user.
        let locale = locale(tag);
        let formats = Formats::for_locale(&locale, false);
        let number = [formats.number(1_000_007), formats.percent(0.125, 1)].join("   ");
        let date = [formats.date(day, DateStyle::Full), formats.time(noon)].join("   ");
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
        "The same numbers, day and time in five languages.",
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
