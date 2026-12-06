use std::{
    convert::Infallible,
    future::{Future, ready},
    pin::pin,
    task::{Context, Poll, Waker},
};

use incular_config::{Alignment, Constraints, EdgeInsets, TextDirection};
use incular_core::Size;
use incular_platform::{
    FlutterPlatformMessenger, SystemContextMenuCommand, SystemContextMenuController,
    SystemContextMenuError, SystemContextMenus, TextInputCommand,
    message_codecs::{JsonMethodCodec, MethodCall},
};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{
    TextAlign, TextEditingController, TextSelection, TextStyle, register_application_font_as,
};
use incular_widgets::{Align, EditableText, FocusNode, Padding, SizedBox};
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

impl Wire {
    fn send(&mut self, command: SystemContextMenuCommand) {
        let mut cx = Context::from_waker(Waker::noop());
        assert!(matches!(
            pin!(command.send(self)).poll(&mut cx),
            Poll::Ready(Ok(()))
        ));
    }

    fn check_show(&mut self, expected: [f64; 4]) {
        let calls = std::mem::take(&mut self.0);
        let [call] = &calls[..] else {
            panic!("expected exactly one platform menu command: {calls:?}")
        };
        assert_eq!(call.method, "ContextMenu.showSystemContextMenu");
        let types: Vec<_> = call.arguments["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["type"].as_str().unwrap())
            .collect();
        assert_eq!(types, ["cut", "copy", "paste", "selectAll"]);
        for (key, value) in ["x", "y", "width", "height"].into_iter().zip(expected) {
            let found = call.arguments["targetRect"][key].as_f64().unwrap();
            assert!(
                (found - value).abs() < 0.002,
                "{key}: want {value}, got {found}. {call:?}"
            );
        }
    }
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

#[test]
fn focused_editor_supplies_legacy_default_items_with_an_attached_client() {
    let value = TextEditingController::with_text("test");
    let focus = FocusNode::new();
    let editor = EditableText::new(value.clone())
        .focus_node(focus.clone())
        .autofocus(true)
        .max_lines(Some(10))
        .text_direction(TextDirection::Ltr)
        .text_align(TextAlign::Right);
    let mut runtime = Runtime::new(
        Align::new(
            Alignment::TOP_LEFT,
            SizedBox::from_size(Size::new(400., 30.)).child(editor),
        )
        .into(),
    )
    .unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    runtime.set_clipboard_text("Clipboard data");
    let mut wire = Wire::default();
    let mut menus = SystemContextMenus::default();
    let controller = SystemContextMenuController::new();
    let mut no_editor = Runtime::new(SizedBox::shrink().into()).unwrap();
    assert!(matches!(
        no_editor.show_focused_system_context_menu(&mut menus, &controller),
        Err(SystemContextMenuError::NoTextInput)
    ));
    assert!(!menus.is_visible(&controller));
    frame(&mut runtime);
    assert!(focus.has_primary_focus());
    assert!(
        runtime
            .take_text_input_commands()
            .iter()
            .any(|command| matches!(command, TextInputCommand::SetClient { .. }))
    );

    let field = runtime.focused_element().unwrap();
    let expected = runtime.tree().editable_selection_menu_rect(field).unwrap();
    let command = runtime
        .show_focused_system_context_menu(&mut menus, &controller)
        .unwrap()
        .unwrap();
    assert!(menus.is_visible(&controller));
    wire.send(command);
    wire.check_show([
        expected.origin.x as f64,
        expected.origin.y as f64,
        expected.size.width as f64,
        expected.size.height as f64,
    ]);
    assert!(focus.has_primary_focus());
}

#[test]
fn ahem_menu_targets_caret_single_line_and_multiline_selection_exactly() {
    let Some(path) = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH") else {
        return;
    };
    const FAMILY: &str = "Pinned system menu Ahem";
    register_application_font_as(FAMILY, std::fs::read(path).expect("read pinned Ahem"));
    let value = TextEditingController::with_text("test\nwide");
    let focus = FocusNode::new();
    let editor = EditableText::new(value.clone())
        .focus_node(focus.clone())
        .autofocus(true)
        .max_lines(Some(10))
        .text_direction(TextDirection::Ltr)
        .text_align(TextAlign::Right)
        .style(TextStyle::new().font_family(FAMILY).font_size(10.));
    let widget = Align::new(
        Alignment::TOP_LEFT,
        Padding::new(
            EdgeInsets::only(13., 17., 0., 0.),
            SizedBox::from_size(Size::new(400., 20.)).child(editor),
        ),
    );
    let mut runtime = Runtime::new(widget.into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    frame(&mut runtime);
    assert!(focus.has_primary_focus());
    let mut wire = Wire::default();
    let mut menus = SystemContextMenus::default();
    let controller = SystemContextMenuController::new();
    for (selection, expected) in [
        (
            TextSelection::new(2, 2),
            [390.0000305175781, 17.0, 0.0, 10.0],
        ),
        (
            TextSelection::new(1, 3),
            [380.00006103515625, 17.0, 19.99993896484375, 10.0],
        ),
        (TextSelection::new(1, 7), [13.0, 17.0, 400.0, 20.0]),
        (TextSelection::new(7, 1), [13.0, 17.0, 400.0, 20.0]),
    ] {
        value.set_selection(selection);
        frame(&mut runtime);
        if let Some(hide) = menus.hide(&controller) {
            wire.send(hide);
            wire.0.clear();
        }
        wire.send(
            runtime
                .show_focused_system_context_menu(&mut menus, &controller)
                .unwrap()
                .unwrap(),
        );
        wire.check_show(expected);
    }
}

fn ios_editor(value: &TextEditingController, read_only: bool, obscured: bool) -> EditableText {
    EditableText::new(value.clone())
        .text_direction(TextDirection::Ltr)
        .read_only(read_only)
        .obscure_text(obscured)
        .size(Size::new(400., 28.))
        .context_menu_builder(|_, _| SizedBox::shrink().into())
}

fn with_ios_capability(child: impl Into<incular_widgets::Widget>) -> incular_widgets::MediaQuery {
    incular_widgets::MediaQuery::new(
        incular_config::RuntimeEnvironment {
            supports_showing_system_context_menu: true,
            ..Default::default()
        },
        child,
    )
}

fn focus_by_press(runtime: &mut Runtime) {
    focus_by_press_at(runtime, incular_core::Offset::new(10., 10.));
}

fn focus_by_press_at(runtime: &mut Runtime, position: incular_core::Offset) {
    use incular_core::{
        InputEvent, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, PointerSampleMetadata,
    };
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
}

#[test]
fn selected_ios_text_offers_localized_lookup_search_and_share_in_order() {
    let value = TextEditingController::with_text("Hello world");
    let mut runtime = Runtime::new(
        with_ios_capability(Align::new(
            Alignment::TOP_LEFT,
            ios_editor(&value, false, false),
        ))
        .into(),
    )
    .unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Ios);
    runtime.set_clipboard_text("Clipboard data");
    frame(&mut runtime);
    focus_by_press(&mut runtime);
    let field = runtime.focused_element().unwrap();
    assert!(runtime.supports_system_context_menu_for_field(field));
    assert!(
        runtime
            .take_text_input_commands()
            .iter()
            .any(|command| matches!(command, TextInputCommand::SetClient { .. }))
    );

    let mut wire = Wire::default();
    let mut menus = SystemContextMenus::default();
    let menu = SystemContextMenuController::new();
    for (selection, share) in [
        (TextSelection::new(0, 5), true),
        (TextSelection::new(5, 6), false),
        (TextSelection::new(2, 2), false),
    ] {
        value.set_selection(selection);
        frame(&mut runtime);
        assert!(wire.0.is_empty());
        wire.send(
            runtime
                .show_focused_system_context_menu(&mut menus, &menu)
                .unwrap()
                .unwrap(),
        );
        assert_eq!(runtime.focused_element(), Some(field));
        assert_eq!(value.selection(), selection);
        let commands = std::mem::take(&mut wire.0);
        let [call] = &commands[..] else {
            panic!("expected one system-menu request")
        };
        assert_eq!(call.method, "ContextMenu.showSystemContextMenu");
        let items = call.arguments["items"].as_array().unwrap();
        if share {
            assert_eq!(
                items
                    .iter()
                    .map(|i| (i["type"].as_str().unwrap(), i["title"].as_str()))
                    .collect::<Vec<_>>(),
                [
                    ("cut", None),
                    ("copy", None),
                    ("paste", None),
                    ("lookUp", Some("Look Up")),
                    ("searchWeb", Some("Search Web")),
                    ("share", Some("Share")),
                ],
            );
        } else {
            assert!(
                items
                    .iter()
                    .all(|i| !matches!(i["type"].as_str(), Some("lookUp" | "searchWeb" | "share")))
            );
        }
    }
}

#[test]
fn native_menu_capability_requires_a_writable_ios_editor_and_effective_media_query() {
    use incular_config::TargetPlatform;
    use incular_core::Offset;
    for (platform, supported, read_only, obscured, expected) in [
        (TargetPlatform::Ios, true, false, false, true),
        (TargetPlatform::Ios, true, true, false, false),
        (TargetPlatform::Ios, false, false, false, false),
        (TargetPlatform::Ios, true, false, true, true),
        (TargetPlatform::Android, true, false, false, false),
        (TargetPlatform::Fuchsia, true, false, false, false),
        (TargetPlatform::MacOs, true, false, false, false),
        (TargetPlatform::Linux, true, false, false, false),
        (TargetPlatform::Windows, true, false, false, false),
    ] {
        let value = TextEditingController::with_text("one two three");
        let editor = Align::new(Alignment::TOP_LEFT, ios_editor(&value, read_only, obscured));
        let widget = if supported {
            with_ios_capability(editor).into()
        } else {
            editor.into()
        };
        let mut runtime = Runtime::new(widget).unwrap();
        runtime.set_text_target_platform(platform);
        frame(&mut runtime);
        let field = runtime.tree().text_field_at(Offset::new(10., 10.)).unwrap();
        assert_eq!(
            runtime.supports_system_context_menu_for_field(field),
            expected
        );
        if obscured {
            runtime.set_clipboard_text("Clipboard data");
            focus_by_press(&mut runtime);
            value.set_selection(TextSelection::new(0, 5));
            frame(&mut runtime);
            let mut wire = Wire::default();
            let mut menus = SystemContextMenus::default();
            wire.send(
                runtime
                    .show_focused_system_context_menu(
                        &mut menus,
                        &SystemContextMenuController::new(),
                    )
                    .unwrap()
                    .unwrap(),
            );
            let items = wire.0[0].arguments["items"].as_array().unwrap();
            assert_eq!(
                items
                    .iter()
                    .map(|item| item["type"].as_str().unwrap())
                    .collect::<Vec<_>>(),
                ["paste"]
            );
        }
    }
}

#[test]
fn nearest_widgets_label_catalog_overrides_system_action_titles() {
    use incular_config::{Locale, LocalizationCatalog};
    use incular_widgets::Localizations;

    struct Labels([Locale; 1]);
    impl LocalizationCatalog for Labels {
        fn supported_locales(&self) -> &[Locale] {
            &self.0
        }

        fn message(&self, locale: &Locale, key: &str) -> Option<&str> {
            (locale == &self.0[0] && key == "widgets.share_button_label").then_some("Partager")
        }
    }
    let locale: Locale = "fr".parse().unwrap();
    let value = TextEditingController::with_text("Bonjour a tous");
    let widget = Localizations::new(
        locale.clone(),
        Labels([locale]),
        with_ios_capability(Align::new(
            Alignment::TOP_LEFT,
            ios_editor(&value, false, false),
        )),
    );
    let mut runtime = Runtime::new(widget.into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Ios);
    frame(&mut runtime);
    focus_by_press(&mut runtime);
    value.set_selection(TextSelection::new(0, 7));
    frame(&mut runtime);

    let mut wire = Wire::default();
    let mut menus = SystemContextMenus::default();
    wire.send(
        runtime
            .show_focused_system_context_menu(&mut menus, &SystemContextMenuController::new())
            .unwrap()
            .unwrap(),
    );
    let items = wire.0[0].arguments["items"].as_array().unwrap();
    let last = items.last().unwrap();
    assert_eq!(last["type"], "share");
    assert_eq!(last["title"], "Partager");
}

#[test]
fn native_menu_shows_the_camera_item_only_for_an_eligible_insert_point() {
    use std::{cell::Cell, convert::Infallible, future::ready, rc::Rc};

    let value = TextEditingController::with_text("one two");
    let scene = with_ios_capability(Align::new(
        Alignment::TOP_LEFT,
        ios_editor(&value, false, false),
    ));
    let mut runtime = Runtime::new(scene.into()).unwrap();
    runtime.set_text_target_platform(incular_config::TargetPlatform::Ios);
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Ios);
    runtime.set_clipboard_text("Can paste");
    frame(&mut runtime);
    focus_by_press(&mut runtime);
    let focus = runtime.focused_element();
    assert!(focus.is_some());
    let starts = Rc::new(Cell::new(0));
    let menu = SystemContextMenuController::new();
    let mut menus = SystemContextMenus::default();
    let mut wire = Wire::default();
    let items = |runtime: &mut Runtime, menus: &mut SystemContextMenus, wire: &mut Wire| {
        wire.send(
            runtime
                .show_focused_system_context_menu(menus, &menu)
                .unwrap()
                .unwrap(),
        );
        let received = wire.0.pop().unwrap().arguments["items"]
            .as_array()
            .unwrap()
            .clone();
        wire.send(menus.hide(&menu).unwrap());
        wire.0.clear();
        received
    };
    value.set_selection(TextSelection::collapsed(3));
    frame(&mut runtime);
    assert!(
        items(&mut runtime, &mut menus, &mut wire)
            .iter()
            .all(|item| item["type"] != "captureTextFromCamera")
    );
    runtime.set_live_text_input_handler({
        let starts = starts.clone();
        move |_| {
            starts.set(starts.get() + 1);
            ready(Ok::<_, Infallible>(()))
        }
    });
    let active = items(&mut runtime, &mut menus, &mut wire);
    let camera = active.last().unwrap();
    assert_eq!(camera["type"], "captureTextFromCamera");
    assert!(camera.get("title").is_none());
    assert_eq!(runtime.focused_element(), focus);
    assert_eq!(value.selection(), TextSelection::collapsed(3));
    assert_eq!(
        starts.get(),
        0,
        "showing a menu must not start its camera action"
    );

