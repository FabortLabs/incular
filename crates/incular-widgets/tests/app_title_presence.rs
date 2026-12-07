//! A `WidgetsApp` without a title publishes an empty one natively, but a
//! browser host keeps the page's title until the app names one.

use std::{cell::RefCell, rc::Rc};

use incular_config::{ApplicationDefaults, Constraints};
use incular_core::{Color, Size};
use incular_widgets::internal::WidgetTree;
use incular_widgets::{
    Placeholder, TitleController, TitleData, Widget, WidgetsApp, WindowChromeSink,
};

#[derive(Default)]
struct Sink(RefCell<Vec<TitleData>>);

impl WindowChromeSink for Sink {
    fn set_title(&self, _title: &str) -> bool {
        unreachable!("the test sink receives complete metadata")
    }

    fn set_application_switcher_description(
        &self,
        current: &TitleData,
        _previous: Option<&TitleData>,
    ) {
        self.0.borrow_mut().push(current.clone());
    }
}

fn mount(root: Widget) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(root).unwrap();
    tree.layout(Constraints::tight(Size::new(100., 60.)))
        .unwrap();
    tree
}

#[test]
fn an_omitted_title_mounts_natively_but_never_publishes_on_web() {
    let color = Color::rgba(18, 52, 86, 128);
    let opaque = Color::rgba(18, 52, 86, 255);
    let native = Rc::new(Sink::default());
    let native_spec = WidgetsApp::empty()
        .builder(|_| Placeholder::new().into())
        .color(color)
        .title_sink(native.clone())
        .bootstrap_spec_for_platform(false);
    assert_eq!(
        native_spec.options.title,
        ApplicationDefaults::DEFAULT.window_title
    );
    assert!(
        mount(native_spec.root)
            .evaluate_application_title()
            .is_none()
    );
    assert_eq!(
        *native.0.borrow(),
        [TitleData {
            title: String::new(),
            color: opaque,
        }]
    );

    let web = Rc::new(Sink::default());
    let host = TitleController::new("Host owns this title", Color::WHITE);
    let original_revision = host.revision();
    let web_spec = WidgetsApp::empty()
        .builder(|_| Placeholder::new().into())
        .color(color)
        .title_controller(host.clone())
        .title_sink(web.clone())
        .bootstrap_spec_for_platform(true);
    assert!(
        web_spec.options.title.is_empty(),
        "do not seed the browser title"
    );
    assert!(mount(web_spec.root).evaluate_application_title().is_some());
    assert!(web.0.borrow().is_empty());
    assert_eq!(host.revision(), original_revision);
    assert_eq!(host.title(), "Host owns this title");
}

#[test]
fn explicit_empty_and_generated_titles_still_mount_on_web() {
    for (app, expected) in [
        (WidgetsApp::empty().title(""), ""),
        (WidgetsApp::empty().title("Explicit"), "Explicit"),
        (
            WidgetsApp::empty()
                .title("Fallback")
                .on_generate_title(|locale| format!("Locale {locale}")),
            "Locale en-US",
        ),
    ] {
        let sink = Rc::new(Sink::default());
        let spec = app
            .title_sink(sink.clone())
            .bootstrap_spec_for_platform(true);
        assert_eq!(spec.options.title, expected);
        assert!(mount(spec.root).evaluate_application_title().is_none());
        assert_eq!(sink.0.borrow().len(), 1);
        assert_eq!(sink.0.borrow()[0].title, expected);
    }
}
