//! Flutter's selection toolbar triggers on text fields: a touch double tap
//! selects a word and shows the toolbar (`onDoubleTapDown` with
//! `shouldShowSelectionToolbar`), while a mouse double click does not; typed
//! text hides an open toolbar (`updateEditingValue`).

use incular_config::Constraints;
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size,
};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_widgets::{
    ContextMenuButtonType, EditableText, IgnorePointer, SizedBox, TextContextMenu, TextDirection,
    Widget,
    internal::{Key, TextEditingController},
};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

type Shown = Rc<RefCell<Vec<TextContextMenu>>>;

fn bounds() -> Constraints {
    Constraints::tight(Size::new(300., 40.))
}

fn mount(text: &str) -> (Runtime, TextEditingController, Shown) {
    let controller = TextEditingController::with_text(text);
    let shown: Shown = Rc::default();
    let field = EditableText::new(controller.clone())
        .text_direction(TextDirection::Ltr)
        .size(Size::new(300., 32.))
        .context_menu_builder({
            let shown = shown.clone();
            move |_, menu| {
                shown.borrow_mut().push(menu.clone());
                Widget::from(IgnorePointer::new(SizedBox::shrink())).with_key("toolbar content")
            }
        });
    let mut runtime = Runtime::new(Widget::from(field)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    runtime.run_frame(bounds()).unwrap();
    (runtime, controller, shown)
}

fn tap(runtime: &mut Runtime, position: Offset, kind: PointerDeviceKind, at: Instant) {
    for (phase, buttons) in [
        (PointerPhase::Down, PRIMARY_POINTER_BUTTON),
        (PointerPhase::Up, 0),
    ] {
        let _ = runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 3,
                kind,
                buttons,
                button: Some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
                phase,
                position,
            },
            at,
        );
    }
}

/// Two quick taps on the same spot: a double tap.
fn double_tap(runtime: &mut Runtime, kind: PointerDeviceKind) -> Instant {
    let position = Offset::new(12., 10.);
    let start = Instant::now();
    tap(runtime, position, kind, start);
    let second = start + Duration::from_millis(120);
    tap(runtime, position, kind, second);
    second + Duration::from_millis(10)
}

#[test]
fn touch_double_tap_selects_the_word_and_shows_the_toolbar() {
    let (mut runtime, controller, shown) = mount("hello world");
    let at = double_tap(&mut runtime, PointerDeviceKind::Touch);
    runtime.run_frame_at(bounds(), at).unwrap();
    assert_eq!(controller.selection().base, 0);
    assert_eq!(controller.selection().extent, 5);
    let menu = shown.borrow().last().cloned().expect("toolbar shown");
    assert!(
        menu.button_items
            .iter()
            .any(|item| item.button_type() == ContextMenuButtonType::Copy),
        "{menu:?}"
    );
}

#[test]
fn mouse_double_click_selects_the_word_without_the_toolbar() {
    let (mut runtime, controller, shown) = mount("hello world");
    let at = double_tap(&mut runtime, PointerDeviceKind::Mouse);
    runtime.run_frame_at(bounds(), at).unwrap();
    assert_eq!(controller.selection().extent, 5);
    assert!(shown.borrow().is_empty());
}

/// Whether the focused field's toolbar is open.
fn toolbar_open(runtime: &Runtime) -> bool {
    let field = runtime.focused_element().expect("focused field");
    runtime
        .tree()
        .text_field_context_menu(field)
        .is_some_and(|menu| menu.is_showing())
}

#[test]
fn typing_text_hides_the_open_toolbar() {
    let (mut runtime, _controller, _shown) = mount("hello world");
    let at = double_tap(&mut runtime, PointerDeviceKind::Touch);
    runtime.run_frame_at(bounds(), at).unwrap();
    assert!(toolbar_open(&runtime));
    let _ = runtime.handle_input(InputEvent::Text("x".into()));
    runtime.run_frame_at(bounds(), at).unwrap();
    assert!(!toolbar_open(&runtime));
}

