use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, Locale, LocalizationCatalog};
use incular_core::{FlutterError, Size, time::Instant};
use incular_runtime::{Application, FirstFrameController, Signal};
use incular_widgets::{
    Builder, LocalizationCatalogFuture, Localizations, SizedBox, Text, UiCompleter, UiFuture,
};

fn locale(value: &str) -> Locale {
    value.parse().unwrap()
}

struct Catalog([Locale; 1], &'static str);

impl LocalizationCatalog for Catalog {
    fn supported_locales(&self) -> &[Locale] {
        &self.0
    }

    fn message(&self, _: &Locale, key: &str) -> Option<&str> {
        (key == "label").then_some(self.1)
    }
}

type Completer = UiCompleter<Rc<dyn LocalizationCatalog>, String>;

struct Startup {
    app: Application,
    gate: FirstFrameController,
    selected: Signal<usize>,
    finish: [Completer; 2],
    published: Rc<RefCell<Vec<(Locale, bool)>>>,
    child_reads: Rc<RefCell<Vec<(Locale, String)>>>,
    now: Instant,
}

impl Startup {
    fn new() -> Self {
        let (first, finish_first): (LocalizationCatalogFuture, _) = UiFuture::pending();
        let (second, finish_second): (LocalizationCatalogFuture, _) = UiFuture::pending();
        let selected = Signal::new(0);
        let published = Rc::new(RefCell::new(Vec::new()));
        let child_reads = Rc::new(RefCell::new(Vec::new()));
        let gate_slot = Rc::new(RefCell::new(None));
        let app = Application::new({
            let gate_slot = gate_slot.clone();
            let selected = selected.clone();
            let published = published.clone();
            let child_reads = child_reads.clone();
            move |context| {
                let gate = context.first_frame_controller();
                *gate_slot.borrow_mut() = Some(gate.clone());
                let selected = selected.clone();
                let published = published.clone();
                let first = first.clone();
                let second = second.clone();
                let child = Builder::new({
                    let child_reads = child_reads.clone();
                    move |context| {
                        let tag = Localizations::locale_of(context);
                        let label = Localizations::maybe_text_of(context, "label").unwrap();
                        child_reads.borrow_mut().push((tag, label.clone()));
                        Text::new(label).into()
                    }
                });
                Builder::new(move |_| {
                    let (tag, future) = match selected.get() {
                        0 => ("fo", first.clone()),
                        1 => ("zh-CN", second.clone()),
                        _ => return SizedBox::shrink().into(),
                    };
                    let published = published.clone();
                    let gate = gate.clone();
                    Localizations::deferred(locale(tag), future, child.clone())
                        .application_level(true)
                        .on_locale_ready(move |tag| {
                            published
                                .borrow_mut()
                                .push((tag.clone(), gate.send_frames_to_engine()));
                        })
                        .into()
                })
                .into()
            }
        })
        .unwrap();
        let gate = gate_slot.borrow_mut().take().unwrap();
        Self {
            app,
            gate,
            selected,
            finish: [finish_first, finish_second],
            published,
            child_reads,
            now: Instant::now(),
        }
    }

    fn frame(&mut self) -> bool {
        self.now += Duration::from_millis(16);
        self.app
            .run_window_frame_at(
                self.app.primary_window(),
                Constraints::tight(Size::new(800., 600.)),
                self.now,
            )
            .unwrap()
            .is_some()
    }

    fn complete(&self, index: usize, tag: &str, label: &'static str) {
        assert!(self.finish[index].complete(Rc::new(Catalog([locale(tag)], label))));
    }
}

/// localizations_test.dart:36
#[test]
fn the_locale_is_published_before_the_first_frame_hold_is_released() {
    let mut startup = Startup::new();
    assert!(!startup.frame());
    assert!(!startup.gate.send_frames_to_engine());
    assert!(startup.child_reads.borrow().is_empty());
    assert!(startup.published.borrow().is_empty());

    startup.complete(0, "fo", "loaded");
    assert_eq!(*startup.published.borrow(), [(locale("fo"), false)]);
    assert!(startup.gate.send_frames_to_engine());
    assert!(
        startup.child_reads.borrow().is_empty(),
        "the child waits for layout"
    );
    assert!(startup.frame());
    assert_eq!(
        *startup.child_reads.borrow(),
        [(locale("fo"), "loaded".to_owned())]
    );
}

#[test]
fn replacing_a_pending_catalog_keeps_its_hold_without_publishing_stale_data() {
    let mut startup = Startup::new();
    assert!(!startup.frame());
    startup.selected.set(1);
    assert!(!startup.frame());
    startup.complete(0, "fo", "stale");
    assert!(startup.published.borrow().is_empty());
    assert!(!startup.frame());
    assert!(startup.child_reads.borrow().is_empty());
    startup.complete(1, "zh-CN", "current");
    assert_eq!(*startup.published.borrow(), [(locale("zh-CN"), false)]);
    assert!(startup.frame());
    assert_eq!(
        *startup.child_reads.borrow(),
        [(locale("zh-CN"), "current".to_owned())]
    );
}

#[test]
fn unmounting_a_pending_locale_releases_it_and_ignores_its_late_completion() {
    let mut startup = Startup::new();
    assert!(!startup.frame());
    startup.selected.set(2);
    assert!(startup.frame());
    assert!(startup.gate.send_frames_to_engine());
    startup.complete(0, "fo", "stale");
    assert!(startup.published.borrow().is_empty());
    assert!(startup.child_reads.borrow().is_empty());
}

#[test]
fn a_load_error_reports_once_and_does_not_strand_the_startup_gate() {
    let mut startup = Startup::new();
    assert!(!startup.frame());
    let errors = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let errors = errors.clone();
            move |error| {
                errors
                    .borrow_mut()
                    .push(error.summary().as_str().to_owned())
            }
        },
        || {
            assert!(startup.finish[0].complete_error("catalog failure".into()));
            assert!(startup.gate.send_frames_to_engine());
            assert!(startup.frame());
            assert!(startup.frame());
        },
    );
    assert_eq!(*errors.borrow(), ["catalog failure"]);
    assert!(startup.published.borrow().is_empty());
    assert!(startup.child_reads.borrow().is_empty());
}

