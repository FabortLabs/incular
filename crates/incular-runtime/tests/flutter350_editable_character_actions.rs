use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{Code, KeyState, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Size};
use incular_runtime::{
    FlutterEngineKeyData, FlutterEngineKeyEvent, FlutterKeyTransit, KeyMessage, Runtime,
    TextShortcutPlatform,
};
use incular_text::{TextAffinity, TextAlign, TextEditingController, TextSelection};
use incular_widgets::{
    Actions, AndroidRawKeyData, EditableText, ExtendSelectionByCharacterIntent, FocusNode,
    FocusableActionDetector, LogicalShortcutKey, Shortcuts, WebRawKeyData, Widget,
};

const DOCUMENT: &str =
    "Now is the time for\nall good people\nto come to the aid\nof their country.";
const FORWARD: ExtendSelectionByCharacterIntent = ExtendSelectionByCharacterIntent::new(true, true);

fn editor(controller: &TextEditingController) -> EditableText {
    controller.set_selection_with_affinity(TextSelection::collapsed(0), TextAffinity::Upstream);
    EditableText::new(controller.clone())
        .autofocus(true)
        .text_direction(TextDirection::Ltr)
        .text_align(TextAlign::Right)
        .max_lines(Some(10))
        .size(Size::new(400., 170.))
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(400., 200.)))
        .unwrap();
}

fn mount(widget: Widget) -> Runtime {
    let mut runtime = Runtime::new(widget).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    frame(&mut runtime);
    assert!(runtime.focused_element().is_some());
    runtime
}

fn send(runtime: &mut Runtime, code: Code, key: KeyboardKey, control: bool) {
    if control {
        let _ = runtime.dispatch_keyboard_event(KeyboardEvent::key_down(
            KeyboardKey::Named(NamedKey::Control),
            Code::ControlLeft,
        ));
    }
    let modifiers = if control {
        Modifiers::CONTROL
    } else {
        Modifiers::empty()
    };
    assert!(runtime.dispatch_keyboard_event(KeyboardEvent {
        modifiers,
        ..KeyboardEvent::key_down(key.clone(), code)
    }));
    let _ = runtime.dispatch_keyboard_event(KeyboardEvent {
        modifiers,
        ..KeyboardEvent::key_up(key, code)
    });
    if control {
        let _ = runtime.dispatch_keyboard_event(KeyboardEvent::key_up(
            KeyboardKey::Named(NamedKey::Control),
            Code::ControlLeft,
        ));
    }
    frame(runtime);
}

#[test]
fn an_explicit_typed_shortcut_can_rebind_arrows_and_clipboard_keys_to_forward_motion() {
    let cases = [
        (
            Code::ArrowLeft,
            KeyboardKey::Named(NamedKey::ArrowLeft),
            false,
        ),
        (Code::KeyX, KeyboardKey::Character("x".into()), true),
        (Code::KeyC, KeyboardKey::Character("c".into()), true),
        (Code::KeyV, KeyboardKey::Character("v".into()), true),
        (Code::KeyA, KeyboardKey::Character("a".into()), true),
    ];
    let mut keys = Shortcuts::<ExtendSelectionByCharacterIntent>::typed();
    let text = TextEditingController::with_text(DOCUMENT);
    for (_, key, ctrl) in &cases {
        keys.bind_logical(
            LogicalShortcutKey::new(
                key.clone(),
                if *ctrl {
                    Modifiers::CONTROL
                } else {
                    Modifiers::empty()
                },
            ),
            FORWARD,
        );
    }
    let mut runtime = mount(
        FocusableActionDetector::new(editor(&text))
            .shortcuts(Rc::new(keys))
            .into(),
    );
    send(
        &mut runtime,
        Code::ArrowRight,
        KeyboardKey::Named(NamedKey::ArrowRight),
        false,
    );
    assert_eq!(text.selection(), TextSelection::collapsed(1));
    for (code, key, ctrl) in cases {
        text.set_selection(TextSelection::collapsed(0));
        frame(&mut runtime);
        send(&mut runtime, code, key, ctrl);
        assert_eq!(text.selection(), TextSelection::collapsed(1), "{code:?}");
        assert_eq!(text.text(), DOCUMENT);
    }
}

