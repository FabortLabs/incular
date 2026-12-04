//! Focus-policy variants in Flutter 3.50.0 widgets/visibility_test.dart.
//! These exercise real retained keyboard input, not an editable-text model.

use std::{cell::Cell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Code, InputEvent, KeyboardEvent, KeyboardKey, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Center, FocusNode, KeyboardListener, Offstage, Placeholder, Text, TextDirection, Visibility,
    Widget, internal::Key,
};

#[derive(Clone, Copy)]
enum Policy {
    Replace,
    Maintain,
    PreserveEverythingExceptFocus,
    PreserveFocus,
    Offstage,
}

// (same element, node focus after hiding, node focus after request,
// runtime delivery target after request, total delivered key downs)
fn after_hiding(policy: Policy) -> (bool, bool, bool, bool, u32) {
    let focus = FocusNode::new();
    let presses = Rc::new(Cell::new(0));
    let key = Key::from(1_u64);
    let build = |visible: bool| {
        let child = Widget::from(
            KeyboardListener::new(Text::new("child").text_direction(TextDirection::Ltr))
                .focus_node(focus.clone())
                .on_key_down({
                    let presses = Rc::clone(&presses);
                    move |_| presses.set(presses.get() + 1)
                }),
        )
        .with_key(key.clone());
        if matches!(policy, Policy::Offstage) {
            return Widget::from(Center::new(Offstage::new(child).offstage(!visible)));
        }
        let visibility = match policy {
            Policy::Replace => Visibility::new(child),
            Policy::Maintain => Visibility::maintain(child),
            Policy::PreserveEverythingExceptFocus => Visibility::new(child)
                .maintain_state(true)
                .maintain_animation(true)
                .maintain_interactivity(true)
                .maintain_semantics(true)
                .maintain_size(true),
            Policy::PreserveFocus => Visibility::new(child)
                .maintain_state(true)
                .maintain_focusability(true),
            Policy::Offstage => unreachable!(),
        };
        // Update the stable parent so Visibility may replace its child
        // subtree without replacing the mounted Rust root's widget type.
        Widget::from(Center::new(visibility.visible(visible)))
    };
    let frame = Constraints::tight(Size::new(800., 600.));
    let mut runtime = Runtime::new(build(true)).expect("mount");
    runtime.run_frame(frame).expect("visible layout");
    let root = runtime.tree().root().expect("visibility root");
    let original = runtime
        .tree()
        .element_with_key(&key)
        .expect("mounted listener");
    let press = |runtime: &mut Runtime, value: &str, code| {
        let key = KeyboardKey::Character(value.into());
        let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_down(key.clone(), code)));
        let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_up(key, code)));
    };
    focus.request_focus();
    runtime.run_frame(frame).expect("apply focus");
    assert_eq!(runtime.focused_element(), Some(original));
    assert!(focus.has_focus());
    press(&mut runtime, "a", Code::KeyA);
    assert_eq!(presses.get(), 1, "visible key delivery control");

    runtime.tree_mut().update(root, build(false)).expect("hide");
    runtime.run_frame(frame).expect("hidden layout");
    let focus_after_hiding = focus.has_focus();
    if !matches!(
        policy,
        Policy::Maintain | Policy::PreserveFocus | Policy::Offstage
    ) {
        focus.request_focus();
        runtime
            .run_frame(frame)
            .expect("apply hidden focus request");
    }
    press(&mut runtime, "b", Code::KeyB);
    (
        runtime.tree().element_with_key(&key) == Some(original),
        focus_after_hiding,
        focus.has_focus(),
        runtime.focused_element() == Some(original),
        presses.get(),
    )
}

// visibility_test.dart:406 -- plus actual keyboard delivery.
#[test]
fn default_hidden_visibility_unmounts_and_cannot_route_keys() {
    assert_eq!(
        after_hiding(Policy::Replace),
        (false, false, false, false, 1),
    );
}

// visibility_test.dart:434 -- plus actual keyboard delivery.
#[test]
fn visibility_maintain_keeps_focus_and_key_delivery_while_hidden() {
    assert_eq!(after_hiding(Policy::Maintain), (true, true, true, true, 2));
}

// visibility_test.dart:461 -- all five non-focus preservation options, not
// the maintainState-only EditableText regression.
#[test]
fn preserving_all_non_focus_options_does_not_keep_key_delivery() {
    assert_eq!(
        after_hiding(Policy::PreserveEverythingExceptFocus),
        (true, false, false, false, 1),
    );
}