#[test]
fn native_text_toolbar_request_shows_once_without_changing_selection() {
    use incular_platform::TextInputCommand;
    use incular_text::TextSelection;
    use serde_json::json;

    let (mut runtime, controller, shown) = mount("hello world");
    let start = Instant::now();
    tap(
        &mut runtime,
        Offset::new(12., 10.),
        PointerDeviceKind::Mouse,
        start,
    );
    runtime.run_frame_at(bounds(), start).unwrap();
    let client = runtime
        .take_text_input_commands()
        .into_iter()
        .find_map(|command| match command {
            TextInputCommand::SetClient { configuration, .. } => Some(configuration.client),
            _ => None,
        })
        .expect("mounted input attachment");
    let selection = TextSelection::new(0, 5);
    controller.set_selection(selection);
    runtime.run_frame(bounds()).unwrap();

    let show = |runtime: &mut Runtime, id| {
        let wire = json!({"method":"TextInputClient.showToolbar", "args":[id,0,1]});
        runtime
            .handle_flutter_text_toolbar_call(wire.to_string().as_bytes())
            .unwrap()
    };
    assert_eq!(show(&mut runtime, client.get() + 1), Some(false));
    assert!(!toolbar_open(&runtime));
    assert_eq!(show(&mut runtime, client.get()), Some(true));
    runtime.run_frame(bounds()).unwrap();
    let builds = shown.borrow().len();
    assert!(builds > 0);
    assert_eq!(controller.selection(), selection);
    assert_eq!(show(&mut runtime, client.get()), Some(false));
    runtime.run_frame(bounds()).unwrap();
    assert_eq!(shown.borrow().len(), builds);
}

#[test]
fn direct_context_menu_replaces_the_focused_editor_toolbar_without_losing_focus() {
    use incular_core::Color;
    use incular_platform::TextInputCommand;
    use incular_text::TextSelection;
    use incular_widgets::{ContextMenuController, internal::Key};
    use serde_json::json;

    let editor = TextEditingController::with_text("hello world");
    let direct = ContextMenuController::new();
    let manual = Key::from("direct menu");
    let built_in = Key::from("editor menu");
    let field = EditableText::new(editor.clone())
        .text_direction(TextDirection::Ltr)
        .size(Size::new(400., 40.))
        .context_menu_builder({
            let built_in = built_in.clone();
            move |_, _| Widget::box_(Size::new(70., 20.), Color::WHITE).with_key(built_in.clone())
        });
    let mut runtime = Runtime::new(direct.host(field)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    runtime.run_frame(bounds()).unwrap();
    tap(
        &mut runtime,
        Offset::new(12., 10.),
        PointerDeviceKind::Mouse,
        Instant::now(),
    );
    runtime.run_frame(bounds()).unwrap();
    let field = runtime.focused_element().unwrap();
    let state = TextSelection::new(0, 5);
    editor.set_selection(state);
    runtime.run_frame(bounds()).unwrap();
    let client = runtime
        .take_text_input_commands()
        .into_iter()
        .find_map(|command| match command {
            TextInputCommand::SetClient { configuration, .. } => Some(configuration.client),
            _ => None,
        })
        .expect("mounted input attachment");
    let request =
        json!({"method":"TextInputClient.showToolbar", "args":[client.get(),0,1]}).to_string();
    let was_visible = |runtime: &Runtime, key: &Key| runtime.tree().element_with_key(key).is_some();

    assert_eq!(
        runtime
            .handle_flutter_text_toolbar_call(request.as_bytes())
            .unwrap(),
        Some(true)
    );
    runtime.run_frame(bounds()).unwrap();
    assert!(was_visible(&runtime, &built_in));

    direct.show({
        let manual = manual.clone();
        move |_| Widget::box_(Size::new(48., 20.), Color::WHITE).with_key(manual.clone())
    });
    runtime.run_frame(bounds()).unwrap();
    assert!(!was_visible(&runtime, &built_in));
    assert!(was_visible(&runtime, &manual));
    assert_eq!(runtime.focused_element(), Some(field));
    assert_eq!(editor.selection(), state);

    assert_eq!(
        runtime
            .handle_flutter_text_toolbar_call(request.as_bytes())
            .unwrap(),
        Some(true)
    );
    runtime.run_frame(bounds()).unwrap();
    assert!(was_visible(&runtime, &built_in));
    assert!(!was_visible(&runtime, &manual));
    assert!(!direct.remove());
    assert_eq!(runtime.focused_element(), Some(field));
    assert_eq!(editor.selection(), state);
}

#[test]
fn deletion_preserves_the_toolbar_on_a_no_op_and_closes_it_for_an_edit() {
    use incular_core::{Code, KeyboardEvent, KeyboardKey, NamedKey};
    use incular_platform::TextInputCommand;
    use incular_text::TextSelection;
    use serde_json::json;

    for (key, code, caret, remaining, visible) in [
        (NamedKey::Backspace, Code::Backspace, 0, "abc", true),
        (NamedKey::Delete, Code::Delete, 3, "abc", true),
        (NamedKey::Delete, Code::Delete, 1, "ac", false),
    ] {
        let (mut runtime, controller, _) = mount("abc");
        let start = Instant::now();
        tap(
            &mut runtime,
            Offset::new(12., 10.),
            PointerDeviceKind::Mouse,
            start,
        );
        let selection = TextSelection::collapsed(caret);
        controller.set_selection(selection);
        runtime.run_frame_at(bounds(), start).unwrap();
        let focused = runtime.focused_element().unwrap();
        let client = runtime
            .take_text_input_commands()
            .into_iter()
            .find_map(|command| match command {
                TextInputCommand::SetClient { configuration, .. } => Some(configuration.client),
                _ => None,
            })
            .expect("mounted input client");
        let wire = json!({"method": "TextInputClient.showToolbar", "args": [client.get(), 0, 1]});
        assert_eq!(
            runtime
                .handle_flutter_text_toolbar_call(wire.to_string().as_bytes())
                .unwrap(),
            Some(true)
        );
        runtime.run_frame(bounds()).unwrap();
        assert!(toolbar_open(&runtime));

        let key = KeyboardKey::Named(key);
        let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_down(key.clone(), code)));
        let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_up(key, code)));
        runtime.run_frame(bounds()).unwrap();
        assert_eq!(controller.text(), remaining, "{code:?} at {caret}");
        assert_eq!(controller.selection(), selection);
        assert_eq!(runtime.focused_element(), Some(focused));
        assert_eq!(toolbar_open(&runtime), visible, "{code:?} at {caret}");
    }
}