#[test]
fn the_nearest_typed_action_can_replace_the_default_arrow_edit() {
    let mut actions = Actions::<ExtendSelectionByCharacterIntent>::typed();
    let called = Rc::new(Cell::new(0));
    let observed = called.clone();
    actions.register(FORWARD, move || observed.set(observed.get() + 1));
    let text = TextEditingController::with_text(DOCUMENT);
    let mut runtime = mount(
        FocusableActionDetector::new(editor(&text))
            .actions(Rc::new(actions))
            .into(),
    );
    send(
        &mut runtime,
        Code::ArrowRight,
        KeyboardKey::Named(NamedKey::ArrowRight),
        false,
    );
    assert_eq!(called.get(), 1);
    assert_eq!(text.selection(), TextSelection::collapsed(0));
    assert_eq!(text.text(), DOCUMENT);
}

fn platform_arrow_action_calls(web: bool, combined: bool) -> u32 {
    let mut actions = Actions::<ExtendSelectionByCharacterIntent>::typed();
    let calls = Rc::new(Cell::new(0));
    let observed = calls.clone();
    actions.register(FORWARD, move || observed.set(observed.get() + 1));
    let text = TextEditingController::with_text("test\ntest");
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(
        FocusableActionDetector::new(editor(&text).focus_node(focus.clone()))
            .actions(Rc::new(actions))
            .into(),
    )
    .unwrap();
    runtime.set_browser_text_input(web);
    runtime.set_text_target_platform(if web {
        TargetPlatform::Linux
    } else {
        TargetPlatform::Android
    });
    frame(&mut runtime);
    assert!(focus.has_primary_focus());

    let mut transit = FlutterKeyTransit::default();
    if combined {
        transit.handle_key_data(
            FlutterEngineKeyData::Event(FlutterEngineKeyEvent::new(
                KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::ArrowRight), Code::ArrowRight),
                false,
            )),
            |message| runtime.dispatch_key_message(message),
        );
        assert_eq!(calls.get(), 0, "a combined packet waits for its raw event");
    }
    let raw = if web {
        WebRawKeyData {
            code: "ArrowRight".into(),
            key: "ArrowRight".into(),
            key_code: 39,
            location: 0,
            meta_state: 0,
        }
        .into_event(KeyState::Down, false, false)
    } else {
        AndroidRawKeyData {
            key_code: 22,
            scan_code: 106,
            ..AndroidRawKeyData::default()
        }
        .into_event(KeyState::Down, None)
    };
    transit.handle_raw_key(raw, |message| runtime.dispatch_key_message(message));
    frame(&mut runtime);
    assert!(focus.has_primary_focus());
    assert_eq!(text.selection(), TextSelection::collapsed(0));
    assert_eq!(text.text(), "test\ntest");
    calls.get()
}

#[test]
fn both_android_key_transits_call_the_mounted_arrow_action_without_editing() {
    for combined in [false, true] {
        assert_eq!(
            platform_arrow_action_calls(false, combined),
            1,
            "combined={combined}"
        );
    }
}

#[test]
fn both_web_key_transits_leave_arrows_to_the_browser_without_the_ancestor_action() {
    let actual = [false, true].map(|combined| platform_arrow_action_calls(true, combined));
    assert_eq!(actual, [0, 0], "raw-only and combined ancestor calls");
}

