//! Neutral editable-text policy checks against Flutter 3.50.0.
//! The Rust fixture injects an in-memory clipboard and captures menu items;
//! it does not test a design system's toolbar or the OS clipboard.

use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Offset,
    PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, SECONDARY_POINTER_BUTTON, Size,
};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{
    ContextMenuButtonType, EditableText, IgnorePointer, SizedBox, TextContextMenu, TextDirection,
    ToolbarOptions, Widget, internal::Key,
};

type ShownMenu = Rc<RefCell<Option<TextContextMenu>>>;

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(300., 40.)))
        .unwrap();
}

fn click(runtime: &mut Runtime, button: u32) {
    for (phase, buttons) in [(PointerPhase::Down, button), (PointerPhase::Up, 0)] {
        let _ = runtime.handle_input(InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 3,
            kind: PointerDeviceKind::Mouse,
            buttons,
            button: Some(button),
            sample: Default::default(),
            phase,
            position: Offset::new(12., 10.),
        });
    }
    frame(runtime);
}

fn mount(
    text: &str,
    read_only: bool,
    obscured: bool,
) -> (Runtime, TextEditingController, ShownMenu) {
    mount_with_selection(text, read_only, obscured, None)
}

fn mount_with_selection(
    text: &str,
    read_only: bool,
    obscured: bool,
    interactive: Option<bool>,
) -> (Runtime, TextEditingController, ShownMenu) {
    mount_configured(text, read_only, obscured, interactive, None)
}

fn mount_configured(
    text: &str,
    read_only: bool,
    obscured: bool,
    interactive: Option<bool>,
    toolbar: Option<ToolbarOptions>,
) -> (Runtime, TextEditingController, ShownMenu) {
    let controller = TextEditingController::with_text(text);
    let shown = ShownMenu::default();
    let mut field = EditableText::new(controller.clone())
        .size(Size::new(300., 40.))
        .text_direction(TextDirection::Ltr)
        .read_only(read_only)
        .obscure_text(obscured)
        .context_menu_builder({
            let shown = shown.clone();
            move |_, menu| {
                *shown.borrow_mut() = Some(menu.clone());
                Widget::from(IgnorePointer::new(SizedBox::shrink())).with_key("editor buttons")
            }
        });
    if let Some(interactive) = interactive {
        field = field.enable_interactive_selection(interactive);
    }
    if let Some(toolbar) = toolbar {
        field = field.toolbar_options(toolbar);
    }
    let mut runtime = Runtime::new(field.into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Windows);
    runtime.set_clipboard(Box::new(incular_platform::MemoryClipboard::default()));
    frame(&mut runtime);
    click(&mut runtime, PRIMARY_POINTER_BUTTON);
    assert!(runtime.focused_element().is_some());
    (runtime, controller, shown)
}

fn actions(menu: &TextContextMenu) -> Vec<ContextMenuButtonType> {
    menu.button_items
        .iter()
        .map(|item| item.button_type())
        .collect()
}

// Upstream widgets/editable_text_test.dart:2788.
#[test]
fn paste_item_tracks_nonempty_clipboard_when_menu_is_reopened() {
    let (mut runtime, controller, shown) = mount("", false, false);
    let field = runtime.focused_element().unwrap();
    let menu = Key::from("editor buttons");
    runtime.set_clipboard_text("Clipboard data");
    assert!(runtime.show_editable_text_toolbar(field));
    frame(&mut runtime);
    assert!(runtime.tree().element_with_key(&menu).is_some());
    assert_eq!(
        actions(shown.borrow_mut().take().as_ref().unwrap()),
        [ContextMenuButtonType::Paste]
    );

    runtime.hide_editable_text_toolbar(field, true);
    frame(&mut runtime);
    assert!(runtime.tree().element_with_key(&menu).is_none());

    runtime.set_clipboard_text("");
    assert!(runtime.show_editable_text_toolbar(field));
    frame(&mut runtime);
    assert!(runtime.tree().element_with_key(&menu).is_some());
    assert!(actions(shown.borrow().as_ref().unwrap()).is_empty());
    assert_eq!(controller.text(), "");
    assert_eq!(runtime.focused_element(), Some(field));
}

