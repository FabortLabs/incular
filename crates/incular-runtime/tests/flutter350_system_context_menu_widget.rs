//! Flutter's `SystemContextMenu` widget (`widgets/system_context_menu_test.dart`
//! :113, :227, :295, :478): a field's context-menu builder returns it, the
//! native menu shows while it is mounted and hides when the toolbar hides,
//! and a platform dismissal hides the toolbar that mounted it.

use std::{
    convert::Infallible,
    future::{Future, ready},
    pin::pin,
    task::{Context, Poll, Waker},
};

use incular_config::{Alignment, Constraints, RuntimeEnvironment, TargetPlatform, TextDirection};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size,
};
use incular_platform::{
    FlutterPlatformMessenger, SystemContextMenuItem, SystemContextMenuItemRequest,
    message_codecs::{JsonMethodCodec, MethodCall},
};
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{
    Align, Column, EditableText, MediaQuery, SystemContextMenu, TextContextMenu, Widget,
    internal::ElementId,
};
use serde_json::Value;

#[derive(Default)]
struct Wire(Vec<MethodCall<Value>>);

impl FlutterPlatformMessenger for Wire {
    type Error = Infallible;

    fn send_platform_message(
        &mut self,
        channel: &'static str,
        payload: Option<Vec<u8>>,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, Self::Error>> {
        assert_eq!(channel, "flutter/platform");
        self.0.push(
            JsonMethodCodec::decode_method_call(&payload.expect("method call bytes")).unwrap(),
        );
        ready(Ok(None))
    }
}

/// Sends the runtime's queued native menu commands and returns them.
fn sent(runtime: &mut Runtime) -> Vec<MethodCall<Value>> {
    let mut wire = Wire::default();
    for command in runtime.take_system_context_menu_commands() {
        let mut cx = Context::from_waker(Waker::noop());
        assert!(matches!(
            pin!(command.send(&mut wire)).poll(&mut cx),
            Poll::Ready(Ok(()))
        ));
    }
    wire.0
}

fn item_types(call: &MethodCall<Value>) -> Vec<(String, Option<String>)> {
    call.arguments["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["type"].as_str().unwrap().to_owned(),
                item["title"].as_str().map(str::to_owned),
            )
        })
        .collect()
}

type MenuBuilder = fn(&TextContextMenu) -> SystemContextMenu;

fn editor(value: &TextEditingController, menu: MenuBuilder) -> EditableText {
    EditableText::new(value.clone())
        .text_direction(TextDirection::Ltr)
        .size(Size::new(400., 28.))
        .context_menu_builder(move |_, state| menu(state).into())
}

fn ios_app(child: impl Into<Widget>) -> Runtime {
    let mut runtime = Runtime::new(
        MediaQuery::new(
            RuntimeEnvironment {
                supports_showing_system_context_menu: true,
                ..Default::default()
            },
            Align::new(Alignment::TOP_LEFT, child),
        )
        .into(),
    )
    .unwrap();
    runtime.set_text_target_platform(TargetPlatform::Ios);
    runtime.set_clipboard_text("Clipboard data");
    frame(&mut runtime);
    runtime
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn focus_at(runtime: &mut Runtime, position: Offset) -> ElementId {
    for (phase, buttons) in [
        (PointerPhase::Down, PRIMARY_POINTER_BUTTON),
        (PointerPhase::Up, 0),
    ] {
        let _ = runtime.handle_input(InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 1,
            kind: PointerDeviceKind::Mouse,
            buttons,
            button: Some(PRIMARY_POINTER_BUTTON),
            sample: PointerSampleMetadata::default(),
            phase,
            position,
        });
    }
    frame(runtime);
    frame(runtime);
    let _ = runtime.take_text_input_commands();
    runtime
        .focused_element()
        .expect("the press focuses a field")
}