#[test]
fn the_browser_host_caret_moves_without_a_default_ancestor_action() {
    let calls = Rc::new(Cell::new(0));
    let observed = calls.clone();
    let mut actions = Actions::<ExtendSelectionByCharacterIntent>::typed();
    actions.register(FORWARD, move || observed.set(observed.get() + 1));
    let observed = calls.clone();
    actions.register(
        ExtendSelectionByCharacterIntent::new(false, true),
        move || observed.set(observed.get() + 1),
    );
    let text = TextEditingController::with_text("test\ntest");
    let mut runtime = mount(
        FocusableActionDetector::new(editor(&text))
            .actions(Rc::new(actions))
            .into(),
    );
    runtime.set_browser_text_input(true);
    send(
        &mut runtime,
        Code::ArrowRight,
        KeyboardKey::Named(NamedKey::ArrowRight),
        false,
    );
    assert_eq!(calls.get(), 0);
    assert_eq!(text.selection(), TextSelection::collapsed(1));
    send(
        &mut runtime,
        Code::ArrowLeft,
        KeyboardKey::Named(NamedKey::ArrowLeft),
        false,
    );
    assert_eq!(calls.get(), 0);
    assert_eq!(text.selection(), TextSelection::collapsed(0));
    assert_eq!(text.text(), "test\ntest");
}

#[test]
fn the_browser_still_honors_a_shortcut_explicitly_bound_in_the_widget_tree() {
    let calls = Rc::new(Cell::new(0));
    let observed = calls.clone();
    let mut actions = Actions::<ExtendSelectionByCharacterIntent>::typed();
    actions.register(FORWARD, move || observed.set(observed.get() + 1));
    let mut shortcuts = Shortcuts::<ExtendSelectionByCharacterIntent>::typed();
    shortcuts.bind_logical(
        LogicalShortcutKey::new(KeyboardKey::Named(NamedKey::ArrowRight), Modifiers::empty()),
        FORWARD,
    );
    let text = TextEditingController::with_text("test\ntest");
    let mut runtime = mount(
        FocusableActionDetector::new(editor(&text))
            .actions(Rc::new(actions))
            .shortcuts(Rc::new(shortcuts))
            .into(),
    );
    runtime.set_browser_text_input(true);
    send(
        &mut runtime,
        Code::ArrowRight,
        KeyboardKey::Named(NamedKey::ArrowRight),
        false,
    );
    assert_eq!(calls.get(), 1);
    assert_eq!(text.selection(), TextSelection::collapsed(0));
}

#[test]
fn browser_ownership_uses_logical_keys_and_does_not_swallow_shift_arrows() {
    let text = TextEditingController::with_text("test\ntest");
    let mut runtime = mount(editor(&text).into());
    runtime.set_browser_text_input(true);
    let send_compat = |runtime: &mut Runtime, key: KeyboardKey, code: Code, modifiers| {
        let handled = runtime.dispatch_key_message(KeyMessage::Typed(KeyboardEvent {
            modifiers,
            ..KeyboardEvent::key_down(key.clone(), code)
        }));
        let _ = runtime.dispatch_key_message(KeyMessage::Typed(KeyboardEvent {
            modifiers,
            ..KeyboardEvent::key_up(key, code)
        }));
        frame(runtime);
        handled
    };
    assert!(!send_compat(
        &mut runtime,
        KeyboardKey::Named(NamedKey::ArrowRight),
        Code::KeyQ,
        Modifiers::empty()
    ));
    assert_eq!(text.selection(), TextSelection::collapsed(0));
    assert!(send_compat(
        &mut runtime,
        KeyboardKey::Named(NamedKey::ArrowRight),
        Code::ArrowRight,
        Modifiers::SHIFT
    ));
    assert_eq!(text.selection(), TextSelection::new(0, 1));
    assert!(!send_compat(
        &mut runtime,
        KeyboardKey::Named(NamedKey::Backspace),
        Code::Backspace,
        Modifiers::empty()
    ));
    assert_eq!(text.text(), "test\ntest");
    assert_eq!(text.selection(), TextSelection::new(0, 1));
    send(
        &mut runtime,
        Code::Backspace,
        KeyboardKey::Named(NamedKey::Backspace),
        false,
    );
    assert_eq!(text.text(), "est\ntest");
    runtime.set_clipboard_text("clipboard");
    assert!(!send_compat(
        &mut runtime,
        KeyboardKey::Named(NamedKey::Insert),
        Code::Insert,
        Modifiers::SHIFT,
    ));
    assert!(!send_compat(
        &mut runtime,
        KeyboardKey::Character("z".into()),
        Code::KeyZ,
        Modifiers::CONTROL,
    ));
    assert_eq!(text.text(), "est\ntest");
    // The same key of a Russian keyboard.
    assert!(!send_compat(
        &mut runtime,
        KeyboardKey::Character("я".into()),
        Code::KeyZ,
        Modifiers::CONTROL,
    ));
    assert_eq!(text.text(), "est\ntest");
}