    value.set_selection(TextSelection::new(0, 3));
    frame(&mut runtime);
    assert!(
        items(&mut runtime, &mut menus, &mut wire)
            .iter()
            .all(|item| item["type"] != "captureTextFromCamera")
    );
    value.set_selection(TextSelection::collapsed(3));
    runtime.clear_live_text_input_handler();
    frame(&mut runtime);
    assert!(
        items(&mut runtime, &mut menus, &mut wire)
            .iter()
            .all(|item| item["type"] != "captureTextFromCamera")
    );
}

#[test]
fn caller_items_replace_defaults_and_keep_the_focused_editor_anchor() {
    use incular_platform::SystemContextMenuItem as Item;

    let value = TextEditingController::with_text("one two three");
    let scene = || {
        with_ios_capability(Align::new(
            Alignment::TOP_LEFT,
            ios_editor(&value, false, false),
        ))
        .into()
    };
    let mut runtime = Runtime::new(scene()).unwrap();
    runtime.set_text_target_platform(incular_config::TargetPlatform::Ios);
    frame(&mut runtime);
    let mut menus = SystemContextMenus::default();
    let owner = SystemContextMenuController::new();
    let mut wire = Wire::default();
    assert!(
        runtime
            .show_focused_system_context_menu_with_items(&mut menus, &owner, Vec::new())
            .unwrap()
            .is_none()
    );
    assert!(matches!(
        runtime.show_focused_system_context_menu_with_items(&mut menus, &owner, vec![Item::Copy]),
        Err(SystemContextMenuError::NoTextInput)
    ));
    focus_by_press(&mut runtime);
    let focused = runtime.focused_element();
    let selection = TextSelection::collapsed(3);
    value.set_selection(selection);
    frame(&mut runtime);
    assert!(
        runtime
            .show_focused_system_context_menu_with_items(&mut menus, &owner, Vec::new())
            .unwrap()
            .is_none()
    );
    assert!(!menus.is_visible(&owner));
    assert!(wire.0.is_empty());

    let requested = vec![
        Item::Copy,
        Item::Share("My Share Title".into()),
        Item::LiveText,
    ];
    let show = |runtime: &Runtime, menus: &mut SystemContextMenus| {
        runtime
            .show_focused_system_context_menu_with_items(menus, &owner, requested.clone())
            .unwrap()
    };
    wire.send(show(&runtime, &mut menus).unwrap());
    let message = wire.0.pop().unwrap();
    assert_eq!(message.method, "ContextMenu.showSystemContextMenu");
    assert_eq!(
        message.arguments["items"],
        serde_json::json!([
            {"type": "copy", "callbackId": 0},
            {"type": "share", "callbackId": 0, "title": "My Share Title"},
            {"type": "captureTextFromCamera", "callbackId": 0},
        ])
    );
    assert!(menus.is_visible(&owner));
    assert_eq!(runtime.focused_element(), focused);
    assert_eq!(value.selection(), selection);
    assert!(
        show(&runtime, &mut menus).is_none(),
        "no duplicate platform show"
    );

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene()).unwrap();
    frame(&mut runtime);
    assert_eq!(runtime.focused_element(), focused);
    assert!(menus.is_visible(&owner));
    assert!(
        show(&runtime, &mut menus).is_none(),
        "an idle rebuild must not re-show"
    );

    value.set_selection(TextSelection::new(4, 7));
    frame(&mut runtime);
    wire.send(show(&runtime, &mut menus).unwrap());
    let changed = wire.0.pop().unwrap();
    assert_eq!(changed.arguments["items"], message.arguments["items"]);
    assert_ne!(
        changed.arguments["targetRect"]["x"],
        message.arguments["targetRect"]["x"]
    );
    assert_eq!(
        changed.arguments["targetRect"]["y"],
        message.arguments["targetRect"]["y"]
    );
    assert_eq!(message.arguments["targetRect"]["width"], 0.);
    assert!(changed.arguments["targetRect"]["width"].as_f64().unwrap() > 0.);
    wire.send(menus.hide(&owner).unwrap());
    assert_eq!(
        wire.0.pop().unwrap().method,
        "ContextMenu.hideSystemContextMenu"
    );
    assert!(!menus.is_visible(&owner));
}

