//! `translations!`: typed texts in the language of the user.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use incular::{
    assets::{AssetBundle, AssetError, MemoryAssetBundle},
    config::MessageNumber,
    material::MaterialApp,
    prelude::*,
    widgets::{Builder, DefaultAssetBundle},
};

incular::translations! {
    /// The texts of these tests.
    Texts, "lang", ["en", "pl", "ar"]
}
incular::translations!(Loaded, "lang_loaded", ["en", "fr", "de"], load);
incular::translations!(Chinese, "lang_chinese", ["en", "zh-Hans", "zh-Hant", "no"]);

/// The files of this one were there only when it compiled.
mod gone {
    use incular::{config::MessageSet, runtime::Translations};

    pub static SET: MessageSet = MessageSet {
        names: &[("hello", false)],
        languages: &["en", "fr"],
        texts: &[Some(&["Hello"]), None],
        folder: "gone",
        source: None,
    };
    pub const TRANSLATIONS: Translations = Translations::new(&SET);
}

struct Empty;

impl LocalizationCatalog for Empty {
    fn supported_locales(&self) -> &[Locale] {
        &[]
    }

    fn message(&self, _: &Locale, _: &str) -> Option<&str> {
        None
    }
}

fn locale(tag: &str) -> Locale {
    tag.parse().expect("a language tag")
}

fn texts(tag: &str) -> Texts {
    Texts::for_locale(&locale(tag))
}

/// What the last build saw.
type Seen = Rc<RefCell<String>>;

struct App(Application);

impl App {
    fn new(root: impl Fn() -> Widget + 'static) -> Self {
        let app = Application::new(move |_| Directionality::new(TextDirection::Ltr, root()).into());
        let mut app = Self(app.expect("application"));
        app.frame();
        app
    }

    fn frame(&mut self) {
        self.0.process_runtime_work();
        let window = self.0.primary_window();
        let view = Constraints::tight(Size::new(100., 100.));
        self.0
            .run_window_frame_at(window, view, Instant::now())
            .expect("frame");
    }

    #[track_caller]
    fn until(&mut self, done: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < end, "this never happened");
            std::thread::sleep(Duration::from_millis(5));
            self.frame();
        }
    }
}