#[test]
fn focused_editor_respects_explicit_flags_in_an_actually_mounted_toolbar() {
    use ContextMenuButtonType::{Copy, Paste, SelectAll};
    let all = ToolbarOptions {
        copy: true,
        cut: true,
        paste: true,
        select_all: true,
    };
    let copy_and_select = ToolbarOptions {
        copy: true,
        select_all: true,
        ..ToolbarOptions::EMPTY
    };
    let copy_only = ToolbarOptions {
        copy: true,
        ..ToolbarOptions::EMPTY
    };
    for (options, read_only, obscured, expected) in [
        (copy_and_select, false, false, vec![Copy, SelectAll]),
        (copy_only, false, false, vec![Copy]),
        (all, true, false, vec![Copy, SelectAll]),
        (all, false, true, vec![Paste, SelectAll]),
    ] {
        let (mut runtime, controller, shown) =
            mount_configured("blah blah", read_only, obscured, None, Some(options));
        let field = runtime.focused_element().unwrap();
        controller.set_selection(TextSelection::new(0, 4));
        frame(&mut runtime);
        runtime.set_clipboard_text("Clipboard data");
        assert!(runtime.show_editable_text_toolbar(field));
        frame(&mut runtime);
        assert!(
            runtime
                .tree()
                .element_with_key(&Key::from("editor buttons"))
                .is_some()
        );
        assert_eq!(actions(shown.borrow().as_ref().unwrap()), expected);
        assert_eq!(controller.selection(), TextSelection::new(0, 4));
        assert_eq!(controller.text(), "blah blah");
        assert_eq!(runtime.focused_element(), Some(field));
    }
}

// Upstream :3118 menu policy, without the deprecated ToolbarOptions toggle.
#[test]
fn read_only_keeps_copy_and_select_all_but_hides_cut_and_paste() {
    let (mut runtime, controller, shown) = mount("blah blah", true, false);
    runtime.set_clipboard_text("Clipboard data");
    controller.set_selection(TextSelection::new(0, 4));
    click(&mut runtime, SECONDARY_POINTER_BUTTON);
    assert_eq!(controller.selection(), TextSelection::new(0, 4));
    assert_eq!(
        actions(shown.borrow().as_ref().expect("read-only menu")),
        [
            ContextMenuButtonType::Copy,
            ContextMenuButtonType::SelectAll
        ]
    );
}

// Upstream :3152 menu policy. The actual selection is a proper subset of
// the editor text, so lack of Cut and Copy cannot be due to a collapsed caret.
#[test]
fn obscured_field_allows_paste_and_select_all_but_hides_cut_and_copy() {
    let (mut runtime, controller, shown) = mount("blah blah", false, true);
    runtime.set_clipboard_text("Clipboard data");
    controller.set_selection(TextSelection::new(0, 4));
    click(&mut runtime, SECONDARY_POINTER_BUTTON);
    assert_eq!(controller.selection(), TextSelection::new(0, 4));
    assert_eq!(
        actions(shown.borrow().as_ref().expect("obscured menu")),
        [
            ContextMenuButtonType::Paste,
            ContextMenuButtonType::SelectAll
        ]
    );
}

fn select_all_shortcut(runtime: &mut Runtime) {
    let mut event = KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Unidentified), Code::KeyA);
    event.modifiers = Modifiers::CONTROL;
    let _ = runtime.handle_input(InputEvent::Key(event));
    frame(runtime);
}

// Outcome from upstream :3235, through the public keyboard action instead
// of Flutter's programmatic EditableTextState.selectAll method.
#[test]
fn select_all_action_keeps_read_only_obscured_text_unselected() {
    let (mut ordinary, controller, _) = mount("blah blah", true, false);
    controller.set_selection(TextSelection::collapsed(0));
    select_all_shortcut(&mut ordinary);
    assert_eq!(controller.selection(), TextSelection::new(0, 9));

    let (mut protected, controller, _) = mount("blah blah", true, true);
    controller.set_selection(TextSelection::collapsed(0));
    select_all_shortcut(&mut protected);
    assert!(
        controller.selection().is_collapsed(),
        "read-only obscured selection became {:?}",
        controller.selection()
    );
}

#[test]
fn select_all_action_respects_explicit_selection_overrides() {
    for (read_only, obscured, interactive, allowed) in [
        (false, false, Some(false), false),
        (true, true, Some(true), true),
        (false, true, None, true),
    ] {
        let (mut runtime, controller, _) =
            mount_with_selection("blah blah", read_only, obscured, interactive);
        controller.set_selection(TextSelection::collapsed(0));
        select_all_shortcut(&mut runtime);
        let expected = if allowed {
            TextSelection::new(0, 9)
        } else {
            TextSelection::collapsed(0)
        };
        assert_eq!(
            controller.selection(),
            expected,
            "interactive={interactive:?}"
        );
    }
}

