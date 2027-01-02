use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, Locale};
use incular_core::{Color, Offset, Size};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_text::{TextDecoration, TextEditingController, TextStyle};
use incular_widgets::{
    Column, DefaultSpellCheckProvider, EditableText, SpellCheckCallback, SpellCheckConfiguration,
    SpellCheckService, SuggestionSpan, TextDirection, Widget,
};

type Requests = Rc<RefCell<Vec<(usize, String, SpellCheckCallback)>>>;

struct Checker {
    id: usize,
    requests: Requests,
}

impl SpellCheckService for Checker {
    fn fetch_spell_check_suggestions(&self, locale: &Locale, text: &str, done: SpellCheckCallback) {
        assert_eq!(locale.to_string(), "en-GB");
        self.requests
            .borrow_mut()
            .push((self.id, text.to_owned(), done));
    }
}

const MISSPELLING: Color = Color::rgba(155, 33, 122, 255);

fn field(
    controller: &TextEditingController,
    is_password: bool,
    config: SpellCheckConfiguration,
) -> Widget {
    EditableText::new(controller.clone())
        .text_direction(TextDirection::Ltr)
        .locale("en-GB".parse().unwrap())
        .size(Size::new(220., 32.))
        .obscure_text(is_password)
        .spell_check_configuration(config)
        .into()
}

fn frame(runtime: &mut Runtime) -> incular_rendering::DisplayList {
    runtime
        .run_frame(Constraints::tight(Size::new(240., 128.)))
        .unwrap()
        .0
}

#[test]
fn a_platform_default_is_per_editor_and_never_replaces_an_explicit_checker() {
    let [first, second, user, password] = std::array::from_fn(|_| TextEditingController::new());
    let native_calls: Requests = Rc::default();
    let override_calls: Requests = Rc::default();
    let services_created: Rc<Cell<usize>> = Rc::default();
    let opted_in = SpellCheckConfiguration::new().misspelled_text_style(
        TextStyle::new()
            .color(MISSPELLING)
            .decoration(TextDecoration::UNDERLINE),
    );
    let override_config = opted_in.clone().spell_check_service(Checker {
        id: 100,
        requests: override_calls.clone(),
    });
    let mut runtime = Runtime::new(
        Column::new([
            field(&first, false, opted_in.clone()),
            field(&second, false, opted_in.clone()),
            field(&user, false, override_config),
            field(&password, true, opted_in),
        ])
        .into(),
    )
    .unwrap();
    frame(&mut runtime);
    let first_field = runtime.tree().text_field_at(Offset::new(10., 12.)).unwrap();
    assert!(!runtime.tree().text_field_spell_check_enabled(first_field));
    first.insert_text("off");
    assert!(native_calls.borrow().is_empty());

    let factory: DefaultSpellCheckProvider = Rc::new({
        let native_calls = native_calls.clone();
        let services_created = services_created.clone();
        move || {
            let id = services_created.get();
            services_created.set(id + 1);
            Rc::new(Checker {
                id,
                requests: native_calls.clone(),
            })
        }
    });
    runtime.set_default_spell_check_provider(Some(factory.clone()));
    assert!(runtime.tree().text_field_spell_check_enabled(first_field));
    assert_eq!(
        services_created.get(),
        2,
        "only fallback editors need a provider"
    );
    runtime.set_default_spell_check_provider(Some(factory));
    assert_eq!(
        services_created.get(),
        2,
        "same provider does not replace sessions"
    );

    first.set_text("");
    first.insert_text("firts!");
    second.insert_text("secodn");
    user.insert_text("custom");
    password.insert_text("hidden");
    assert_eq!(override_calls.borrow().len(), 1);
    assert_eq!(override_calls.borrow()[0].1, "custom");
    assert_eq!(native_calls.borrow().len(), 2);
    let (second_id, second_text, late) = native_calls.borrow_mut().pop().unwrap();
    let (first_id, first_text, reply) = native_calls.borrow_mut().pop().unwrap();
    assert_ne!(first_id, second_id, "native caches are field-specific");
    assert_eq!(
        (first_text.as_str(), second_text.as_str()),
        ("firts!", "secodn")
    );

    reply(Some(vec![SuggestionSpan::new(0..5, ["first"])]));
    let styled = frame(&mut runtime);
    assert!(
        runtime
            .tree()
            .text_field_spell_check_results(first_field)
            .is_some()
    );
    assert!(styled.expanded().commands().iter().any(|cmd| {
        matches!(cmd, PaintCommand::GlyphRun { color, .. } if *color == MISSPELLING)
    }));

    runtime.set_default_spell_check_provider(None);
    late(Some(vec![SuggestionSpan::new(0..6, ["second"])]));
    let restored = frame(&mut runtime);
    assert!(!runtime.tree().text_field_spell_check_enabled(first_field));
    assert!(
        runtime
            .tree()
            .text_field_spell_check_results(first_field)
            .is_none()
    );
    assert!(!restored.expanded().commands().iter().any(|cmd| {
        matches!(cmd, PaintCommand::GlyphRun { color, .. } if *color == MISSPELLING)
    }));
    user.insert_text(" remains");
    assert_eq!(override_calls.borrow().len(), 2);
}

