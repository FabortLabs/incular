use incular_config::{Brightness, TargetPlatform};
use incular_controls::PrimaryButton;
use incular_core::{
    Code, Color, Offset, PointerDeviceKind,
    time::{self, Duration, Instant},
};
use incular_material::CircularProgressIndicator;
use incular_runtime::{BuildContext, Signal};
use incular_testing::{PictureCheck, TestApp};
use incular_text::TextEditingController;
use incular_widgets::{
    AnimatedBuilder, AnimatedOpacity, AnimationController, Builder, ColoredBox, Column,
    EditableText, Image, Listener, MediaQuery, OverlayPortal, OverlayPortalController, SizedBox,
    Text, Widget,
};
use std::{
    cell::Cell,
    panic::AssertUnwindSafe,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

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
    app.advance(Duration::from_millis(200));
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
    // Only the app does.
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

/// As tall as a signal says.
fn bar(height: &Signal<f32>) -> impl FnMut(&mut BuildContext) -> Widget + 'static {
    let height = height.clone();
    move |_| SizedBox::new().width(10.).height(height.get()).into()
}

fn picture_size(app: &mut TestApp) -> (u32, u32) {
    let picture = app.picture();
    (picture.pixels().width(), picture.pixels().height())
}

#[test]
fn an_app_without_a_size_grows_with_its_content() {
    let height = Signal::new(0.);
    let mut app = TestApp::new(bar(&height));
    let empty = message(|| drop(app.picture()));
    assert!(empty.contains(".size("), "{empty}");
    height.set(20.);
    assert_eq!(picture_size(&mut app), (10, 20));
    // Also while the test holds the time.
    app.advance(Duration::from_millis(100));
    height.set(30.);
    assert_eq!(picture_size(&mut app), (10, 30));
}

#[test]
fn an_app_that_follows_the_window_does_not_shrink_with_it() {
    let height = Signal::new(20.);
    let state = height.clone();
    let mut app = TestApp::new(move |_| {
        let height = state.get();
        Builder::new(move |cx| {
            let width = MediaQuery::size_of(cx).width * 0.5;
            SizedBox::new().width(width).height(height).into()
        })
        .into()
    });
    assert_eq!(picture_size(&mut app), (400, 20));
    app.settle();
    assert!(!app.shows("Anything"));
    assert_eq!(picture_size(&mut app), (400, 20));
    height.set(30.);
    assert_eq!(picture_size(&mut app), (400, 30));
}

#[test]
fn an_overlay_that_the_test_opens_shows() {
    let menu = OverlayPortalController::new();
    let controller = menu.clone();
    let mut app = TestApp::new(move |_| {
        OverlayPortal::new(Text::new("Menu"))
            .controller(controller.clone())
            .overlay_child(Text::new("Copy"))
            .into()
    })
    .size(300., 200.);
    let closed = app.picture();
    menu.show();
    assert_ne!(app.picture().pixels(), closed.pixels());
    assert!(app.shows("Copy"));
}

#[test]
fn a_repeating_controller_stays_where_it_is() {
    let controller = AnimationController::new(Duration::from_millis(700));
    let state = controller.clone();
    let mut app = TestApp::new(move |_| {
        let value = state.clone();
        AnimatedBuilder::new(state.clone(), move |_, _| {
            let bar = ColoredBox::new(Color::rgba(200, 30, 30, 255), SizedBox::shrink());
            SizedBox::from_size(incular_core::Size::new(100. * value.value(), 20.))
                .child(bar)
                .into()
        })
        .into()
    })
    .size(100., 20.);
    app.with_application(|_| controller.repeat_forever(time::now(), false));
    let started = Instant::now();
    let first = app.picture();
    assert!(!app.shows("Anything"));
    assert_eq!(app.picture().pixels(), first.pixels());
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn an_image_file_loads_before_the_app_is_measured() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("image.png");
    let image = include_bytes!("pictures/halfway.png");
    std::fs::write(&path, image).unwrap();
    // The size in the file's header.
    let side = |at: usize| u32::from_be_bytes(image[at..at + 4].try_into().unwrap());
    let mut app = TestApp::new(move |_| Image::file(&path).into());
    assert_eq!(picture_size(&mut app), (side(16), side(20)));
}

