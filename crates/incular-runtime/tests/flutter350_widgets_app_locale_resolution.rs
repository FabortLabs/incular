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