fn assert_native_spell_service_stays_disabled(configuration: Option<SpellCheckConfiguration>) {
    let controller = TextEditingController::new();
    controller.set_text("A");
    let field = EditableText::new(controller.clone())
        .text_direction(TextDirection::Ltr)
        .size(Size::new(220., 32.));
    let field = match configuration {
        Some(configuration) => field.spell_check_configuration(configuration),
        None => field,
    };
    let mut runtime = Runtime::new(field.into()).unwrap();
    runtime.set_default_spell_check_provider(Some(Rc::new(|| {
        panic!("an opted-out field cannot create a platform checker");
    })));
    frame(&mut runtime);
    let field = runtime.tree().text_field_at(Offset::new(8., 12.)).unwrap();
    assert!(!runtime.tree().text_field_spell_check_enabled(field));
    controller.insert_text(" teh");
    frame(&mut runtime);
    assert!(!runtime.tree().text_field_spell_check_enabled(field));
    assert!(
        runtime
            .tree()
            .text_field_spell_check_results(field)
            .is_none()
    );
}

#[test]
fn an_editor_without_a_spell_configuration_stays_disabled() {
    assert_native_spell_service_stays_disabled(None);
}

#[test]
fn an_explicitly_disabled_configuration_never_uses_a_native_service() {
    assert_native_spell_service_stays_disabled(Some(SpellCheckConfiguration::disabled()));
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "spellCheckConfiguration must specify a misspelledTextStyle")]
fn assigning_an_enabled_configuration_without_a_style_asserts() {
    let _ = EditableText::new(TextEditingController::new())
        .spell_check_configuration(SpellCheckConfiguration::new());
}

#[test]
#[cfg(debug_assertions)]
fn requesting_spelling_without_a_service_reports_once_and_keeps_the_editor_disabled() {
    use incular_core::FlutterError;

    let reported = Rc::new(RefCell::new(Vec::new()));
    let editor = TextEditingController::with_text("A");
    let password = TextEditingController::with_text("hidden");
    let opted_in = SpellCheckConfiguration::new().misspelled_text_style(
        TextStyle::new()
            .color(MISSPELLING)
            .decoration(TextDecoration::UNDERLINE),
    );
    FlutterError::with_error_handler(
        {
            let reported = reported.clone();
            move |details| {
                if let Some(error) = details.flutter_error() {
                    reported.borrow_mut().push(error.to_string());
                }
            }
        },
        || {
            let mut runtime = Runtime::new(
                Column::new([
                    field(&editor, false, opted_in.clone()),
                    field(&password, true, opted_in),
                ])
                .into(),
            )
            .unwrap();
            frame(&mut runtime);
            let ids = runtime.tree().text_field_elements().collect::<Vec<_>>();
            assert_eq!(ids.len(), 2);
            assert!(
                ids.into_iter()
                    .all(|id| !runtime.tree().text_field_spell_check_enabled(id))
            );
            let notices = reported.borrow();
            assert_eq!(
                notices.len(),
                1,
                "the password editor must not request spelling"
            );
            assert!(notices[0].starts_with("Spell check was enabled, but no compatible platform or custom spelling service is available."));
            drop(notices);
            editor.insert_text("B");
            assert_eq!(editor.text(), "AB");
            frame(&mut runtime);
            assert_eq!(
                reported.borrow().len(),
                1,
                "the mounted editor should not report every frame"
            );
        },
    );
}