/// Whether `field`'s toolbar currently has a `SystemContextMenu` mounted.
fn mounted(runtime: &Runtime, field: ElementId) -> bool {
    runtime
        .tree()
        .text_field_toolbar_state(field)
        .is_some_and(|state| state.system_context_menu_request().is_some())
}

#[test]
fn the_native_menu_shows_and_hides_with_the_toolbar_that_mounts_it() {
    // :113 (and :439's selection follow-up).
    let value = TextEditingController::with_text("one two three");
    let mut runtime = ios_app(editor(&value, SystemContextMenu::editable_text));
    let field = focus_at(&mut runtime, Offset::new(10., 10.));
    assert!(!mounted(&runtime, field));
    assert!(sent(&mut runtime).is_empty());

    assert!(runtime.show_editable_text_toolbar(field));
    frame(&mut runtime);
    assert!(mounted(&runtime, field));
    let calls = sent(&mut runtime);
    let [call] = &calls[..] else {
        panic!("one show request: {calls:?}")
    };
    assert_eq!(call.method, "ContextMenu.showSystemContextMenu");
    assert_eq!(call.arguments["targetRect"]["width"].as_f64(), Some(0.));
    assert!(!item_types(call).is_empty(), "the editor's default items");

    // A quiet frame sends nothing; a new selection moves the open menu.
    frame(&mut runtime);
    assert!(sent(&mut runtime).is_empty());
    value.set_selection(TextSelection::new(4, 7));
    frame(&mut runtime);
    let calls = sent(&mut runtime);
    assert_eq!(calls.len(), 1);
    assert!(calls[0].arguments["targetRect"]["width"].as_f64().unwrap() > 0.);

    runtime.hide_editable_text_toolbar(field, false);
    frame(&mut runtime);
    assert!(!mounted(&runtime, field));
    let calls = sent(&mut runtime);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "ContextMenu.hideSystemContextMenu");
    assert_eq!(runtime.focused_element(), Some(field));
    assert_eq!(value.selection(), TextSelection::new(4, 7));
}

#[test]
fn empty_items_mount_the_widget_without_a_native_menu() {
    // :227.
    let value = TextEditingController::with_text("one two three");
    let mut runtime = ios_app(editor(&value, |menu| {
        SystemContextMenu::editable_text(menu).items(Vec::<SystemContextMenuItem>::new())
    }));
    let field = focus_at(&mut runtime, Offset::new(10., 10.));
    assert!(runtime.show_editable_text_toolbar(field));
    frame(&mut runtime);
    assert!(mounted(&runtime, field));
    assert!(sent(&mut runtime).is_empty());
    value.set_selection(TextSelection::new(4, 7));
    frame(&mut runtime);
    assert!(sent(&mut runtime).is_empty());
}

#[test]
fn requested_items_keep_their_order_and_get_default_titles() {
    // :295 and :148: Copy keeps the platform's title; an untitled Share gets
    // the field's localized label, and a titled one keeps its own.
    let value = TextEditingController::with_text("one two three");
    let mut runtime = ios_app(editor(&value, |menu| {
        SystemContextMenu::editable_text(menu).items([
            SystemContextMenuItemRequest::Exact(SystemContextMenuItem::Copy),
            SystemContextMenuItemRequest::LocalizedShare,
            SystemContextMenuItemRequest::Exact(SystemContextMenuItem::Share(
                "My Share Title".into(),
            )),
            SystemContextMenuItemRequest::Exact(SystemContextMenuItem::LiveText),
        ])
    }));
    let field = focus_at(&mut runtime, Offset::new(10., 10.));
    assert!(runtime.show_editable_text_toolbar(field));
    frame(&mut runtime);
    let calls = sent(&mut runtime);
    assert_eq!(calls.len(), 1);
    let owned = |kind: &str, title: Option<&str>| (kind.to_owned(), title.map(str::to_owned));
    assert_eq!(
        item_types(&calls[0]),
        [
            owned("copy", None),
            owned("share", Some("Share")),
            owned("share", Some("My Share Title")),
            owned("captureTextFromCamera", None),
        ]
    );
    // The same list again does not re-send on a selection change but
    // follows it with the requested items, not the defaults.
    value.set_selection(TextSelection::new(0, 3));
    frame(&mut runtime);
    let calls = sent(&mut runtime);
    assert_eq!(calls.len(), 1);
    assert_eq!(item_types(&calls[0]).len(), 4);
}