#[test]
fn messages_are_methods_with_typed_arguments() {
    let english = texts("en");
    assert_eq!(Texts::LANGUAGES, ["en", "pl", "ar"]);
    assert_eq!(english.title(), "Don't panic");
    assert_eq!(english.r#type(), "Type");
    assert_eq!(english.greeting("Ada"), "Hello, Ada");
    assert_eq!(english.transfer("Rome", "Oslo"), "From Rome to Oslo");
    assert_eq!(texts("pl").transfer("Rome", "Oslo"), "Do Oslo od Rome");
}

#[test]
fn numbers_and_plurals_follow_the_language() {
    let english = texts("en");
    assert_eq!(english.cart_items(1), "1 item");
    assert_eq!(english.cart_items(12_000_usize), "12,000 items");
    assert_eq!(english.cart_items(1.5), "1.5 items");
    assert_eq!(english.cart_items(f64::INFINITY), "inf items");
    assert_eq!(english.rank(2), "You are 2nd");
    assert_eq!(english.rank(11), "You are 11th");
    assert_eq!(texts("ar").cart_items(12_000), "12,000");
    assert_eq!(texts("ar-EG").cart_items(12_000), "١٢٬٠٠٠");
    assert_eq!(texts("en-IN").cart_items(1_200_000), "12,00,000 items");
    assert_eq!(texts("en-IN").locale(), &locale("en"));
    let price = MessageNumber::with_digits(0.1 + 0.2, 2);
    assert_eq!(english.cart_items(price), "0.30 items");
    let nobody = MessageNumber::with_digits(0.0, 2);
    assert_eq!(
        english.invited(nobody, TextsHost::Female),
        "She invited nobody"
    );

    let polish = texts("pl");
    let items = [1, 3, 5, 22].map(|count| polish.cart_items(count));
    assert_eq!(
        items,
        ["1 rzecz", "3 rzeczy", "5 rzeczy (wiele)", "22 rzeczy"]
    );
}

#[test]
fn a_choice_is_an_enum() {
    let invited = |tag, host| texts(tag).invited(0, host);
    assert_eq!(invited("en", TextsHost::Female), "She invited nobody");
    assert_eq!(invited("en", TextsHost::Other), "They invited nobody");
    // Polish has no case of its own for this one.
    assert_eq!(invited("pl", TextsHost::Male), "Zaprosił(a) 0 gości");
}

#[test]
fn a_build_follows_the_language_around_it() {
    let (seen, chosen) = (Seen::default(), Signal::new(Some(locale("pl"))));
    let mut app = App::new({
        let (seen, chosen) = (seen.clone(), chosen.clone());
        move || {
            let seen = seen.clone();
            let reader = Builder::new(move |context| {
                let texts = Texts::of(context);
                let direction = context.text_direction();
                *seen.borrow_mut() = format!("{} {direction:?}", texts.title());
                SizedBox::new().into()
            });
            Texts::localize(chosen.get(), reader)
        }
    });
    assert_eq!(*seen.borrow(), "Bez paniki Some(Ltr)");
    chosen.set(Some(locale("ar-EG")));
    app.frame();
    assert_eq!(*seen.borrow(), "لا داعي للذعر Some(Rtl)");
    chosen.set(None);
    app.frame();
    assert_eq!(
        *seen.borrow(),
        "Don't panic Some(Ltr)",
        "that of the system"
    );
}

/// Keeps the names of the assets that were asked for.
struct Recorder(MemoryAssetBundle, Mutex<Vec<String>>);

impl AssetBundle for Recorder {
    fn load(&self, key: &str) -> Result<Arc<[u8]>, AssetError> {
        self.1.lock().unwrap().push(key.to_owned());
        self.0.load(key)
    }
}

#[test]
fn a_language_loads_when_it_is_wanted() {
    let folder = "lang_loaded";
    let assets = MemoryAssetBundle::new()
        .with(
            format!("{folder}/fr.arb"),
            &include_bytes!("lang_loaded/fr.arb")[..],
        )
        // Not the file that this program was compiled with.
        .with(
            format!("{folder}/de.json"),
            &br#"{"hello": "Hallo", "helloTo": "Hallo {nam}"}"#[..],
        );
    let assets = Arc::new(Recorder(assets, Mutex::default()));
    let (seen, chosen) = (Seen::default(), Signal::new(locale("en")));
    let mut app = App::new({
        let (seen, chosen, assets) = (seen.clone(), chosen.clone(), assets.clone());
        move || {
            let seen = seen.clone();
            let reader = Builder::new(move |context| {
                let texts = Loaded::of(context);
                let line = [
                    texts.hello().to_owned(),
                    texts.hello_to("Ada"),
                    texts.left(2),
                ];
                *seen.borrow_mut() = line.join("; ");
                SizedBox::new().into()
            });
            let page = Loaded::localize(Some(chosen.get()), reader);
            DefaultAssetBundle::new(assets.clone(), page).into()
        }
    });
    let asked = || std::mem::take(&mut *assets.1.lock().unwrap());
    assert_eq!(*seen.borrow(), "Hello; Hello, Ada; 2 left");
    assert!(asked().is_empty(), "the first language is in the program");

    chosen.set(locale("fr-CA"));
    app.until(|| seen.borrow().starts_with("Bonjour"));
    assert_eq!(*seen.borrow(), "Bonjour; Bonjour Ada; restent 2");
    assert_eq!(asked(), [format!("{folder}/fr.arb")], "and no other one");

    chosen.set(locale("de"));
    app.frame();
    assert!(
        seen.borrow().starts_with("Bonjour"),
        "until German is there"
    );
    app.until(|| seen.borrow().starts_with("Hallo"));
    assert_eq!(*seen.borrow(), "Hallo; Hello, Ada; 2 left");
    asked();

    chosen.set(locale("fr"));
    app.frame();
    assert!(seen.borrow().starts_with("Bonjour"));
    assert!(asked().is_empty(), "French is loaded already");
}

#[test]
fn a_language_that_does_not_load_is_tried_again_later() {
    let assets = Arc::new(Recorder(MemoryAssetBundle::new(), Mutex::default()));
    let (seen, chosen) = (Seen::default(), Signal::new(locale("fr")));
    let mut app = App::new({
        let (seen, chosen, assets) = (seen.clone(), chosen.clone(), assets.clone());
        move || {
            let seen = seen.clone();
            let reader = Builder::new(move |context| {
                *seen.borrow_mut() = gone::TRANSLATIONS.of(context).text(0).to_owned();
                SizedBox::new().into()
            });
            // The page in English must not take the failure back.
            let page = Column::new([
                gone::TRANSLATIONS.localize(None, reader.into()),
                gone::TRANSLATIONS.localize(None, SizedBox::new().into()),
            ]);
            let page = Localizations::new(chosen.get(), Empty, page);
            DefaultAssetBundle::new(assets.clone(), page).into()
        }
    });
    let asked = || assets.1.lock().unwrap().len();
    app.until(|| asked() == 2);
    for _ in 0..20 {
        app.frame();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        (asked(), seen.borrow().as_str()),
        (2, "Hello"),
        "arb and json"
    );

    gone::TRANSLATIONS.load(&locale("fr"));
    app.until(|| asked() == 4);
}

/// Runs one frame of `root` for these languages of the user.
fn show(languages: &[&str], root: impl Fn() -> Widget + 'static) -> Runtime {
    let app = Application::new(move |_| root()).expect("application");
    let mut runtime = app.into_runtime();
    let mut environment = runtime.environment().clone();
    environment.locales = languages.iter().map(|tag| locale(tag)).collect();
    runtime.set_environment(environment);
    let view = Constraints::tight(Size::new(100., 100.));
    runtime.run_frame(view).expect("frame");
    runtime
}

/// Notes the title, its language and the reading direction around it.
fn reader(seen: &Seen) -> Widget {
    let seen = seen.clone();
    Builder::new(move |context| {
        let texts = Texts::of(context);
        let direction = context.text_direction().expect("a direction");
        *seen.borrow_mut() = format!(
            "{} {direction:?} {}",
            texts.locale(),
            texts.cart_items(5000)
        );
        SizedBox::new().into()
    })
    .into()
}

#[test]
fn an_application_and_its_texts_agree_on_the_language() {
    type Shell = fn(Widget) -> Widget;
    let shells: [(&str, Shell); 3] = [
        ("localize", |page| Texts::localize(None, page)),
        ("MaterialApp", |page| {
            MaterialApp::new(page)
                .supported_locales(Texts::locales())
                .into()
        }),
        ("WidgetsApp", |page| {
            WidgetsApp::new(page)
                .supported_locales(Texts::locales())
                .into()
        }),
    ];
    for (name, shell) in shells {
        let shown = |languages: &[&str]| {
            let seen = Seen::default();
            show(languages, {
                let seen = seen.clone();
                move || shell(reader(&seen))
            });
            seen.take()
        };
        assert_eq!(shown(&["ar-EG", "en-US"]), "ar Rtl ٥٬٠٠٠", "{name}");
        assert_eq!(shown(&["he-IL"]), "en Ltr 5,000 items", "{name}");
        assert_eq!(
            shown(&["ja", "pl-PL"]),
            "pl Ltr 5000 rzeczy (wiele)",
            "{name}"
        );
    }

    // Chinese is written in two ways, and Norwegian has two tags.
    let languages = || ["en", "zh-Hans", "zh-Hant", "no"].map(locale);
    type WrapPage = fn(Widget, Vec<Locale>) -> Widget;
    let shells: [(&str, WrapPage); 2] = [
        ("MaterialApp", |page, languages| {
            MaterialApp::new(page).supported_locales(languages).into()
        }),
        ("WidgetsApp", |page, languages| {
            WidgetsApp::new(page).supported_locales(languages).into()
        }),
    ];
    for (name, shell) in shells {
        for (preferred, expected) in [
            (["zh-TW", "en-US"], "zh-Hant"),
            (["zh-HK", "en-US"], "zh-Hant"),
            (["zh-CN", "en-US"], "zh-Hans"),
            (["nb-NO", "en-US"], "no"),
        ] {
            let seen = Seen::default();
            show(&preferred, {
                let seen = seen.clone();
                move || {
                    let seen = seen.clone();
                    let page = Builder::new(move |context| {
                        *seen.borrow_mut() = Chinese::of(context).locale().to_string();
                        SizedBox::new().into()
                    });
                    shell(page.into(), languages().to_vec())
                }
            });
            assert_eq!(*seen.borrow(), expected, "{name} for {preferred:?}");
        }
    }

    let seen = Seen::default();
    show(&["en-US"], {
        let seen = seen.clone();
        move || MaterialApp::new(reader(&seen)).locale(locale("ar")).into()
    });
    assert!(seen.borrow().starts_with("ar Rtl"), "{}", seen.borrow());
}

#[test]
fn a_page_in_the_same_language_is_left_alone() {
    let (builds, changes) = (Rc::new(Cell::new(0)), Signal::new(0));
    let reader = Builder::new({
        let builds = builds.clone();
        move |context| {
            let _ = Texts::of(context).title();
            builds.set(builds.get() + 1);
            SizedBox::new().into()
        }
    });
    let reader = Widget::from(reader);
    let mut app = App::new({
        let changes = changes.clone();
        move || {
            changes.get();
            Texts::localize(Some(locale("pl")), reader.clone())
        }
    });
    let before = builds.get();
    changes.set(1);
    app.frame();
    assert_eq!(builds.get(), before);
}