#[test]
fn macos_host_selectors_use_the_same_mounted_action_override() {
    use serde_json::json;

    let mut actions = Actions::<ExtendSelectionByCharacterIntent>::typed();
    let calls = Rc::new(Cell::new(0));
    let recorded = calls.clone();
    actions.register(FORWARD, move || recorded.set(recorded.get() + 1));
    let text = TextEditingController::with_text(DOCUMENT);
    let mut runtime = Runtime::new(
        FocusableActionDetector::new(editor(&text))
            .actions(Rc::new(actions))
            .into(),
    )
    .unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::MacOs);
    frame(&mut runtime);
    let client = runtime.flutter_text_input_configuration().unwrap().0;
    let data = serde_json::to_vec(&json!({
        "method": "TextInputClient.performSelectors",
        "args": [client.get(), ["moveRight:"]],
    }))
    .unwrap();
    assert_eq!(
        runtime
            .handle_flutter_text_input_selectors_call(&data)
            .unwrap(),
        Some(true)
    );
    assert_eq!(calls.get(), 1);
    assert_eq!(text.selection(), TextSelection::collapsed(0));
}

#[test]
fn unlocked_linux_keypad_navigation_leaves_browser_owned_caret_unchanged() {
    for browser in [false, true] {
        for combined in [false, true] {
            let text = TextEditingController::with_text("Flutter");
            let focus = FocusNode::new();
            let mut runtime = Runtime::new(
                EditableText::new(text.clone())
                    .autofocus(true)
                    .focus_node(focus.clone())
                    .text_direction(TextDirection::Ltr)
                    .into(),
            )
            .unwrap();
            runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
            runtime.set_browser_text_input(browser);
            frame(&mut runtime);
            text.set_selection(TextSelection::collapsed(7));
            assert!(focus.has_primary_focus());
            assert!(
                !runtime
                    .hardware_keyboard()
                    .lock_modes_enabled()
                    .contains(Modifiers::NUM_LOCK)
            );

            let mut transit = FlutterKeyTransit::default();
            for (state, event) in [
                (
                    KeyState::Down,
                    KeyboardEvent::key_down(KeyboardKey::Character("4".into()), Code::Numpad4),
                ),
                (
                    KeyState::Up,
                    KeyboardEvent::key_up(KeyboardKey::Character("4".into()), Code::Numpad4),
                ),
            ] {
                if combined {
                    transit.handle_key_data(
                        FlutterEngineKeyData::Event(FlutterEngineKeyEvent::new(event, false)),
                        |message| runtime.dispatch_key_message(message),
                    );
                }
                transit.handle_raw_key(
                    WebRawKeyData {
                        code: "Numpad4".into(),
                        key: "ArrowLeft".into(),
                        key_code: 37,
                        location: 3,
                        meta_state: 0,
                    }
                    .into_event(state, false, false),
                    |message| runtime.dispatch_key_message(message),
                );
            }
            frame(&mut runtime);
            assert_eq!(
                text.selection(),
                TextSelection::collapsed(if browser { 7 } else { 6 }),
                "browser={browser}, combined={combined}",
            );
            assert_eq!(text.text(), "Flutter");
            assert!(focus.has_primary_focus());
        }
    }
}
