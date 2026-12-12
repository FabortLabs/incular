use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, Locale, LocalizationCatalog, RuntimeEnvironment};
use incular_core::{FlutterError, Size};
use incular_runtime::Runtime;
use incular_widgets::{Builder, Localizations, SizedBox, WidgetsApp};

fn locale(value: &str) -> Locale {
    value.parse().unwrap()
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(110., 110.)))
        .unwrap();
}

struct EnglishCatalog([Locale; 1]);

impl LocalizationCatalog for EnglishCatalog {
    fn supported_locales(&self) -> &[Locale] {
        &self.0
    }

    fn message(&self, _: &Locale, _: &str) -> Option<&str> {
        None
    }
}

#[test]
fn an_unsupported_callback_locale_warns_without_preventing_the_app_from_mounting() {
    let inputs = Rc::new(RefCell::new(Vec::new()));
    let selected = Rc::new(RefCell::new(None));
    let reports = Rc::new(RefCell::new(Vec::new()));
    let record = reports.clone();
    FlutterError::with_error_handler(
        move |details| {
            record
                .borrow_mut()
                .push(details.summary().as_str().to_owned());
        },
        || {
            let app = WidgetsApp::new(SizedBox::shrink())
                .localization_catalog(EnglishCatalog([locale("en-US")]))
                .locale_list_resolution_callback({
                    let inputs = inputs.clone();
                    move |preferred, supported| {
                        inputs
                            .borrow_mut()
                            .push((preferred.to_vec(), supported.to_vec()));
                        Some(locale("fr-FR"))
                    }
                })
                .locale_resolution_callback(|_, _| panic!("list callback took precedence"))
                .builder({
                    let selected = selected.clone();
                    move |_| {
                        let selected = selected.clone();
                        Builder::new(move |context| {
                            *selected.borrow_mut() = Some(Localizations::locale_of(context));
                            SizedBox::shrink().into()
                        })
                        .into()
                    }
                })
                .checked_mode_banner(false);
            let mut runtime = Runtime::new(app.into()).unwrap();
            runtime.set_environment(RuntimeEnvironment {
                locales: vec![locale("en-US"), locale("zh-CN")],
                ..Default::default()
            });
            frame(&mut runtime);
        },
    );
    assert_eq!(
        &*inputs.borrow(),
        &[(
            vec![locale("en-US"), locale("zh-CN")],
            vec![locale("en-US")]
        )]
    );
    assert_eq!(*selected.borrow(), Some(locale("fr-FR")));
    if cfg!(debug_assertions) {
        assert_eq!(
            &*reports.borrow(),
            &[
                "Warning: This application's locale, fr_FR, is not supported by all of its localization delegates."
            ],
        );
    } else {
        assert!(reports.borrow().is_empty());
    }
}

#[test]
fn locale_fallback_uses_the_first_view_preference_and_ignores_unrelated_metrics() {
    let lists = Rc::new(Cell::new(0));
    let singles = Rc::new(RefCell::new(Vec::new()));
    let titles = Rc::new(RefCell::new(Vec::new()));
    let app = WidgetsApp::new(SizedBox::shrink())
        .supported_locales([locale("en-US"), locale("de-DE")])
        .locale_list_resolution_callback({
            let lists = lists.clone();
            move |_, _| {
                lists.set(lists.get() + 1);
                None
            }
        })
        .locale_resolution_callback({
            let singles = singles.clone();
            move |current, supported| {
                assert_eq!(supported, [locale("en-US"), locale("de-DE")]);
                singles.borrow_mut().push(current.cloned());
                current.cloned()
            }
        })
        .on_generate_title({
            let titles = titles.clone();
            move |locale| {
                let name = locale.to_string();
                titles.borrow_mut().push(name.clone());
                name
            }
        })
        .checked_mode_banner(false);
    let mut runtime = Runtime::new(app.into()).unwrap();
    let mut environment = RuntimeEnvironment {
        locales: vec![locale("en-US")],
        ..Default::default()
    };
    runtime.set_environment(environment.clone());
    frame(&mut runtime);
    environment.text_scale = 2.;
    runtime.set_environment(environment.clone());
    frame(&mut runtime);
    assert_eq!(lists.get(), 1);
    environment.locales = vec![locale("de-DE"), locale("en-US")];
    runtime.set_environment(environment);
    frame(&mut runtime);
    assert_eq!(lists.get(), 2);
    assert_eq!(
        &*singles.borrow(),
        &[Some(locale("en-US")), Some(locale("de-DE"))]
    );
    assert_eq!(&*titles.borrow(), &["en-US", "de-DE"]);
}