#[test]
fn explicit_toolbar_shows_for_focused_empty_and_nonempty_values() {
    let (mut runtime, controller, shown) = mount("");
    let field = runtime.tree().text_field_elements().next().unwrap();
    let toolbar = Key::from("toolbar content");
    runtime.set_clipboard_text("Clipboard data");
    assert!(!runtime.show_editable_text_toolbar(field));
    assert!(shown.borrow().is_empty());
    assert!(runtime.tree().element_with_key(&toolbar).is_none());

    tap(
        &mut runtime,
        Offset::new(12., 10.),
        PointerDeviceKind::Mouse,
        Instant::now(),
    );
    runtime.run_frame(bounds()).unwrap();
    assert_eq!(runtime.focused_element(), Some(field));
    for initial in ["", "blah"] {
        assert_eq!(controller.text(), initial);
        let before = controller.with_value(Clone::clone);
        runtime.take_text_input_commands();
        assert!(runtime.show_editable_text_toolbar(field));
        assert!(!runtime.show_editable_text_toolbar(field));
        runtime.run_frame(bounds()).unwrap();
        assert!(toolbar_open(&runtime));
        assert!(runtime.tree().element_with_key(&toolbar).is_some());
        assert!(
            shown
                .borrow()
                .last()
                .unwrap()
                .button_items
                .iter()
                .any(|item| item.button_type() == ContextMenuButtonType::Paste)
        );
        assert_eq!(runtime.focused_element(), Some(field));
        assert_eq!(controller.with_value(Clone::clone), before);
        assert!(runtime.take_text_input_commands().is_empty());
        runtime.hide_editable_text_toolbar(field, true);
        runtime.run_frame(bounds()).unwrap();
        assert!(!toolbar_open(&runtime));
        assert!(runtime.tree().element_with_key(&toolbar).is_none());
        if initial.is_empty() {
            controller.set_text("blah");
            runtime.run_frame(bounds()).unwrap();
        }
    }
}

#[test]
fn escape_dismisses_empty_editor_toolbar_without_unfocusing_or_changing_selection() {
    use incular_core::{Code, KeyboardEvent, KeyboardKey, NamedKey};

    let (mut runtime, controller, _) = mount("");
    let field = runtime.tree().text_field_elements().next().unwrap();
    runtime.set_clipboard_text("Clipboard data");
    assert!(runtime.request_text_input_focus_for(field));
    runtime.run_frame(bounds()).unwrap();
    assert!(runtime.show_editable_text_toolbar(field));
    runtime.run_frame(bounds()).unwrap();
    assert!(toolbar_open(&runtime));
    let selection = controller.selection();
    let key = KeyboardKey::Named(NamedKey::Escape);
    assert!(runtime.dispatch_keyboard_event(KeyboardEvent::key_down(key.clone(), Code::Escape)));
    let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_up(key, Code::Escape)));
    runtime.run_frame(bounds()).unwrap();
    assert!(!toolbar_open(&runtime));
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("toolbar content"))
            .is_none()
    );
    assert_eq!(runtime.focused_element(), Some(field));
    assert_eq!(controller.selection(), selection);
}