#[test]
fn focused_editors_route_independent_custom_menu_callbacks_and_dismissals() {
    use incular_core::Offset;
    use incular_platform::SystemContextMenuItem as Item;
    use incular_widgets::Column;
    use std::{cell::Cell, rc::Rc};

    let first = TextEditingController::with_text("Field 1 text");
    let second = TextEditingController::with_text("Field 2 text");
    let root = with_ios_capability(Align::new(
        Alignment::TOP_LEFT,
        Column::new([
            ios_editor(&first, false, false),
            ios_editor(&second, false, false),
        ]),
    ));
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime.set_text_target_platform(incular_config::TargetPlatform::Ios);
    frame(&mut runtime);
    let hits = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
    let dismissals = Rc::new(Cell::new(0));
    let mut menus = SystemContextMenus::default();
    let mut last_action = None;
    let mut last_y = None;
    let invoke = |menus: &mut SystemContextMenus, id: &str| {
        menus.handle_platform_message(
            &serde_json::to_vec(&serde_json::json!({
                "method": "ContextMenu.onPerformCustomAction",
                "args": [0, id],
            }))
            .unwrap(),
        )
    };

    for (index, edit) in [&first, &second].into_iter().enumerate() {
        focus_by_press_at(&mut runtime, Offset::new(10., 10. + index as f32 * 28.));
        let focused = runtime.focused_element().unwrap();
        edit.set_selection(TextSelection::new(0, 5));
        frame(&mut runtime);
        let owner = SystemContextMenuController::with_system_hide_handler({
            let dismissals = dismissals.clone();
            move || dismissals.set(dismissals.get() + 1)
        });
        let title = format!("Field {} Action", index + 1);
        let item = Item::Custom {
            title: title.clone(),
            on_pressed: Rc::new({
                let count = hits[index].clone();
                move || count.set(count.get() + 1)
            }),
        };
        let mut wire = Wire::default();
        wire.send(
            runtime
                .show_focused_system_context_menu_with_items(&mut menus, &owner, vec![item])
                .unwrap()
                .unwrap(),
        );
        let show = wire.0.pop().unwrap();
        let y = show.arguments["targetRect"]["y"].as_f64().unwrap();
        if let Some(previous_y) = last_y {
            assert!(y > previous_y);
        }
        last_y = Some(y);
        let [item] = show.arguments["items"].as_array().unwrap().as_slice() else {
            panic!("the menu should contain just its supplied custom item");
        };
        assert_eq!(item["title"], title);
        let id = item["id"].as_str().unwrap();
        if let Some(previous) = last_action.as_deref() {
            assert!(matches!(
                invoke(&mut menus, previous),
                Err(SystemContextMenuError::UnknownAction(_))
            ));
        }
        assert!(invoke(&mut menus, id).unwrap());
        assert_eq!(hits[index].get(), 1);
        assert_eq!(hits[1 - index].get(), index);
        assert_eq!(runtime.focused_element(), Some(focused));
        assert_eq!(edit.selection(), TextSelection::new(0, 5));
        assert!(menus.is_visible(&owner), "iOS sends dismissal separately");
        assert!(
            menus
                .handle_platform_message(br#"{"method":"ContextMenu.onDismissSystemContextMenu"}"#)
                .unwrap()
        );
        assert!(!menus.is_visible(&owner));
        assert_eq!(dismissals.get(), index + 1);
        assert!(matches!(
            invoke(&mut menus, id),
            Err(SystemContextMenuError::NoVisibleMenu)
        ));
        last_action = Some(id.to_owned());
    }
}

#[test]
fn checked_editor_menu_rejects_unsupported_mounted_fields_without_claiming_a_menu() {
    use incular_config::{RuntimeEnvironment, TargetPlatform};
    use incular_platform::{CheckedSystemContextMenuError, SystemContextMenuItem};
    use incular_widgets::MediaQuery;

    let targets = [
        (TargetPlatform::Android, false),
        (TargetPlatform::Fuchsia, false),
        (TargetPlatform::Ios, false),
        (TargetPlatform::Linux, false),
        (TargetPlatform::MacOs, false),
        (TargetPlatform::Windows, false),
        (TargetPlatform::Linux, true),
    ];
    for (platform, supports) in targets {
        let text = TextEditingController::with_text("one two three");
        let environment = RuntimeEnvironment {
            supports_showing_system_context_menu: supports,
            ..Default::default()
        };
        let editor = Align::new(Alignment::TOP_LEFT, ios_editor(&text, false, false));
        let mut runtime = Runtime::new(MediaQuery::new(environment, editor).into()).unwrap();
        runtime.set_text_target_platform(platform);
        frame(&mut runtime);
        focus_by_press(&mut runtime);
        let focus = runtime.focused_element().expect("the editor has focus");
        let selection = TextSelection::new(0, 3);
        text.set_selection(selection);
        frame(&mut runtime);

        let mut menus = SystemContextMenus::default();
        let owner = SystemContextMenuController::new();
        for items in [None, Some(vec![SystemContextMenuItem::Copy])] {
            let result =
                runtime.show_focused_system_context_menu_checked(&mut menus, &owner, items);
            match result {
                Err(CheckedSystemContextMenuError::Unsupported) => {}
                Err(error) => panic!("{platform:?} returned the wrong error: {error}"),
                Ok(_) => panic!("{platform:?} accepted an unsupported menu"),
            }
            assert!(!menus.is_visible(&owner));
            assert_eq!(runtime.focused_element(), Some(focus));
            assert_eq!(text.selection(), selection);
        }
    }
}

#[test]
fn checked_editor_menu_delivers_supported_explicit_items_once_and_keeps_the_live_selection() {
    use incular_config::TargetPlatform;
    use incular_platform::{CheckedSystemContextMenuError, SystemContextMenuItem};

    let text = TextEditingController::with_text("one two three");
    let editor = Align::new(Alignment::TOP_LEFT, ios_editor(&text, false, false));
    let mut runtime = Runtime::new(with_ios_capability(editor).into()).unwrap();
    runtime.set_text_target_platform(TargetPlatform::Ios);
    let owner = SystemContextMenuController::new();
    let mut menus = SystemContextMenus::default();
    assert!(matches!(
        runtime.show_focused_system_context_menu_checked(&mut menus, &owner, None),
        Err(CheckedSystemContextMenuError::Protocol(
            SystemContextMenuError::NoTextInput
        ))
    ));
    frame(&mut runtime);
    focus_by_press(&mut runtime);
    let focus = runtime.focused_element().expect("the editor has focus");
    let selection = TextSelection::new(4, 7);
    text.set_selection(selection);
    frame(&mut runtime);
    assert!(
        runtime
            .show_focused_system_context_menu_checked(&mut menus, &owner, Some(vec![]))
            .unwrap()
            .is_none()
    );
    assert!(!menus.is_visible(&owner));

    let items = vec![
        SystemContextMenuItem::Copy,
        SystemContextMenuItem::Share("Share selection".into()),
    ];
    let mut wire = Wire::default();
    wire.send(
        runtime
            .show_focused_system_context_menu_checked(&mut menus, &owner, Some(items.clone()))
            .unwrap()
            .unwrap(),
    );
    assert_eq!(wire.0.len(), 1);
    assert_eq!(wire.0[0].method, "ContextMenu.showSystemContextMenu");
    assert_eq!(
        wire.0[0].arguments["items"],
        serde_json::json!([
            {"type": "copy", "callbackId": 0},
            {"type": "share", "callbackId": 0, "title": "Share selection"},
        ])
    );
    assert!(menus.is_visible(&owner));
    assert!(
        runtime
            .show_focused_system_context_menu_checked(&mut menus, &owner, Some(items))
            .unwrap()
            .is_none()
    );
    assert_eq!(runtime.focused_element(), Some(focus));
    assert_eq!(text.selection(), selection);
}

#[test]
fn explicit_system_menu_items_resolve_only_the_missing_framework_titles() {
    use incular_config::{Locale, LocalizationCatalog};
    use incular_platform::{
        SystemContextMenuItem as Item, SystemContextMenuItemRequest as Request,
    };
    use incular_widgets::{Localizations, Widget};

    struct French([Locale; 1]);
    impl LocalizationCatalog for French {
        fn supported_locales(&self) -> &[Locale] {
            &self.0
        }

        fn message(&self, locale: &Locale, key: &str) -> Option<&str> {
            if locale != &self.0[0] {
                return None;
            }
            match key {
                "widgets.share_button_label" => Some("Partager"),
                "widgets.look_up_button_label" => Some("Consulter"),
                "widgets.search_web_button_label" => Some("Chercher"),
                _ => None,
            }
        }
    }

    let value = TextEditingController::with_text("one two three");
    for french in [false, true] {
        let editor = with_ios_capability(Align::new(
            Alignment::TOP_LEFT,
            ios_editor(&value, false, false),
        ));
        let scene: Widget = if french {
            let locale: Locale = "fr".parse().unwrap();
            Localizations::new(locale.clone(), French([locale]), editor).into()
        } else {
            editor.into()
        };
        let mut runtime = Runtime::new(scene).unwrap();
        runtime.set_text_target_platform(incular_config::TargetPlatform::Ios);
        frame(&mut runtime);
        focus_by_press(&mut runtime);
        let focused = runtime.focused_element().unwrap();
        let client = runtime.flutter_text_input_configuration().unwrap().0;
        let selection = value.selection();
        let mut menus = SystemContextMenus::default();
        let controller = SystemContextMenuController::new();
        let mut wire = Wire::default();
        let mut requests = vec![Item::Copy.into(), Request::LocalizedShare];
        if french {
            requests.extend([
                Request::LocalizedLookUp,
                Request::LocalizedSearchWeb,
                Item::Share("".to_owned()).into(),
            ]);
        }
        wire.send(
            runtime
                .show_focused_system_context_menu_with_requests(&mut menus, &controller, requests)
                .unwrap()
                .unwrap(),
        );
        let [show] = &wire.0[..] else {
            panic!("exactly one show request")
        };
        assert_eq!(show.method, "ContextMenu.showSystemContextMenu");
        let items = show.arguments["items"].as_array().unwrap();
        let actual: Vec<_> = items
            .iter()
            .map(|item| {
                (
                    item["type"].as_str().unwrap(),
                    item.get("title").and_then(Value::as_str),
                )
            })
            .collect();
        if french {
            assert_eq!(
                actual,
                [
                    ("copy", None),
                    ("share", Some("Partager")),
                    ("lookUp", Some("Consulter")),
                    ("searchWeb", Some("Chercher")),
                    ("share", Some("")),
                ]
            );
        } else {
            assert_eq!(actual, [("copy", None), ("share", Some("Share"))]);
        }
        assert!(menus.is_visible(&controller));
        wire.send(menus.hide(&controller).unwrap());
        assert_eq!(wire.0[1].method, "ContextMenu.hideSystemContextMenu");
        assert!(!menus.is_visible(&controller));
        assert_eq!(runtime.focused_element(), Some(focused));
        assert_eq!(value.selection(), selection);
        assert_eq!(
            runtime.flutter_text_input_configuration().unwrap().0,
            client
        );
    }
}

#[test]
fn mounted_editor_toolbar_republishes_live_anchor_without_another_show_request() {
    use incular_config::TargetPlatform;
    use incular_widgets::Widget;

    let value = TextEditingController::with_text("one two three");
    let editor: Widget = with_ios_capability(Align::new(
        Alignment::TOP_LEFT,
        ios_editor(&value, false, false),
    ))
    .into();
    let mut runtime = Runtime::new(editor).unwrap();
    runtime.set_text_target_platform(TargetPlatform::Ios);
    frame(&mut runtime);
    focus_by_press(&mut runtime);
    frame(&mut runtime);
    let field = runtime.focused_element().unwrap();
    assert!(
        runtime
            .take_text_input_commands()
            .iter()
            .any(|command| { matches!(command, TextInputCommand::SetClient { .. }) })
    );
    assert!(runtime.take_system_context_menu_commands().is_empty());

    runtime.show_mounted_system_context_menu().unwrap();
    frame(&mut runtime);
    let mut wire = Wire::default();
    let mut send = |runtime: &mut Runtime, expected_calls: usize| {
        wire.0.clear();
        for command in runtime.take_system_context_menu_commands() {
            wire.send(command);
        }
        assert_eq!(wire.0.len(), expected_calls, "{:?}", wire.0);
        std::mem::take(&mut wire.0)
    };
    let calls = send(&mut runtime, 1);
    assert_eq!(calls[0].method, "ContextMenu.showSystemContextMenu");
    assert_eq!(
        calls[0].arguments["targetRect"]["width"].as_f64(),
        Some(0.0)
    );

    value.set_selection(TextSelection::new(4, 7));
    assert!(runtime.frame_requested());
    frame(&mut runtime);
    let calls = send(&mut runtime, 1);
    assert_eq!(calls[0].method, "ContextMenu.showSystemContextMenu");
    assert!(calls[0].arguments["targetRect"]["width"].as_f64().unwrap() > 0.0);
    assert_eq!(runtime.focused_element(), Some(field));
    assert!(runtime.take_text_input_commands().iter().all(|command| {
        !matches!(
            command,
            TextInputCommand::SetClient { .. } | TextInputCommand::Clear { .. }
        )
    }));

    frame(&mut runtime);
    send(&mut runtime, 0);
    assert!(
        runtime
            .handle_mounted_system_context_menu_message(
                br#"{"method":"ContextMenu.onDismissSystemContextMenu"}"#,
            )
            .unwrap()
    );
    value.set_selection(TextSelection::new(8, 13));
    frame(&mut runtime);
    send(&mut runtime, 0);
    runtime.show_mounted_system_context_menu().unwrap();
    frame(&mut runtime);
    send(&mut runtime, 1);
    runtime.hide_editable_text_toolbar(field, false);
    runtime.hide_mounted_system_context_menu();
    let calls = send(&mut runtime, 1);
    assert_eq!(calls[0].method, "ContextMenu.hideSystemContextMenu");
    assert!(calls[0].arguments.is_null());
    assert_eq!(runtime.focused_element(), Some(field));
    assert_eq!(value.selection(), TextSelection::new(8, 13));

    runtime.show_mounted_system_context_menu().unwrap();
    frame(&mut runtime);
    send(&mut runtime, 1);
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, with_ios_capability(SizedBox::shrink()).into())
        .unwrap();
    frame(&mut runtime);
    let calls = send(&mut runtime, 1);
    assert_eq!(calls[0].method, "ContextMenu.hideSystemContextMenu");
    assert_ne!(runtime.focused_element(), Some(field));
    frame(&mut runtime);
    send(&mut runtime, 0);
}

