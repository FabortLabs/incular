//! Numbers, dates and times of many locales. What they show is what a browser
//! shows for the same locale, but where noted.

use std::rc::Rc;

use incular_config::{
    CalendarDate, ClockTime, DateStyle, Formats, Locale, MessageNumber, PluralForms,
};

fn locale(tag: &str) -> Locale {
    tag.parse().expect("a language tag")
}

fn formats(tag: &str) -> Rc<Formats> {
    Formats::for_locale(&locale(tag), false)
}

fn day() -> CalendarDate {
    CalendarDate::new(2026, 8, 18).expect("a day")
}

/// Shows the spaces and marks that look like others or like nothing.
fn visible(text: &str) -> String {
    let marks = [
        ('\u{a0}', "~"),
        ('\u{202f}', "^"),
        ('\u{200e}', "<L>"),
        ('\u{61c}', "<A>"),
    ];
    marks.iter().fold(text.to_owned(), |text, (mark, name)| {
        text.replace(*mark, name)
    })
}

#[test]
fn numbers_have_the_digits_and_separators_of_the_locale() {
    let number = |tag: &str| visible(&formats(tag).number(1_234_567.5));
    assert_eq!(number("en"), "1,234,567.5");
    assert_eq!(number("en-IN"), "12,34,567.5");
    assert_eq!(number("de"), "1.234.567,5");
    assert_eq!(number("sv"), "1~234~567,5");
    assert_eq!(number("ar-EG"), "١٬٢٣٤٬٥٦٧٫٥");
    assert_eq!(formats("en").number(-7_i64), "-7");
}

#[test]
fn decimals_have_the_digits_that_were_asked_for() {
    let english = formats("en");
    assert_eq!(english.decimal(1234.5, 2), "1,234.50");
    assert_eq!(english.decimal(1234.5, 0), "1,235");
    assert_eq!(english.decimal(0.5, 3), "0.500");
    // As written, not as the nearest float, which is a little less.
    assert_eq!(english.decimal(1.005, 2), "1.01");
    assert_eq!(english.decimal(-2.675, 2), "-2.68");
    assert_eq!(english.decimal(-0.001, 2), "0.00");
    assert_eq!(english.decimal(1e21, 1), "1,000,000,000,000,000,000,000.0");
    assert_eq!(english.decimal(f64::NAN, 2), "NaN");
    assert_eq!(formats("fr").decimal(5.5, 2), "5,50");
}

#[test]
fn a_percent_sign_goes_where_the_locale_has_it() {
    let percent = |tag: &str| visible(&formats(tag).percent(-0.125, 1));
    for (tag, shown) in [
        ("en", "-12.5%"),
        ("en-DE", "-12,5~%"),
        ("de", "-12,5~%"),
        ("de-CH", "-12.5%"),
        ("fr", "-12,5~%"),
        ("fr-CH", "-12,5%"),
        ("es", "-12,5~%"),
        ("es-MX", "-12.5%"),
        ("es-419", "-12.5%"),
        ("oc", "-12,5^%"),
        ("pt-BR", "-12,5%"),
        ("tr", "-%12,5"),
        ("eu", "−%~12,5"),
        ("ar", "<L>-12.5<L>%<L>"),
        ("ar-EG", "<A>-١٢٫٥٪<A>"),
        ("fa", "<L>−۱۲٫۵٪"),
        ("ja", "-12.5%"),
    ] {
        assert_eq!(percent(tag), shown, "{tag}");
    }
    let english = formats("en");
    assert_eq!(english.percent(0.0, 0), "0%");
    assert_eq!(english.percent(0.0712, 1), "7.1%");
    assert_eq!(english.percent(0.145, 0), "15%");
    assert_eq!(english.percent(12.0, 0), "1,200%");
}

#[test]
fn plurals_and_ranks_go_by_the_rules_of_the_language() {
    let english = formats("en");
    let files = PluralForms {
        one: Some("# file"),
        other: "# files",
        ..PluralForms::default()
    };
    assert_eq!(english.plural(1, files), "1 file");
    assert_eq!(english.plural(1200, files), "1,200 files");
    assert_eq!(
        english.plural(MessageNumber::with_digits(1.0, 1), files),
        "1.0 files"
    );
    let ranks = PluralForms {
        one: Some("#st"),
        two: Some("#nd"),
        few: Some("#rd"),
        other: "#th",
        ..PluralForms::default()
    };
    let shown = [1, 2, 3, 4, 11, 12, 13, 21, 102, 1003].map(|rank| english.ordinal(rank, ranks));
    assert_eq!(
        shown.join(" "),
        "1st 2nd 3rd 4th 11th 12th 13th 21st 102nd 1,003rd"
    );
    let polish = PluralForms {
        one: Some("# plik"),
        few: Some("# pliki"),
        many: Some("# plików"),
        other: "# pliku",
        ..PluralForms::default()
    };
    let shown = [1, 3, 5, 22].map(|count| formats("pl").plural(count, polish));
    assert_eq!(shown.join(", "), "1 plik, 3 pliki, 5 plików, 22 pliki");
}

