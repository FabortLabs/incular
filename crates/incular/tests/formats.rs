//! `cx.formats()`: numbers, dates and times in a build.

use std::{cell::RefCell, rc::Rc};

use incular::{material::MaterialApp, prelude::*, widgets::Builder};

type Seen = Rc<RefCell<Vec<String>>>;

fn locale(tag: &str) -> Locale {
    tag.parse().expect("a language tag")
}

fn shown(formats: &Formats) -> String {
    let day = CalendarDate::new(2026, 8, 18).expect("a day");
    let time = ClockTime::new(14, 5, 0).expect("a time");
    let line = [
        formats.decimal(1234.5, 1),
        formats.date(day, DateStyle::Short),
        formats.time(time),
    ];
    line.join("; ").replace('\u{202f}', " ")
}

/// Runs frames of `root`, each after a change to what the system reports.
fn run(
    root: impl Fn(&mut incular::runtime::BuildContext) -> Widget + 'static,
    changes: &[fn(&mut RuntimeEnvironment)],
) {
    let app = Application::new(root).expect("application");
    let mut runtime = app.into_runtime();
    for change in changes {
        let mut environment = runtime.environment().clone();
        change(&mut environment);
        runtime.set_environment(environment);
        let view = Constraints::tight(Size::new(100., 100.));
        runtime.run_frame(view).expect("frame");
    }
}

/// Notes what every build of it shows.
fn reader(seen: &Seen) -> Widget {
    let seen = seen.clone();
    Builder::new(move |context| {
        seen.borrow_mut().push(shown(&context.formats()));
        SizedBox::new().into()
    })
    .into()
}

const CHANGES: [fn(&mut RuntimeEnvironment); 4] = [
    |environment| environment.locales = vec![locale("en-US")],
    |environment| environment.always_use_24_hour_format = true,
    |environment| environment.high_contrast = true,
    |environment| environment.locales = vec![locale("de-AT"), locale("en-US")],
];

const SHOWN: [&str; 3] = [
    "1,234.5; 8/18/26; 2:05 PM",
    "1,234.5; 8/18/26; 14:05",
    "1\u{a0}234,5; 18.08.26; 14:05",
];

#[test]
fn a_builder_follows_the_language_and_the_clock_of_the_user() {
    let seen = Seen::default();
    let page = seen.clone();
    run(move |_| reader(&page), &CHANGES);
    assert_eq!(
        *seen.borrow(),
        SHOWN,
        "and does not build for another change"
    );
}

#[test]
fn the_root_follows_them_as_well() {
    let seen = Seen::default();
    let page = seen.clone();
    let root = move |cx: &mut incular::runtime::BuildContext| {
        page.borrow_mut().push(shown(&cx.formats()));
        SizedBox::new().into()
    };
    run(root, &CHANGES);
    // The application may build before the system reports anything.
    let mut seen = seen.take();
    seen.dedup();
    assert_eq!(seen, SHOWN);
}

#[test]
fn the_language_of_the_application_comes_first() {
    let seen = Seen::default();
    let page = seen.clone();
    let root = move |_: &mut incular::runtime::BuildContext| {
        MaterialApp::new(reader(&page))
            .supported_locales([locale("en"), locale("es")])
            .into()
    };
    run(
        root,
        &[
            |environment| environment.locales = vec![locale("es-MX")],
            |environment| environment.locales = vec![locale("es-ES")],
            |environment| environment.locales = vec![locale("ja-JP")],
        ],
    );
    let mut seen = seen.take();
    seen.dedup();
    assert_eq!(
        seen,
        [
            "1,234.5; 18/08/26; 02:05 p.m.",
            "1234,5; 18/8/26; 14:05",
            "1,234.5; 8/18/26; 2:05 PM",
        ]
    );
}