/// localizations_test.dart:64
#[test]
fn an_application_scope_publishes_its_locale_to_its_own_host_view() {
    let mut startup = Startup::new();
    let window = startup.app.primary_window();
    assert!(!startup.frame());
    assert_eq!(startup.app.window_application_locale(window), None);
    assert_eq!(
        startup.app.take_window_application_locale_update(window),
        None
    );
    startup.complete(0, "fo", "loaded");
    assert_eq!(
        startup.app.window_application_locale(window),
        Some(locale("fo"))
    );
    assert_eq!(
        startup.app.take_window_application_locale_update(window),
        Some(locale("fo"))
    );
    assert!(startup.frame());
    assert_eq!(
        startup.app.window_application_locale(window),
        Some(locale("fo"))
    );
    assert_eq!(
        startup.app.take_window_application_locale_update(window),
        None
    );
}

#[test]
fn nested_scopes_and_other_views_do_not_overwrite_the_host_locale() {
    use incular_runtime::Runtime;
    use incular_widgets::Widget;

    let nested: Widget = Localizations::new(
        locale("zh-CN"),
        Catalog([locale("zh-CN")], "nested"),
        Text::new("nested"),
    )
    .into();
    let top: Widget =
        Localizations::new(locale("fo"), Catalog([locale("fo")], "application"), nested)
            .application_level(true)
            .into();
    let mut one = Runtime::new(top).unwrap();
    let mut other = Runtime::new(
        Localizations::new(
            locale("de-DE"),
            Catalog([locale("de-DE")], "other"),
            Text::new("other"),
        )
        .application_level(true)
        .into(),
    )
    .unwrap();
    let bounds = Constraints::tight(Size::new(110., 110.));
    one.run_frame(bounds).unwrap();
    other.run_frame(bounds).unwrap();
    assert_eq!(one.application_locale(), Some(locale("fo")));
    assert_eq!(other.application_locale(), Some(locale("de-DE")));
    assert_eq!(one.take_application_locale_update(), Some(locale("fo")));
    assert_eq!(
        other.take_application_locale_update(),
        Some(locale("de-DE"))
    );
    assert_eq!(one.take_application_locale_update(), None);
    assert_eq!(other.take_application_locale_update(), None);
}