#[test]
fn a_task_that_never_ends_does_not_hold_the_test() {
    let ticks = Arc::new(AtomicU32::new(0));
    let state = ticks.clone();
    let mut app = TestApp::new(move |cx: &mut BuildContext| {
        let (ui, ticks) = (cx.dispatcher(), state.clone());
        cx.spawn(async move {
            loop {
                incular_runtime::sleep(Duration::from_millis(100)).await;
                let ticks = ticks.clone();
                ui.dispatch(move |_| _ = ticks.fetch_add(1, Ordering::Relaxed));
            }
        });
        Text::new("Clock").into()
    });
    let started = Instant::now();
    app.settle();
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(ticks.load(Ordering::Relaxed) > 0);
}

#[test]
fn a_spinner_waits_for_the_work_and_stays_at_its_angle() {
    let loaded = Signal::new(false);
    let state = loaded.clone();
    let mut app = TestApp::new(move |cx: &mut BuildContext| {
        if state.get() {
            return Text::new("Loaded").into();
        }
        let state = state.clone();
        cx.spawn_blocking(
            || std::thread::sleep(Duration::from_millis(700)),
            move |_, _| _ = state.set(true),
        );
        CircularProgressIndicator::new().into()
    })
    .size(80., 80.);
    assert!(app.shows("Loaded"));

    let mut app = TestApp::new(|_| CircularProgressIndicator::new().into()).size(60., 60.);
    let first = app.picture();
    assert!(!app.shows("Anything"));
    assert_eq!(app.picture().pixels(), first.pixels());
}

#[test]
fn apps_do_not_change_each_other() {
    let page = |seen: &Rc<Cell<Option<TargetPlatform>>>| {
        let seen = seen.clone();
        move |_: &mut BuildContext| {
            seen.set(Some(TargetPlatform::current()));
            Text::new("漢").into()
        }
    };
    let (first, second) = (Rc::default(), Rc::default());
    let mut phone = TestApp::new(page(&first)).platform(TargetPlatform::Android);
    let mut mac = TestApp::new(page(&second)).platform(TargetPlatform::MacOs);
    let before = time::now();
    phone.advance(Duration::from_secs(60));
    assert!(time::now().duration_since(before) < Duration::from_secs(60));
    // Each misses the font on its own, though neither was dropped.
    assert!(message(|| drop(phone.picture())).contains('漢'));
    drop(phone);
    assert!(message(|| drop(mac.picture())).contains('漢'));
    assert_eq!(first.get(), Some(TargetPlatform::Android));
    assert_eq!(second.get(), Some(TargetPlatform::MacOs));
}

#[test]
fn a_character_that_left_the_screen_is_forgiven() {
    let text = Signal::new("漢");
    let state = text.clone();
    let mut app = TestApp::new(move |_| Text::new(state.get()).into());
    app.settle();
    text.set("Han");
    app.picture();
    // Found while the test looks for it, not when it draws.
    app.advance(Duration::from_millis(20));
    text.set("字");
    assert!(app.shows("字"));
    assert!(message(|| drop(app.picture())).contains('字'));
}

#[test]
fn a_tap_on_a_phone_is_a_finger() {
    for (platform, kind) in [
        (TargetPlatform::Android, PointerDeviceKind::Touch),
        (TargetPlatform::Linux, PointerDeviceKind::Mouse),
    ] {
        let seen = Rc::new(Cell::new(None));
        let report = seen.clone();
        let mut app = TestApp::new(move |_| {
            let report = report.clone();
            Listener::new(ColoredBox::new(Color::WHITE, SizedBox::new()))
                .on_pointer_down(move |event| report.set(Some(event.kind)))
                .into()
        })
        .size(40., 40.)
        .platform(platform);
        app.tap_at(Offset::new(20., 20.));
        assert_eq!(seen.get(), Some(kind));
    }
}

#[test]
fn a_damaged_picture_is_an_error_that_shows_the_new_one() {
    if std::env::var_os("INCULAR_UPDATE_PICTURES").is_some_and(|value| value != "0") {
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let check = PictureCheck::new("box").directory(directory.path());
    let app = || TestApp::new(|_| SizedBox::new().width(4.).height(4.).into());
    std::fs::write(directory.path().join("box.png"), b"<<<<<<< HEAD").unwrap();
    let damaged = message(|| check.check(app()));
    assert!(damaged.contains("--update"), "{damaged}");
    assert!(shown_file(&damaged).is_file());
    std::fs::write(
        directory.path().join("box.png"),
        b"version https://git-lfs.github.com/spec/v1",
    )
    .unwrap();
    assert!(message(|| check.check(app())).contains("git lfs pull"));
}
