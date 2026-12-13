//! Mounted Android-editor key precedence before the native mirror fallback.

use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Code, KeyboardEvent, KeyboardKey, NamedKey, Size, time::Instant};
use incular_platform::{TextInputClientId, TextInputCommand, WindowId};
use incular_runtime::{Application, Runtime, TextShortcutPlatform};
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{Column, EditableText, Focus, FocusNode, KeyEventResult};

fn frame(app: &mut Application, window: WindowId) {
    app.run_window_frame_at(
        window,
        Constraints::tight(Size::new(320., 180.)),
        Instant::now(),
    )
    .unwrap()
    .unwrap();
}

fn attached(app: &mut Application, window: WindowId) -> TextInputClientId {
    app.take_window_text_input_commands(window)
        .into_iter()
        .find_map(|command| match command {
            TextInputCommand::SetClient { configuration, .. } => Some(configuration.client),
            _ => None,
        })
        .expect("a real editor was attached")
}

fn left(down: bool) -> KeyboardEvent {
    let key = KeyboardKey::Named(NamedKey::ArrowLeft);
    if down {
        KeyboardEvent::key_down(key, Code::ArrowLeft)
    } else {
        KeyboardEvent::key_up(key, Code::ArrowLeft)
    }
}

#[test]
fn ime_key_obeys_the_mounted_route_before_fallback_and_rejects_old_clients() {
    let mode = Rc::new(Cell::new(KeyEventResult::Ignored));
    let calls = Rc::new(Cell::new(0));
    let move_focus = Rc::new(Cell::new(false));
    let first = FocusNode::new();
    let second = FocusNode::new();
    let draft = TextEditingController::with_text("abcdefghijklmnop");
    let other = TextEditingController::with_text("separate");
    let mut runtime = Runtime::new(
        Focus::new(Column::new([
            EditableText::new(draft.clone())
                .focus_node(first.clone())
                .text_direction(TextDirection::Ltr),
            EditableText::new(other.clone())
                .focus_node(second.clone())
                .text_direction(TextDirection::Ltr),
        ]))
        .on_key_event({
            let (mode, calls, move_focus, second) = (
                mode.clone(),
                calls.clone(),
                move_focus.clone(),
                second.clone(),
            );
            move |_, event| {
                if event.code != Code::ArrowLeft || !event.state.is_down() {
                    return KeyEventResult::Ignored;
                }
                calls.set(calls.get() + 1);
                if move_focus.get() {
                    second.request_focus();
                }
                mode.get()
            }
        })
        .into(),
    )
    .unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    let mut app = Application::from_runtime(runtime, |_| {});
    let window = app.primary_window();
    frame(&mut app, window);
    first.request_focus();
    frame(&mut app, window);
    assert!(first.has_primary_focus());
    let client = attached(&mut app, window);
    let range = TextSelection::new(4, 10);
    draft.set_selection(range);
    frame(&mut app, window);

    mode.set(KeyEventResult::Handled);
    assert!(app.handle_window_ime_key(window, client, left(true)));
    assert!(!app.handle_window_ime_key(window, client, left(false)));
    assert_eq!(calls.get(), 1);
    assert_eq!(draft.selection(), range);

    mode.set(KeyEventResult::Ignored);
    assert!(app.handle_window_ime_key(window, client, left(true)));
    assert!(!app.handle_window_ime_key(window, client, left(false)));
    assert_eq!(calls.get(), 2);
    assert_eq!(draft.selection(), TextSelection::collapsed(4));

    draft.set_selection(range);
    mode.set(KeyEventResult::SkipRemainingHandlers);
    assert!(!app.handle_window_ime_key(window, client, left(true)));
    assert!(!app.handle_window_ime_key(window, client, left(false)));
    assert_eq!(calls.get(), 3);
    assert_eq!(draft.selection(), range);

    // Even with a result that normally allows native fallback, moving focus
    // inside the callback does not give the old connection another edit.
    move_focus.set(true);
    assert!(app.handle_window_ime_key(window, client, left(true)));
    frame(&mut app, window);
    assert!(second.has_primary_focus());
    let replacement = attached(&mut app, window);
    assert_ne!(replacement, client);
    assert!(app.handle_window_ime_key(window, client, left(false)));
    assert!(app.handle_window_ime_key(window, client, left(true)));
    assert_eq!(calls.get(), 4);
    assert_eq!(draft.selection(), range);
    assert_eq!(other.text(), "separate");
}