#[test]
#[cfg(debug_assertions)]
fn installing_platform_spelling_before_the_first_frame_cancels_the_pending_diagnostic() {
    use incular_core::FlutterError;

    let reported = Rc::new(Cell::new(0));
    let editor = TextEditingController::with_text("A");
    let config =
        SpellCheckConfiguration::new().misspelled_text_style(TextStyle::new().color(MISSPELLING));
    FlutterError::with_error_handler(
        {
            let reported = reported.clone();
            move |_| reported.set(reported.get() + 1)
        },
        || {
            let mut runtime = Runtime::new(field(&editor, false, config)).unwrap();
            runtime.set_default_spell_check_provider(Some(Rc::new(|| {
                Rc::new(Checker {
                    id: 0,
                    requests: Requests::default(),
                })
            })));
            frame(&mut runtime);
            let id = runtime.tree().text_field_elements().next().unwrap();
            assert!(runtime.tree().text_field_spell_check_enabled(id));
            assert_eq!(reported.get(), 0);
        },
    );
}

#[test]
fn late_native_answer_cannot_replace_the_newer_document() {
    let controller = TextEditingController::new();
    let requests: Requests = Rc::default();
    let config =
        SpellCheckConfiguration::new().misspelled_text_style(TextStyle::new().color(MISSPELLING));
    let mut runtime = Runtime::new(field(&controller, false, config)).unwrap();
    let captured = requests.clone();
    runtime.set_default_spell_check_provider(Some(Rc::new(move || {
        Rc::new(Checker {
            id: 0,
            requests: captured.clone(),
        })
    })));
    frame(&mut runtime);
    let id = runtime.tree().text_field_elements().next().unwrap();
    controller.insert_text("bad");
    controller.insert_text("der");
    let (_, _, later) = requests.borrow_mut().pop().unwrap();
    let (_, _, earlier) = requests.borrow_mut().pop().unwrap();
    later(Some(vec![SuggestionSpan::new(0..6, ["better"])]));
    earlier(Some(vec![SuggestionSpan::new(0..3, ["good"])]));
    frame(&mut runtime);
    assert_eq!(
        runtime
            .tree()
            .text_field_spell_check_results(id)
            .unwrap()
            .spell_checked_text,
        "badder"
    );
}

#[test]
fn private_mode_revokes_spelling_before_the_next_edit_and_late_reply() {
    let controller = TextEditingController::new();
    let requests: Requests = Rc::default();
    let private = incular_runtime::Signal::new(false);
    let config =
        SpellCheckConfiguration::new().misspelled_text_style(TextStyle::new().color(MISSPELLING));
    let root = incular_widgets::Builder::new({
        let controller = controller.clone();
        let private = private.clone();
        move |_| field(&controller, private.get(), config.clone())
    });
    let mut runtime = Runtime::new(root.into()).unwrap();
    let captured = requests.clone();
    runtime.set_default_spell_check_provider(Some(Rc::new(move || {
        Rc::new(Checker {
            id: 0,
            requests: captured.clone(),
        })
    })));
    frame(&mut runtime);
    controller.insert_text("old");
    let (_, _, late) = requests.borrow_mut().pop().unwrap();
    private.set(true);
    frame(&mut runtime);
    controller.insert_text("private");
    late(Some(vec![SuggestionSpan::new(0..3, ["new"])]));
    frame(&mut runtime);
    let id = runtime.tree().text_field_elements().next().unwrap();
    assert!(!runtime.tree().text_field_spell_check_enabled(id));
    assert!(runtime.tree().text_field_spell_check_results(id).is_none());
    assert!(requests.borrow().is_empty());
}