#[test]
fn clear_from_the_text_client_still_allows_a_new_toolbar() {
    use incular_platform::TextInputCommand;
    use incular_text::TextSelection;
    use serde_json::json;

    let (mut runtime, controller, shown) = mount("blah");
    let field = runtime.tree().text_field_elements().next().unwrap();
    runtime.set_clipboard_text("Clipboard data");
    assert!(runtime.request_text_input_focus_for(field));
    controller.set_selection(TextSelection::new(0, 4));
    runtime.run_frame(bounds()).unwrap();
    let client = runtime
        .take_text_input_commands()
        .into_iter()
        .find_map(|command| match command {
            TextInputCommand::SetClient { configuration, .. } => Some(configuration.client),
            _ => None,
        })
        .expect("mounted input client");
    assert!(shown.borrow().is_empty());
    let clear = json!({"method": "TextInputClient.updateEditingState", "args": [
        client.get(), {"text": "", "selectionBase": -1, "selectionExtent": -1,
            "selectionAffinity": "TextAffinity.downstream", "selectionIsDirectional": false,
            "composingBase": -1, "composingExtent": -1}
    ]});
    assert_eq!(
        runtime
            .handle_flutter_text_input_editing_call(clear.to_string().as_bytes())
            .unwrap(),
        Some(true)
    );
    runtime.run_frame(bounds()).unwrap();
    assert_eq!(controller.text(), "");
    assert_eq!(controller.selection(), TextSelection::collapsed(0));
    assert!(runtime.show_editable_text_toolbar(field));
    runtime.run_frame(bounds()).unwrap();
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("toolbar content"))
            .is_some()
    );
    assert_eq!(
        shown
            .borrow()
            .last()
            .unwrap()
            .button_items
            .iter()
            .map(|item| item.button_type())
            .collect::<Vec<_>>(),
        [ContextMenuButtonType::Paste]
    );
    assert_eq!(runtime.focused_element(), Some(field));
}

#[test]
fn editor_dismiss_intent_hides_its_toolbar_before_invoking_the_ancestor_action() {
    use incular_core::{Code, KeyboardEvent, KeyboardKey, Modifiers, NamedKey};
    use incular_widgets::{
        ActionResult, ActionScope, Actions, DismissIntent, Intent, LogicalShortcutKey,
        ShortcutScope, Shortcuts,
    };
    use std::cell::Cell;

    for input in ["default", "rebound", "direct"] {
        let controller = TextEditingController::with_text("hello world");
        let field = EditableText::new(controller.clone())
            .text_direction(TextDirection::Ltr)
            .context_menu_builder(|_, _| {
                Widget::from(SizedBox::shrink()).with_key("local toolbar")
            });
        let ancestor_calls = Rc::new(Cell::new(0));
        let mut actions = Actions::<DismissIntent>::typed();
        actions.register(DismissIntent, {
            let calls = ancestor_calls.clone();
            move || calls.set(calls.get() + 1)
        });
        let mut shortcuts = Shortcuts::<DismissIntent>::typed();
        shortcuts.bind_logical(
            LogicalShortcutKey::new(KeyboardKey::Named(NamedKey::F8), Modifiers::empty()),
            DismissIntent,
        );
        let root = ShortcutScope::new(
            Rc::new(shortcuts),
            ActionScope::new(Rc::new(actions), field),
        );
        let mut runtime = Runtime::new(root.into()).unwrap();
        runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
        runtime.run_frame(bounds()).unwrap();
        let field = runtime.tree().text_field_elements().next().unwrap();
        assert!(runtime.request_text_input_focus_for(field));
        let selection = incular_text::TextSelection::new(0, 5);
        controller.set_selection(selection);
        runtime.run_frame(bounds()).unwrap();
        assert!(runtime.show_editable_text_toolbar(field));
        runtime.run_frame(bounds()).unwrap();
        assert!(toolbar_open(&runtime));

        if input == "default" {
            let escape = KeyboardKey::Named(NamedKey::Escape);
            let mut down = KeyboardEvent::key_down(escape.clone(), Code::Escape);
            down.modifiers = Modifiers::CONTROL;
            let mut up = KeyboardEvent::key_up(escape, Code::Escape);
            up.modifiers = Modifiers::CONTROL;
            assert!(
                !runtime.dispatch_keyboard_event(down),
                "Control+Escape is not dismissal"
            );
            runtime.dispatch_keyboard_event(up);
            runtime.run_frame(bounds()).unwrap();
            assert!(toolbar_open(&runtime));
            assert_eq!(ancestor_calls.get(), 0);
        }

        let dismiss = |runtime: &mut Runtime| {
            let (key, code) = match input {
                "default" => (NamedKey::Escape, Code::Escape),
                "rebound" => (NamedKey::F8, Code::F8),
                _ => {
                    return runtime
                        .invoke_action_at(field, &Intent::<DismissIntent>::new(DismissIntent))
                        == Some(ActionResult::Handled);
                }
            };
            let key = KeyboardKey::Named(key);
            let handled =
                runtime.dispatch_keyboard_event(KeyboardEvent::key_down(key.clone(), code));
            runtime.dispatch_keyboard_event(KeyboardEvent::key_up(key, code));
            handled
        };
        assert!(dismiss(&mut runtime), "{input}");
        runtime.run_frame(bounds()).unwrap();
        assert!(!toolbar_open(&runtime), "{input}");
        assert!(
            runtime
                .tree()
                .element_with_key(&Key::from("local toolbar"))
                .is_none(),
            "{input}"
        );
        assert_eq!(ancestor_calls.get(), 0, "{input}");
        assert_eq!(runtime.focused_element(), Some(field), "{input}");
        assert_eq!(controller.selection(), selection, "{input}");

        assert!(dismiss(&mut runtime), "{input}");
        assert_eq!(ancestor_calls.get(), 1, "{input}");
    }
}