#[test]
fn a_platform_dismissal_hides_the_toolbar_and_another_field_shows_its_own() {
    // :478.
    let first = TextEditingController::with_text("one two three");
    let second = TextEditingController::with_text("four five six");
    let mut runtime = ios_app(Column::new([
        Widget::from(editor(&first, SystemContextMenu::editable_text)),
        editor(&second, SystemContextMenu::editable_text).into(),
    ]));
    let field1 = focus_at(&mut runtime, Offset::new(10., 10.));
    assert!(runtime.show_editable_text_toolbar(field1));
    frame(&mut runtime);
    assert_eq!(sent(&mut runtime).len(), 1);
    assert!(mounted(&runtime, field1));

    assert!(
        runtime
            .handle_mounted_system_context_menu_message(
                br#"{"method":"ContextMenu.onDismissSystemContextMenu"}"#,
            )
            .unwrap()
    );
    frame(&mut runtime);
    assert!(!mounted(&runtime, field1), "the dismissal hid the toolbar");
    assert!(sent(&mut runtime).is_empty(), "no hide echoes a dismissal");

    let field2 = focus_at(&mut runtime, Offset::new(10., 40.));
    assert_ne!(field1, field2);
    assert!(runtime.show_editable_text_toolbar(field2));
    frame(&mut runtime);
    assert!(!mounted(&runtime, field1));
    assert!(mounted(&runtime, field2));
    let calls = sent(&mut runtime);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "ContextMenu.showSystemContextMenu");
}

/// A host without a platform channel reports the same two things by calls.
#[test]
fn a_native_host_dismisses_the_menu_and_runs_custom_items_by_calls() {
    use incular_platform::{SystemContextMenuEntry, SystemContextMenuRequest};
    let value = TextEditingController::with_text("one two three");
    let mut runtime = ios_app(editor(&value, |menu| {
        let shouted = menu.clone();
        SystemContextMenu::editable_text(menu).items([SystemContextMenuItem::Custom {
            title: "Hide".into(),
            on_pressed: std::rc::Rc::new(move || shouted.hide()),
        }])
    }));
    let field = focus_at(&mut runtime, Offset::new(10., 10.));
    let show = |runtime: &mut Runtime| {
        assert!(runtime.show_editable_text_toolbar(field));
        frame(runtime);
        let commands = runtime.take_system_context_menu_commands();
        let [command] = &commands[..] else {
            panic!("one show request")
        };
        let SystemContextMenuRequest::Show { items, .. } = command.request() else {
            panic!("the menu shows")
        };
        let [SystemContextMenuEntry::Custom { id, .. }] = &items[..] else {
            panic!("one custom item: {items:?}")
        };
        id.clone()
    };
    let id = show(&mut runtime);
    runtime.perform_system_context_menu_action(&id).unwrap();
    frame(&mut runtime);
    assert!(!mounted(&runtime, field), "the item's own action ran");
    let hidden = runtime.take_system_context_menu_commands();
    assert_eq!(hidden.len(), 1);
    assert_eq!(hidden[0].request(), SystemContextMenuRequest::Hide);
    // UIKit also reports the menus the runtime hid itself.
    runtime.system_context_menu_dismissed();
    assert!(runtime.perform_system_context_menu_action(&id).is_err());

    show(&mut runtime);
    runtime.system_context_menu_dismissed();
    frame(&mut runtime);
    assert!(!mounted(&runtime, field));
    assert!(runtime.take_system_context_menu_commands().is_empty());
    assert_eq!(runtime.focused_element(), Some(field));
}
