use std::{cell::RefCell, collections::VecDeque, rc::Rc};

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Code, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Size};
use incular_platform::{FlutterChannelMicrotask, FlutterInboundMessenger};
use incular_runtime::{FlutterTextInputBinding, Runtime, TextShortcutPlatform};
use incular_text::{TextEditingController, TextSelection, TextStyle};
use incular_widgets::{Align, EditableText, Focus, FocusNode, SizedBox};

const PLAIN: Modifiers = Modifiers::empty();

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

struct Host {
    inbound: FlutterInboundMessenger,
    tasks: Rc<RefCell<VecDeque<FlutterChannelMicrotask>>>,
}
impl Host {
    fn new() -> Self {
        let tasks = Rc::new(RefCell::new(VecDeque::new()));
        let inbound = FlutterInboundMessenger::new({
            let tasks = tasks.clone();
            move |task| tasks.borrow_mut().push_back(task)
        });
        Self { inbound, tasks }
    }

    fn flush(&self) {
        loop {
            let next = self.tasks.borrow_mut().pop_front();
            match next {
                Some(task) => task(),
                None => break,
            }
        }
    }
}

fn mount(
    platform: TextShortcutPlatform,
    install_flutter_binding: bool,
) -> (Rc<RefCell<Runtime>>, TextEditingController, FocusNode, Host) {
    let controller = TextEditingController::with_text("dummy text");
    let editor = FocusNode::new();
    let parent = FocusNode::new();
    let field = EditableText::new(controller.clone())
        .style(TextStyle::new().font_size(10.))
        .focus_node(editor.clone())
        .autofocus(true)
        .text_direction(TextDirection::Ltr)
        .max_lines(None)
        .cursor_width(0.);
    let runtime = Rc::new(RefCell::new(
        Runtime::new(
            Align::new(
                Alignment::TOP_LEFT,
                Focus::new(SizedBox::new().width(201.).height(200.).child(field)).node(parent),
            )
            .into(),
        )
        .unwrap(),
    ));
    runtime.borrow_mut().set_text_shortcut_platform(platform);
    let host = Host::new();
    if install_flutter_binding {
        let _binding = FlutterTextInputBinding::install(&host.inbound, &runtime);
        host.flush();
    }
    frame(&mut runtime.borrow_mut());
    assert!(editor.has_primary_focus());
    controller.set_selection(TextSelection::collapsed(5));
    (runtime, controller, editor, host)
}

fn press(runtime: &Rc<RefCell<Runtime>>, code: Code, modifiers: Modifiers) -> bool {
    let name = match code {
        Code::Backspace => NamedKey::Backspace,
        Code::Delete => NamedKey::Delete,
        Code::ArrowLeft => NamedKey::ArrowLeft,
        Code::ArrowRight => NamedKey::ArrowRight,
        _ => panic!("unexpected test key {code:?}"),
    };
    let key = KeyboardKey::Named(name);
    let mut runtime = runtime.borrow_mut();
    let result = runtime.dispatch_keyboard_event(KeyboardEvent {
        modifiers,
        ..KeyboardEvent::key_down(key.clone(), code)
    });
    runtime.dispatch_keyboard_event(KeyboardEvent {
        modifiers,
        ..KeyboardEvent::key_up(key, code)
    });
    frame(&mut runtime);
    result
}

fn check_ios_delete(code: Code) {
    let (runtime, controller, editor, _host) = mount(TextShortcutPlatform::Ios, true);
    for modifiers in [
        PLAIN,
        Modifiers::ALT,
        Modifiers::SHIFT,
        Modifiers::ALT | Modifiers::SHIFT,
    ] {
        assert!(
            !press(&runtime, code, modifiers),
            "{code:?} {modifiers:?} must reach the host"
        );
        assert_eq!(controller.text(), "dummy text");
        assert_eq!(controller.selection(), TextSelection::collapsed(5));
        assert!(editor.has_primary_focus());
    }
}

#[test]
fn ios_backspace_with_and_without_option_leaves_editing_to_the_ime() {
    check_ios_delete(Code::Backspace);
}

#[test]
fn ios_delete_with_and_without_option_leaves_editing_to_the_ime() {
    check_ios_delete(Code::Delete);
}