#[derive(Default)]
struct TitleEvents(RefCell<Vec<incular_widgets::TitleData>>);

impl incular_widgets::WindowChromeSink for TitleEvents {
    fn set_title(&self, _: &str) -> bool {
        unreachable!("the test sink observes combined switcher metadata")
    }

    fn set_application_switcher_description(
        &self,
        current: &incular_widgets::TitleData,
        _: Option<&incular_widgets::TitleData>,
    ) {
        self.0.borrow_mut().push(current.clone());
    }
}

fn title_fixture(title_color: incular_core::Color, host: Rc<TitleEvents>) -> WidgetsApp {
    WidgetsApp::new(incular_widgets::Widget::from(SizedBox::shrink()).with_key("title route"))
        .supported_locales([locale("en-US"), locale("en-GB")])
        .title("Hello World")
        .color(title_color)
        .title_sink(host)
}

/// app_title_test.dart:35
#[test]
fn authored_title_and_color_reach_the_mounted_title() {
    use incular_core::Color;
    use incular_widgets::TitleData;

    let color = Color::rgba(0x33, 0x33, 0x33, 255);
    let host = Rc::new(TitleEvents::default());
    let mut runtime = Runtime::new(title_fixture(color, host.clone()).into()).unwrap();
    frame(&mut runtime);
    assert_eq!(
        *host.0.borrow(),
        [TitleData {
            title: "Hello World".to_owned(),
            color
        }]
    );
}

/// app_title_test.dart:41
#[test]
fn app_normalizes_a_transparent_title_color_to_opaque() {
    use incular_core::Color;

    let host = Rc::new(TitleEvents::default());
    let mut runtime =
        Runtime::new(title_fixture(Color::rgba(0, 0, 255, 0xdd), host.clone()).into()).unwrap();
    frame(&mut runtime);
    assert_eq!(host.0.borrow().len(), 1);
    assert_eq!(host.0.borrow()[0].color, Color::rgba(0, 0, 255, 255));
}

/// app_title_test.dart:50
#[test]
fn generated_title_follows_host_locales_without_a_custom_resolver() {
    use incular_core::Color;

    let color = Color::rgba(0x33, 0x33, 0x33, 255);
    let host = Rc::new(TitleEvents::default());
    let app = title_fixture(color, host.clone())
        .on_generate_title(|locale| locale.to_string().replace('-', "_"));
    let mut runtime = Runtime::new(app.into()).unwrap();
    let mut environment = RuntimeEnvironment::default();
    let mut mounted_home = None;
    for (input, expected) in [("en-US", "en_US"), ("en-GB", "en_GB"), ("fr-CA", "en_US")] {
        environment.locales = vec![locale(input)];
        runtime.set_environment(environment.clone());
        frame(&mut runtime);
        let metadata = host.0.borrow();
        let current = metadata.last().unwrap();
        assert_eq!(current.title, expected, "host locale {input}");
        assert_eq!(current.color, color);
        let home = runtime
            .tree()
            .element_with_key(&"title route".into())
            .unwrap();
        assert_eq!(*mounted_home.get_or_insert(home), home);
    }
    assert_eq!(host.0.borrow().len(), 3);

    environment.text_scale = 2.;
    runtime.set_environment(environment);
    frame(&mut runtime);
    assert_eq!(
        host.0.borrow().len(),
        3,
        "unrelated host metrics do not resend title metadata"
    );
}

#[test]
fn bootstrapping_reuses_a_prepared_title_once_for_the_same_mounted_locale() {
    use incular_core::Color;

    let host = Rc::new(TitleEvents::default());
    let seen = Rc::new(RefCell::new(Vec::new()));
    let app = title_fixture(Color::BLACK, host.clone()).on_generate_title({
        let seen = seen.clone();
        move |locale| {
            seen.borrow_mut().push(locale.clone());
            locale.to_string()
        }
    });
    let spec = app.bootstrap_spec();
    assert_eq!(spec.options.title, "en-US");
    assert_eq!(*seen.borrow(), [locale("en-US")]);

    let mut runtime = Runtime::new(spec.root).unwrap();
    runtime.set_environment(spec.environment);
    frame(&mut runtime);
    assert_eq!(host.0.borrow()[0].title, "en-US");
    assert_eq!(*seen.borrow(), [locale("en-US")]);

    for tag in ["en-GB", "en-US"] {
        runtime.set_environment(RuntimeEnvironment {
            locales: vec![locale(tag)],
            ..Default::default()
        });
        frame(&mut runtime);
        assert_eq!(host.0.borrow().last().unwrap().title, tag);
    }
    assert_eq!(
        *seen.borrow(),
        [locale("en-US"), locale("en-GB"), locale("en-US")]
    );
}