#[test]
fn hidden_focusability_is_independent_of_preserved_pointer_interactivity() {
    assert_eq!(
        after_hiding(Policy::PreserveFocus),
        (true, true, true, true, 2)
    );
}

#[test]
fn offstage_preserves_focus_and_keyboard_delivery() {
    assert_eq!(after_hiding(Policy::Offstage), (true, true, true, true, 2));
}

// visibility_test.dart:625 -- neutral zero-constraint runtime, not platform
// window resize or the TestWidgetsApp container.
#[test]
fn visibility_placeholder_can_complete_a_zero_area_frame() {
    let key = Key::from(1_u64);
    let visible = Widget::from(Visibility::new(Placeholder::new())).with_key(key.clone());
    let mut runtime = Runtime::new(Center::new(visible).into()).expect("mount");
    runtime
        .run_frame(Constraints::tight(Size::ZERO))
        .expect("zero-area frame");
    let tree = runtime.tree();
    let element = tree.element_with_key(&key).expect("visible child");
    assert_eq!(
        tree.element_bounds(element).expect("bounds").size,
        Size::ZERO
    );
}

#[test]
fn retained_hidden_editors_keep_the_text_client_only_with_focus() {
    use incular_platform::{TextInputCommand, TextInputState};
    use incular_widgets::{EditableText, internal::TextEditingController};

    let has_new_client = |commands: &[TextInputCommand]| {
        commands
            .iter()
            .any(|command| matches!(command, TextInputCommand::SetClient { .. }))
    };

    for keep_focus in [false, true] {
        let focus = FocusNode::new();
        let text = TextEditingController::with_text("retained");
        let key = Key::from(2_u64);
        let build = |visible| {
            let editor = Widget::from(
                EditableText::new(text.clone())
                    .focus_node(focus.clone())
                    .text_direction(TextDirection::Ltr)
                    .size(Size::new(140., 30.)),
            )
            .with_key(key.clone());
            Widget::from(Center::new(
                Visibility::new(editor)
                    .maintain_state(true)
                    .maintain_focusability(keep_focus)
                    .visible(visible),
            ))
        };
        let bounds = Constraints::tight(Size::new(800., 600.));
        let mut runtime = Runtime::new(build(true)).unwrap();
        runtime.run_frame(bounds).unwrap();
        let root = runtime.tree().root().unwrap();
        let editor = runtime.tree().element_with_key(&key).unwrap();
        focus.request_focus();
        runtime.run_frame(bounds).unwrap();
        assert!(focus.has_primary_focus());
        let original_client = runtime
            .take_text_input_commands()
            .into_iter()
            .find_map(|command| match command {
                TextInputCommand::SetClient { configuration, .. } => Some(configuration.client),
                _ => None,
            })
            .expect("the initial editor opened a host client");

        runtime.schedule_update(root, build(false)).unwrap();
        runtime.run_frame(bounds).unwrap();
        runtime.run_frame(bounds).unwrap();
        assert_eq!(runtime.tree().element_with_key(&key), Some(editor));
        assert_eq!(focus.has_primary_focus(), keep_focus);
        let hidden_commands = runtime.take_text_input_commands();
        let clears = hidden_commands
            .iter()
            .filter(|command| matches!(command, TextInputCommand::Clear { client } if *client == original_client))
            .count();
        assert_eq!(clears, usize::from(!keep_focus), "{hidden_commands:?}");
        assert!(!has_new_client(&hidden_commands));
        assert_eq!(text.text(), "retained");

        runtime.schedule_update(root, build(true)).unwrap();
        runtime.run_frame(bounds).unwrap();
        assert_eq!(runtime.tree().element_with_key(&key), Some(editor));
        assert_eq!(focus.has_primary_focus(), keep_focus);
        assert!(!has_new_client(&runtime.take_text_input_commands()));

        if !keep_focus {
            focus.request_focus();
            runtime.run_frame(bounds).unwrap();
            let new_client = runtime.take_text_input_commands();
            assert!(new_client.iter().any(|command| matches!(
                command,
                TextInputCommand::SetClient { configuration, .. }
                    if configuration.client != original_client
            )));
        }
        runtime.handle_text_editing_state(TextInputState {
            text: "edited".into(),
            selection_start: 6,
            selection_end: 6,
            composing: None,
        });
        assert_eq!(text.text(), "edited");
    }
}