#[test]
fn a_browser_hosted_ios_editor_rejects_the_system_menu_without_losing_input() {
    use incular_config::TargetPlatform;
    use incular_platform::{CheckedSystemContextMenuError, SystemContextMenuItem};

    let text = TextEditingController::with_text("one two three");
    let editor = Align::new(Alignment::TOP_LEFT, ios_editor(&text, false, false));
    let mut runtime = Runtime::new(with_ios_capability(editor).into()).unwrap();
    runtime.set_text_target_platform(TargetPlatform::Ios);
    runtime.set_browser_text_input(true);
    frame(&mut runtime);
    focus_by_press(&mut runtime);
    let focus = runtime.focused_element().unwrap();
    let client = runtime.flutter_text_input_configuration().unwrap().0;
    let selection = TextSelection::new(0, 3);
    text.set_selection(selection);
    frame(&mut runtime);

    let owner = SystemContextMenuController::new();
    let mut menus = SystemContextMenus::default();
    assert!(!runtime.supports_system_context_menu_for_field(focus));
    assert!(matches!(
        runtime.show_focused_system_context_menu_checked(
            &mut menus,
            &owner,
            Some(vec![SystemContextMenuItem::Copy]),
        ),
        Err(CheckedSystemContextMenuError::Unsupported)
    ));
    assert!(matches!(
        runtime.show_mounted_system_context_menu(),
        Err(CheckedSystemContextMenuError::Unsupported)
    ));
    assert!(runtime.take_system_context_menu_commands().is_empty());
    assert!(!menus.is_visible(&owner));
    assert_eq!(runtime.focused_element(), Some(focus));
    assert_eq!(
        runtime.flutter_text_input_configuration().unwrap().0,
        client
    );
    assert_eq!(text.selection(), selection);

    // Even the same mounted iOS field can opt into the native menu only
    // when the browser text-input host contract is no longer in effect.
    runtime.set_browser_text_input(false);
    assert!(runtime.supports_system_context_menu_for_field(focus));
    assert!(runtime.show_mounted_system_context_menu().is_ok());
    assert_eq!(runtime.take_system_context_menu_commands().len(), 1);
}