#[test]
fn async_clipboard_presence_only_refreshes_the_visible_toolbar_that_asked() {
    use incular_platform::{
        Clipboard, ClipboardCapabilities, ClipboardError, ClipboardWriteReport, DataTransfer,
        MemoryClipboard, TransferReadRequest,
    };

    type Replies = Rc<RefCell<Vec<Box<dyn FnOnce(bool) + Send>>>>;

    struct Host(Replies);
    impl Clipboard for Host {
        fn capabilities(&self) -> ClipboardCapabilities {
            MemoryClipboard::default().capabilities()
        }
        fn read(&mut self, _: TransferReadRequest) -> Result<DataTransfer, ClipboardError> {
            panic!("a deferred presence check must not read the synchronous clipboard");
        }
        fn write(&mut self, _: DataTransfer) -> Result<ClipboardWriteReport, ClipboardError> {
            panic!("a presence check must not write");
        }
        fn uses_async_text_presence(&self) -> bool {
            true
        }
        fn query_text_presence(&mut self, done: Box<dyn FnOnce(bool) + Send>) {
            self.0.borrow_mut().push(done);
        }
    }

    let (mut runtime, controller, shown) = mount("");
    let replies = Replies::default();
    runtime.set_clipboard(Box::new(Host(replies.clone())));
    let field = runtime.tree().text_field_elements().next().unwrap();
    assert!(runtime.request_text_input_focus_for(field));
    runtime.run_frame(bounds()).unwrap();
    let press = |runtime: &mut Runtime| {
        assert!(runtime.show_editable_text_toolbar(field));
        runtime.run_frame(bounds()).unwrap();
        assert!(shown.borrow().last().unwrap().button_items.is_empty());
    };
    let reply = || {
        replies
            .borrow_mut()
            .pop()
            .expect("a current presence check")
    };
    let toolbar = Key::from("toolbar content");

    press(&mut runtime);
    let dismissed = reply();
    runtime.hide_editable_text_toolbar(field, true);
    runtime.run_frame(bounds()).unwrap();
    dismissed(true);
    runtime.run_frame(bounds()).unwrap();
    assert!(runtime.tree().element_with_key(&toolbar).is_none());

    press(&mut runtime);
    let obsolete = reply();
    runtime.hide_editable_text_toolbar(field, true);
    runtime.run_frame(bounds()).unwrap();
    press(&mut runtime);
    let current = reply();
    let identity = runtime.tree().element_with_key(&toolbar).unwrap();
    obsolete(true);
    runtime.run_frame(bounds()).unwrap();
    assert!(shown.borrow().last().unwrap().button_items.is_empty());
    current(true);
    runtime.run_frame(bounds()).unwrap();
    assert_eq!(runtime.tree().element_with_key(&toolbar), Some(identity));
    let menu = shown.borrow();
    let [paste] = menu.last().unwrap().button_items.as_slice() else {
        panic!("one Paste item")
    };
    assert_eq!(paste.button_type(), ContextMenuButtonType::Paste);
    assert_eq!(runtime.focused_element(), Some(field));
    assert_eq!(controller.text(), "");
}