#[test]
fn ios_command_delete_is_still_handled_by_the_framework_in_both_directions() {
    for shift in [PLAIN, Modifiers::SHIFT] {
        for (code, expected) in [(Code::Backspace, " text"), (Code::Delete, "dummy")] {
            let (runtime, controller, editor, _host) = mount(TextShortcutPlatform::Ios, true);
            assert!(press(&runtime, code, Modifiers::META | shift));
            assert_eq!(controller.text(), expected);
            assert!(editor.has_primary_focus());
        }
    }
}

// Verify both directions individually and repeated sequences, including a
// real selector after the raw event. The selector, not the key, may move.
fn check_mac_moves(modifier: Modifiers, codes: &[Code]) {
    let (runtime, controller, editor, host) = mount(TextShortcutPlatform::MacOs, true);
    for &code in codes {
        assert!(!press(&runtime, code, modifier), "{code:?} {modifier:?}");
        assert_eq!(controller.selection(), TextSelection::collapsed(5));
        assert!(editor.has_primary_focus());
    }
    let client = runtime
        .borrow()
        .flutter_text_input_configuration()
        .unwrap()
        .0;
    let first = codes[0];
    let (selector, offset) = match (modifier == Modifiers::ALT, first) {
        (true, Code::ArrowLeft) => ("moveWordLeft:", 0),
        (true, Code::ArrowRight) => ("moveWordRight:", 10),
        (false, Code::ArrowLeft) => ("moveToLeftEndOfLine:", 0),
        (false, Code::ArrowRight) => ("moveToRightEndOfLine:", 10),
        _ => unreachable!(),
    };
    let data = serde_json::json!({
        "method": "TextInputClient.performSelectors",
        "args": [client.get(), [selector]],
    });
    let response = Rc::new(RefCell::new(None));
    host.inbound
        .push("flutter/textinput", Some(data.to_string().into_bytes()), {
            let response = response.clone();
            move |payload| *response.borrow_mut() = payload
        });
    host.flush();
    assert_eq!(response.borrow().as_deref(), Some(&b"[null]"[..]));
    assert_eq!(controller.selection(), TextSelection::collapsed(offset));
    assert_eq!(controller.text(), "dummy text");
}

#[test]
fn mac_option_left_with_editor_focus_reaches_the_host() {
    check_mac_moves(Modifiers::ALT, &[Code::ArrowLeft]);
}

#[test]
fn mac_option_right_with_editor_focus_reaches_the_host() {
    check_mac_moves(Modifiers::ALT, &[Code::ArrowRight]);
}

#[test]
fn mac_command_left_with_editor_focus_reaches_the_host() {
    check_mac_moves(Modifiers::META, &[Code::ArrowLeft]);
}

#[test]
fn mac_command_right_with_editor_focus_reaches_the_host() {
    check_mac_moves(Modifiers::META, &[Code::ArrowRight]);
}

#[test]
fn mac_repeated_word_and_line_chords_with_editor_focus_reach_the_host() {
    for modifier in [Modifiers::ALT, Modifiers::META] {
        check_mac_moves(
            modifier,
            &[
                Code::ArrowLeft,
                Code::ArrowLeft,
                Code::ArrowRight,
                Code::ArrowRight,
            ],
        );
    }
}

#[test]
fn native_bridge_free_apple_editors_keep_existing_local_shortcuts() {
    let (runtime, controller, _, _) = mount(TextShortcutPlatform::MacOs, false);
    assert!(press(&runtime, Code::ArrowLeft, Modifiers::ALT));
    assert_eq!(controller.selection(), TextSelection::collapsed(0));
    let (runtime, controller, _, _) = mount(TextShortcutPlatform::Ios, false);
    assert!(press(&runtime, Code::Backspace, PLAIN));
    assert_eq!(controller.text(), "dumm text");
}

#[test]
fn retiring_the_flutter_handler_restores_the_native_keyboard_fallback() {
    let (runtime, controller, _, host) = mount(TextShortcutPlatform::Ios, true);
    assert!(!press(&runtime, Code::Backspace, PLAIN));
    assert_eq!(controller.text(), "dummy text");
    drop(host);
    assert!(press(&runtime, Code::Backspace, PLAIN));
    assert_eq!(controller.text(), "dumm text");
}