#[test]
fn ordinary_host_locale_changes_move_directional_layout_and_update_labels() {
    use incular_config::AlignmentDirectional;
    use incular_core::Offset;
    use incular_widgets::{Align, Widget, WidgetsLocalizations};

    struct Catalog([Locale; 2]);
    impl LocalizationCatalog for Catalog {
        fn supported_locales(&self) -> &[Locale] {
            &self.0
        }

        fn message(&self, locale: &Locale, key: &str) -> Option<&str> {
            if key != "copyButtonLabel" {
                return None;
            }
            self.0
                .iter()
                .position(|entry| entry == locale)
                .map(|index| ["Copy EN", "Copy AR"][index])
        }
    }

    let seen = Rc::new(RefCell::new(None));
    let reads = Rc::new(Cell::new(0));
    let home = Builder::new({
        let seen = seen.clone();
        let reads = reads.clone();
        move |context| {
            reads.set(reads.get() + 1);
            *seen.borrow_mut() = Some((
                Localizations::locale_of(context),
                WidgetsLocalizations::of(context)
                    .unwrap()
                    .copy_button_label()
                    .into_owned(),
            ));
            Align::new(
                AlignmentDirectional::CENTER_START,
                Widget::from(SizedBox::new().width(40.).height(20.)).with_key("anchored"),
            )
            .into()
        }
    });
    let app = WidgetsApp::new(home)
        .supported_locales([locale("en-US"), locale("ar-EG")])
        .localization_catalog(Catalog([locale("en-US"), locale("ar-EG")]))
        .checked_mode_banner(false);
    let mut runtime = Runtime::new(app.into()).unwrap();
    let key = "anchored".into();
    let mut element = None;
    for (host, effective, x, label) in [
        ("en-US", "en-US", 0., "Copy EN"),
        ("ar-EG", "ar-EG", 70., "Copy AR"),
        ("fr-CA", "en-US", 0., "Copy EN"),
    ] {
        runtime.set_environment(RuntimeEnvironment {
            locales: vec![locale(host)],
            ..Default::default()
        });
        frame(&mut runtime);
        assert_eq!(*seen.borrow(), Some((locale(effective), label.to_owned())));
        let found = runtime.tree().element_with_key(&key).unwrap();
        assert_eq!(*element.get_or_insert(found), found);
        assert_eq!(
            runtime
                .tree()
                .element_local_to_global(found, Offset::ZERO, None)
                .unwrap(),
            Offset::new(x, 45.)
        );
    }
    let unchanged = reads.get();
    runtime.set_environment(RuntimeEnvironment {
        locales: vec![locale("de-DE")],
        ..Default::default()
    });
    frame(&mut runtime);
    assert_eq!(
        reads.get(),
        unchanged,
        "the same fallback must not rebuild locale readers"
    );
}

/// localizations_test.dart:14
#[test]
fn neutral_english_labels_match_the_pinned_strings() {
    let labels = incular_widgets::DefaultWidgetsLocalizations::load();
    assert_eq!(
        [
            labels.reorder_item_up(),
            labels.reorder_item_down(),
            labels.reorder_item_left(),
            labels.reorder_item_right(),
            labels.reorder_item_to_end(),
            labels.reorder_item_to_start(),
            labels.search_results_found(),
            labels.no_results_found(),
            labels.copy_button_label(),
            labels.cut_button_label(),
            labels.paste_button_label(),
            labels.select_all_button_label(),
            labels.look_up_button_label(),
            labels.search_web_button_label(),
            labels.share_button_label(),
        ],
        [
            "Move up",
            "Move down",
            "Move left",
            "Move right",
            "Move to the end",
            "Move to the start",
            "Search results found",
            "No results found",
            "Copy",
            "Cut",
            "Paste",
            "Select all",
            "Look Up",
            "Search Web",
            "Share",
        ]
    );
}