#[test]
fn dates_come_in_four_lengths() {
    let styles = [
        DateStyle::Short,
        DateStyle::Medium,
        DateStyle::Long,
        DateStyle::Full,
    ];
    let dates = |tag: &str| styles.map(|style| visible(&formats(tag).date(day(), style)));
    assert_eq!(
        dates("en"),
        [
            "8/18/26",
            "Aug 18, 2026",
            "August 18, 2026",
            "Tuesday, August 18, 2026"
        ]
    );
    assert_eq!(
        dates("en-GB"),
        [
            "18/08/2026",
            "18 Aug 2026",
            "18 August 2026",
            "Tuesday, 18 August 2026"
        ]
    );
    assert_eq!(
        dates("de"),
        [
            "18.08.26",
            "18.08.2026",
            "18. August 2026",
            "Dienstag, 18. August 2026"
        ]
    );
    assert_eq!(
        dates("ja"),
        [
            "2026/08/18",
            "2026/08/18",
            "2026年8月18日",
            "2026年8月18日火曜日"
        ]
    );
}

#[test]
fn a_month_and_a_weekday_stand_alone() {
    let parts = |tag: &str| {
        let formats = formats(tag);
        [
            formats.month_year(day()),
            formats.weekday(day()),
            formats.short_weekday(day()),
        ]
    };
    assert_eq!(parts("en"), ["August 2026", "Tuesday", "Tue"]);
    assert_eq!(parts("fr"), ["août 2026", "mardi", "mar."]);
    assert_eq!(parts("zh"), ["2026年8月", "星期二", "周二"]);
}

#[test]
fn a_date_is_in_the_calendar_of_the_locale() {
    let date = |tag: &str| formats(tag).date(day(), DateStyle::Long);
    assert_eq!(date("th"), "18 สิงหาคม 2569");
    assert_eq!(date("th-u-ca-gregory"), "18 สิงหาคม ค.ศ. 2026");
    assert_eq!(date("fa"), "۲۷ مرداد ۱۴۰۵");
}

#[test]
fn the_clock_is_the_locales_or_has_24_hours() {
    let time = ClockTime::new(14, 5, 9).expect("a time");
    let midnight = ClockTime::new(0, 30, 0).expect("a time");
    let shown = |tag: &str, always| {
        let formats = Formats::for_locale(&locale(tag), always);
        [
            visible(&formats.time(time)),
            visible(&formats.time(midnight)),
            visible(&formats.time_with_seconds(time)),
        ]
    };
    assert_eq!(shown("en-US", false), ["2:05^PM", "12:30^AM", "2:05:09^PM"]);
    assert_eq!(shown("en-US", true), ["14:05", "00:30", "14:05:09"]);
    assert_eq!(shown("de", false), ["14:05", "00:30", "14:05:09"]);
    assert_eq!(shown("de-u-hc-h12", false)[0], "2:05^PM");
}

#[test]
fn a_date_and_a_time_exist() {
    assert_eq!(CalendarDate::new(2026, 2, 30), None);
    assert_eq!(CalendarDate::new(2026, 13, 1), None);
    assert_eq!(CalendarDate::new(2026, 1, 0), None);
    assert!(CalendarDate::new(2028, 2, 29).is_some());
    assert_eq!(ClockTime::new(24, 0, 0), None);
    assert_eq!(ClockTime::new(0, 60, 0), None);
    assert_eq!(day().to_string(), "2026-08-18");
    assert_eq!((day().year(), day().month(), day().day()), (2026, 8, 18));
    let time = ClockTime::new(7, 5, 0).expect("a time");
    assert_eq!(time.to_string(), "07:05:00");
    assert_eq!((time.hour(), time.minute(), time.second()), (7, 5, 0));
}

#[test]
fn formatters_are_kept() {
    let first = formats("nl");
    assert!(Rc::ptr_eq(&first, &formats("nl")));
    assert!(!Rc::ptr_eq(
        &first,
        &Formats::for_locale(&locale("nl"), true)
    ));
    // One that is in use stays, and the oldest of many goes.
    for tag in ["en", "de", "fr", "it", "es", "pt", "ja"] {
        let _ = formats(tag);
        assert!(Rc::ptr_eq(&first, &formats("nl")));
    }
    for tag in ["sv", "da", "nb", "fi", "pl", "cs", "sk", "hu"] {
        let _ = formats(tag);
    }
    assert!(!Rc::ptr_eq(&first, &formats("nl")));
}

#[test]
fn the_user_decides_the_region_and_the_application_the_language() {
    let user = |chosen: Option<&str>, system: &[&str]| {
        let system: Vec<_> = system.iter().map(|tag| locale(tag)).collect();
        let formats = Formats::for_user(chosen.map(locale), &system, false);
        formats.locale().to_string()
    };
    assert_eq!(user(None, &["de-AT", "en-US"]), "de-AT");
    assert_eq!(user(None, &[]), "en-US");
    assert_eq!(user(Some("es"), &["en-GB", "es-MX"]), "es-MX");
    assert_eq!(user(Some("es-ES"), &["es-MX"]), "es-ES");
    assert_eq!(user(Some("fr"), &["de-AT"]), "fr");
}
