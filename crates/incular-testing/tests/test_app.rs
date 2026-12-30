use incular_config::{Brightness, TargetPlatform};
use incular_controls::PrimaryButton;
use incular_core::{
    Code, Color,
    time::{self, Duration},
};
use incular_runtime::{BuildContext, Signal};
use incular_testing::{PictureCheck, TestApp};
use incular_text::TextEditingController;
use incular_widgets::{AnimatedOpacity, ColoredBox, Column, EditableText, SizedBox, Text, Widget};
use std::{cell::Cell, panic::AssertUnwindSafe, rc::Rc};

fn message(run: impl FnOnce()) -> String {
    let panic = std::panic::catch_unwind(AssertUnwindSafe(run)).expect_err("this must panic");
    panic
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned()))
        .expect("a panic message")
}

#[test]
fn a_tap_reaches_the_widget_with_the_label() {
    let count = Signal::new(0);
    let state = count.clone();
    let mut app = TestApp::new(move |_| {
        let clicks = state.clone();
        let children: Vec<Widget> = vec![
            Text::new(format!("Count: {}", state.get())).into(),
            PrimaryButton::new("Add")
                .on_click(move || clicks.update(|count| *count += 1))
                .into(),
        ];
        Column::new(children).into()
    })
    .size(200., 200.);
    app.tap("Add").tap("Add");
    assert_eq!(count.get_untracked(), 2);
    assert!(app.shows("Count: 2"));
    assert!(!app.shows("Count: 1"));
    let missing = message(|| {
        app.tap("Remove");
    });
    assert!(
        missing.contains("\"Remove\"") && missing.contains("Add"),
        "{missing}"
    );
}

#[test]
fn typing_goes_to_the_focused_field() {
    let controller = TextEditingController::new();
    let field = controller.clone();
    let mut app = TestApp::new(move |_| EditableText::new(field.clone()).autofocus(true).into())
        .size(200., 40.);
    app.type_text("Hello").press(Code::Backspace);
    assert_eq!(controller.text(), "Hell");
}

#[test]
fn time_passes_only_when_the_test_says_so() {
    let shown = Signal::new(false);
    let state = shown.clone();
    let mut app = TestApp::new(move |_| {
        AnimatedOpacity::new(
            if state.get() { 1. } else { 0. },
            Duration::from_millis(400),
            ColoredBox::new(Color::BLACK, SizedBox::new().width(10.).height(10.)),
        )
        .into()
    })
    .background(Color::TRANSPARENT);
    let alpha = |app: &mut TestApp| app.picture().pixels().pixels()[3];
    assert_eq!(alpha(&mut app), 0);
    shown.set(true);
    let start = time::now();
    app.advance(Duration::from_millis(200));
    assert!(time::now().duration_since(start) >= Duration::from_millis(200));
    let halfway = alpha(&mut app);
    assert!((20..235).contains(&halfway), "{halfway}");
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(alpha(&mut app), halfway);
    app.settle();
    assert_eq!(alpha(&mut app), 255);
}

#[test]
fn a_widget_alone_is_as_large_as_its_content() {
    let mut app = TestApp::new(|_| SizedBox::new().width(30.).height(12.).into()).scale(2.);
    let picture = app.picture();
    let pixels = picture.pixels();
    assert_eq!((pixels.width(), pixels.height()), (60, 24));
    // The window's own color shows where the app paints nothing.
    assert_eq!(pixels.pixels()[..4], [0, 0, 0, 255]);
}

#[test]
fn the_app_sees_the_settings_of_the_test() {
    let seen = Rc::new(Cell::new((Brightness::Light, TargetPlatform::Windows)));
    let report = seen.clone();
    let mut app = TestApp::new(move |cx: &mut BuildContext| {
        report.set((cx.brightness(), TargetPlatform::current()));
        SizedBox::new().width(10.).height(10.).into()
    })
    .platform(TargetPlatform::Android)
    .dark();
    app.settle();
    assert_eq!(seen.get(), (Brightness::Dark, TargetPlatform::Android));
    let before = TargetPlatform::debug_default_override();
    drop(app);
    assert_eq!(before, Some(TargetPlatform::Android));
    assert_eq!(TargetPlatform::debug_default_override(), None);
}

#[test]
fn a_character_without_a_font_is_an_error() {
    let missing = message(|| {
        TestApp::new(|_| Text::new("漢").into()).picture();
    });
    assert!(
        missing.contains('漢') && missing.contains(".font("),
        "{missing}"
    );
    TestApp::new(|_| Text::new("字").into())
        .allow_missing_glyphs()
        .picture();
}

#[test]
fn a_changed_app_names_what_changed_and_shows_it() {
    if std::env::var_os("INCULAR_UPDATE_PICTURES").is_some_and(|value| value != "0") {
        // Saving pictures accepts the changes this test needs to fail.
        return;
    }
    let app = |color| {
        let children: Vec<Widget> = vec![
            Text::new("Same").into(),
            ColoredBox::new(color, Text::new("Total")).into(),
        ];
        TestApp::new(move |_| Column::new(children.clone()).into()).size(100., 60.)
    };
    let directory = tempfile::tempdir().unwrap();
    let check = PictureCheck::new("changed/total").directory(directory.path());
    let missing = message(|| check.check(app(Color::WHITE)));
    assert!(missing.contains("no picture"), "{missing}");
    assert!(missing.contains("cargo incular test --update"), "{missing}");

    // Accept the picture it left, as `--update` does.
    let new = shown_file(&missing);
    std::fs::create_dir(directory.path().join("changed")).unwrap();
    std::fs::copy(new, directory.path().join("changed/total.png")).unwrap();
    check.check(app(Color::WHITE));

    let changed = message(|| check.check(app(Color::rgba(250, 200, 0, 255))));
    assert!(changed.contains("in \"Total\""), "{changed}");
    assert!(shown_file(&changed).is_file());
    check.check(app(Color::WHITE));
    assert!(
        !shown_file(&changed).exists(),
        "a check that passes cleans up"
    );
}

fn shown_file(message: &str) -> std::path::PathBuf {
    let (_, rest) = message.split_once("look at: ").expect("a file to look at");
    let end = rest.find(".png").expect("a picture") + ".png".len();
    rest[..end].into()
}
