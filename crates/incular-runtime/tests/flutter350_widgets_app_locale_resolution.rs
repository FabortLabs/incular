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