#[test]
fn keyboard_selection_policy_changes_without_replacing_the_focused_editor() {
    let controller = TextEditingController::with_text("blah blah");
    let scene = |interactive: Option<bool>| {
        let field = EditableText::new(controller.clone())
            .size(Size::new(300., 40.))
            .text_direction(TextDirection::Ltr)
            .read_only(true)
            .obscure_text(true);
        match interactive {
            Some(interactive) => field.enable_interactive_selection(interactive).into(),
            None => field.into(),
        }
    };
    let mut runtime = Runtime::new(scene(None)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Windows);
    frame(&mut runtime);
    click(&mut runtime, PRIMARY_POINTER_BUTTON);
    let focused = runtime.focused_element().expect("editor focus");
    let root = runtime.tree().root().unwrap();
    for (configured, expected) in [
        (Some(true), TextSelection::new(0, 9)),
        (None, TextSelection::collapsed(0)),
    ] {
        runtime.schedule_update(root, scene(configured)).unwrap();
        frame(&mut runtime);
        assert_eq!(runtime.focused_element(), Some(focused));
        controller.set_selection(TextSelection::collapsed(0));
        select_all_shortcut(&mut runtime);
        assert_eq!(controller.selection(), expected);
    }
}

fn shortcut(runtime: &mut Runtime, key: Code) {
    let mut event = KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Unidentified), key);
    event.modifiers = Modifiers::CONTROL;
    let _ = runtime.handle_input(InputEvent::Key(event));
    frame(runtime);
}

fn clipboard(runtime: &mut Runtime) -> String {
    use incular_platform::TransferReadRequest;
    runtime
        .read_clipboard(TransferReadRequest::all())
        .unwrap()
        .plain_text_value()
        .unwrap()
        .unwrap()
        .to_string()
}

#[test]
fn disabling_interactive_selection_disables_clipboard_and_select_all_shortcuts() {
    let (mut runtime, controller, _) =
        mount_with_selection("Hello world", false, false, Some(false));
    let field = runtime.focused_element().expect("focus is still allowed");
    controller.set_selection(TextSelection::collapsed(11));
    select_all_shortcut(&mut runtime);
    assert_eq!(controller.selection(), TextSelection::collapsed(11));

    let full = TextSelection::new(0, 11);
    controller.set_selection(full);
    runtime.set_clipboard_text("foo");
    for key in [Code::KeyV, Code::KeyC, Code::KeyX] {
        shortcut(&mut runtime, key);
        assert_eq!(controller.text(), "Hello world", "{key:?}");
        assert_eq!(controller.selection(), full, "{key:?}");
        assert_eq!(clipboard(&mut runtime), "foo", "{key:?}");
        assert_eq!(runtime.focused_element(), Some(field), "{key:?}");
    }

    // Text input itself is still allowed; only interactive selection actions
    // are disabled.
    let _ = runtime.handle_input(InputEvent::Text("typing".into()));
    assert_eq!(controller.text(), "typing");

    let (mut control, controller, _) = mount("Hello world", false, false);
    control.set_clipboard_text("foo");
    controller.set_selection(full);
    shortcut(&mut control, Code::KeyC);
    assert_eq!(clipboard(&mut control), "Hello world");
    control.set_clipboard_text("foo");
    shortcut(&mut control, Code::KeyV);
    assert_eq!(controller.text(), "foo");
}

#[test]
fn direct_copy_and_cut_of_obscured_text_leave_the_clipboard_and_editor_unchanged() {
    use incular_text::SelectionChangedCause::Toolbar;

    let (mut runtime, controller, shown) = mount("blah blah", false, true);
    let field = runtime.focused_element().unwrap();
    runtime.set_clipboard_text("available paste");
    controller.set_selection(TextSelection::new(0, 4));
    click(&mut runtime, SECONDARY_POINTER_BUTTON);
    assert_eq!(
        actions(shown.borrow().as_ref().expect("editor menu")),
        [
            ContextMenuButtonType::Paste,
            ContextMenuButtonType::SelectAll
        ],
    );
    assert!(runtime.select_all_text(field, Toolbar));
    let selected = controller.selection();
    assert_eq!(selected, TextSelection::new(0, 9));
    for cut in [true, false] {
        runtime.set_clipboard_text("");
        let result = if cut {
            runtime.cut_text_selection(field, Toolbar)
        } else {
            runtime.copy_text_selection(field, Toolbar)
        };
        assert!(!result);
        assert_eq!(clipboard(&mut runtime), "");
        assert_eq!(controller.text(), "blah blah");
        assert_eq!(controller.selection(), selected);
        assert_eq!(runtime.focused_element(), Some(field));
    }

    // These explicit actions are available on an ordinary editor even when
    // its keyboard selection shortcuts are disabled.
    let (mut ordinary, controller, _) =
        mount_with_selection("blah blah", false, false, Some(false));
    let field = ordinary.focused_element().unwrap();
    controller.set_selection(TextSelection::new(0, 4));
    assert!(ordinary.copy_text_selection(field, Toolbar));
    assert_eq!(clipboard(&mut ordinary), "blah");
    assert!(ordinary.cut_text_selection(field, Toolbar));
    assert_eq!(controller.text(), " blah");
}