#[test]
fn changing_from_native_to_browser_text_input_retires_an_idle_system_menu_immediately() {
    use incular_config::TargetPlatform;
    use incular_platform::CheckedSystemContextMenuError;

    let text = TextEditingController::with_text("one two three");
    let editor = Align::new(Alignment::TOP_LEFT, ios_editor(&text, false, false));
    let mut runtime = Runtime::new(with_ios_capability(editor).into()).unwrap();
    runtime.set_text_target_platform(TargetPlatform::Ios);
    frame(&mut runtime);
    focus_by_press(&mut runtime);
    let focus = runtime.focused_element().unwrap();
    let client = runtime.flutter_text_input_configuration().unwrap().0;
    let selection = TextSelection::new(0, 3);
    text.set_selection(selection);
    frame(&mut runtime);

    let mut wire = Wire::default();
    let mut flush = |runtime: &mut Runtime| {
        for command in runtime.take_system_context_menu_commands() {
            wire.send(command);
        }
        std::mem::take(&mut wire.0)
    };
    runtime.show_mounted_system_context_menu().unwrap();
    frame(&mut runtime);
    let calls = flush(&mut runtime);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "ContextMenu.showSystemContextMenu");
    assert!(flush(&mut runtime).is_empty());
    assert!(!runtime.frame_requested());

    runtime.set_browser_text_input(true);
    assert!(runtime.frame_requested());
    let calls = flush(&mut runtime);
    assert_eq!(
        calls.len(),
        1,
        "retire the native menu without waiting for a new frame"
    );
    assert_eq!(calls[0].method, "ContextMenu.hideSystemContextMenu");
    assert_eq!(runtime.focused_element(), Some(focus));
    assert_eq!(
        runtime.flutter_text_input_configuration().unwrap().0,
        client
    );
    assert_eq!(text.selection(), selection);

    runtime.set_browser_text_input(true);
    text.set_selection(TextSelection::new(4, 7));
    frame(&mut runtime);
    assert!(flush(&mut runtime).is_empty());
    assert!(matches!(
        runtime.show_mounted_system_context_menu(),
        Err(CheckedSystemContextMenuError::Unsupported)
    ));

    runtime.set_browser_text_input(false);
    frame(&mut runtime);
    assert!(
        flush(&mut runtime).is_empty(),
        "don't reopen the old menu automatically"
    );
    runtime.show_mounted_system_context_menu().unwrap();
    let calls = flush(&mut runtime);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "ContextMenu.showSystemContextMenu");
}
