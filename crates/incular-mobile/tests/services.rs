//! What the phone offers reaches the app's fields and pages.

use incular_config::{Constraints, ContentSensitivity, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_mobile::{MobileEngine, MouseCursor, SystemChromeCommand};
use incular_platform::{
    KeyboardInsertedContent, PhysicalSize, SpellCheckCallback, SpellCheckService, SuggestionSpan,
    TextInputClientId, TextInputCommand,
};
use incular_runtime::{Application, RuntimeWake, Signal};
use incular_text::{TextEditingController, TextStyle};
use incular_widgets::{
    ContentInsertionConfiguration, Directionality, EditableText, MouseRegion, SensitiveContent,
    SpellCheckConfiguration, Widget,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

const PAGE: Size = Size {
    width: 200.,
    height: 60.,
};

struct Asleep;

impl RuntimeWake for Asleep {
    fn wake(&self) {}
}

fn engine(root: impl Fn() -> Widget + 'static) -> MobileEngine {
    let application =
        Application::new(move |_| Directionality::new(TextDirection::Ltr, root()).into()).unwrap();
    let mut engine = MobileEngine::new(application, Arc::new(Asleep));
    engine.surface_changed(PhysicalSize::new(200, 60), 1.);
    engine
}

fn frame(engine: &mut MobileEngine) {
    let id = engine.window_id().unwrap();
    let frame = engine
        .application_mut()
        .run_window_frame_at(id, Constraints::tight(PAGE), Instant::now())
        .unwrap();
    assert!(frame.is_some(), "a sized window lays out");
    engine.process_runtime_work();
}

fn client(engine: &mut MobileEngine) -> TextInputClientId {
    engine
        .take_text_input_commands()
        .into_iter()
        .find_map(|command| match command {
            TextInputCommand::SetClient { configuration, .. } => Some(configuration.client),
            _ => None,
        })
        .expect("the field asks for the keyboard")
}

struct Checker(Rc<RefCell<Vec<String>>>);

impl SpellCheckService for Checker {
    fn fetch_spell_check_suggestions(
        &self,
        _locale: &incular_config::Locale,
        text: &str,
        done: SpellCheckCallback,
    ) {
        self.0.borrow_mut().push(text.to_owned());
        done(Some(vec![SuggestionSpan {
            range: 0..text.len(),
            suggestions: vec!["hello".into()],
        }]));
    }
}

#[test]
fn a_field_without_its_own_checker_uses_the_phones() {
    let controller = TextEditingController::with_text("helo");
    let mut engine = engine({
        let controller = controller.clone();
        move || {
            EditableText::new(controller.clone())
                .autofocus(true)
                .spell_check_configuration(
                    SpellCheckConfiguration::new().misspelled_text_style(TextStyle::new()),
                )
                .into()
        }
    });
    frame(&mut engine);
    let asked = Rc::new(RefCell::new(Vec::new()));
    engine.set_spell_checker(Some(Rc::new(Checker(asked.clone()))));
    frame(&mut engine);
    let client = client(&mut engine);
    let type_text = |engine: &mut MobileEngine, text: &str| {
        engine.platform_event(incular_platform::PlatformEvent::TextEditingStateForClient {
            client,
            state: incular_platform::TextInputState {
                text: text.into(),
                selection_start: text.len(),
                selection_end: text.len(),
                composing: None,
            },
        });
        frame(engine);
    };
    type_text(&mut engine, "helo w");
    assert_eq!(asked.borrow().last().map(String::as_str), Some("helo w"));

    let before = asked.borrow().len();
    engine.set_spell_checker(None);
    type_text(&mut engine, "helo wo");
    assert_eq!(asked.borrow().len(), before, "the user turned it off");
}

#[test]
fn only_the_field_the_keyboard_types_in_takes_its_pictures() {
    let taken = Rc::new(RefCell::new(Vec::new()));
    let mut engine = engine({
        let taken = taken.clone();
        move || {
            let taken = taken.clone();
            EditableText::new(TextEditingController::new())
                .autofocus(true)
                .content_insertion_configuration(ContentInsertionConfiguration::new(
                    move |content| taken.borrow_mut().push(content.uri),
                ))
                .into()
        }
    });
    frame(&mut engine);
    let client = client(&mut engine);
    let picture = |mime_type: &str| KeyboardInsertedContent {
        mime_type: mime_type.into(),
        uri: "content://keyboard/cat.gif".into(),
        data: Some(vec![1, 2, 3]),
    };
    assert!(!engine.insert_keyboard_content(TextInputClientId(9999), picture("image/gif")));
    assert!(!engine.insert_keyboard_content(client, picture("video/mp4")));
    assert!(taken.borrow().is_empty());
    assert!(engine.insert_keyboard_content(client, picture("image/gif")));
    assert_eq!(*taken.borrow(), ["content://keyboard/cat.gif"]);
}

#[test]
fn a_sensitive_page_asks_the_view_to_hide_and_gives_its_setting_back() {
    let secret = Signal::new(false);
    let mut engine = engine({
        let secret = secret.clone();
        move || {
            let child = Widget::box_(PAGE, Color::WHITE);
            if secret.get() {
                SensitiveContent::new(child).into()
            } else {
                child
            }
        }
    });
    engine.set_content_sensitivity(ContentSensitivity::AutoSensitive);
    frame(&mut engine);
    assert!(engine.take_system_chrome_commands().is_empty());

    for (shown, expected) in [
        (true, ContentSensitivity::Sensitive),
        (false, ContentSensitivity::AutoSensitive),
    ] {
        secret.set(shown);
        frame(&mut engine);
        assert_eq!(
            engine.take_system_chrome_commands(),
            [SystemChromeCommand::ContentSensitivity(expected)]
        );
    }
}

#[test]
fn a_cursor_is_reported_once_per_change() {
    use incular_core::{PointerDeviceKind, PointerPhase, time::Duration};
    let mut engine = engine(|| {
        MouseRegion::new(Widget::box_(PAGE, Color::WHITE))
            .cursor(MouseCursor::ZoomIn)
            .into()
    });
    frame(&mut engine);
    assert_eq!(engine.take_mouse_cursor(), None);
    for phase in [PointerPhase::Enter, PointerPhase::Move] {
        engine.touch(incular_mobile::TouchSample {
            pointer: 1,
            device: 1,
            phase,
            kind: PointerDeviceKind::Mouse,
            x: 10.,
            y: 10.,
            pressure: None,
            buttons: 0,
            button: None,
            stylus: None,
            age: Duration::ZERO,
            embedder_id: 0,
        });
    }
    frame(&mut engine);
    assert_eq!(engine.take_mouse_cursor(), Some(MouseCursor::ZoomIn));
    assert_eq!(engine.take_mouse_cursor(), None);
}
