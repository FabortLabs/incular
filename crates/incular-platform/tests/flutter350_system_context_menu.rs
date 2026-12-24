use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    convert::Infallible,
    future::{Future, ready},
    pin::pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};

use incular_core::{Offset, Rect, Size};
use incular_platform::{
    FlutterChannelMicrotask, FlutterInboundMessenger, FlutterPlatformMessenger,
    SystemContextMenuCommand as Command, SystemContextMenuController as Controller,
    SystemContextMenuError as Error, SystemContextMenuItem as Item, SystemContextMenus as Menus,
    TextInputClientId,
    message_codecs::{JsonMethodCodec, JsonMethodCodecError, MethodCall},
};
use serde_json::{Value, json};

const CLIENT: Option<TextInputClientId> = Some(TextInputClientId::new(1));

// services/system_context_menu_controller_test.dart:687.
#[test]
fn a_late_menu_action_replies_once_without_breaking_the_inbound_pump() {
    let tasks = Rc::new(RefCell::new(VecDeque::<FlutterChannelMicrotask>::new()));
    let inbound = FlutterInboundMessenger::new({
        let tasks = tasks.clone();
        move |work| tasks.borrow_mut().push_back(work)
    });
    let menus = Rc::new(RefCell::new(Menus::default()));
    let channel = "flutter/platform";
    inbound.set_message_handler(channel, {
        let menus = menus.clone();
        move |packet, respond| {
            let result = menus
                .borrow_mut()
                .reply_to_platform_message(&packet.unwrap())
                .unwrap();
            respond(result.or_else(|| {
                Some(JsonMethodCodec::encode_success_envelope(&json!("other service")).unwrap())
            }));
        }
    });
    let send = |method: &str, arguments: Value| {
        let answer = Rc::new(RefCell::new(Vec::new()));
        let payload = JsonMethodCodec::encode_method_call(&MethodCall {
            method: method.into(),
            arguments,
        })
        .unwrap();
        inbound.push(channel, Some(payload), {
            let answer = answer.clone();
            move |reply| answer.borrow_mut().push(reply)
        });
        loop {
            let work = tasks.borrow_mut().pop_front();
            let Some(work) = work else { break };
            work();
        }
        let payloads = answer.borrow();
        assert_eq!(payloads.len(), 1);
        JsonMethodCodec::decode_envelope(payloads[0].as_deref().unwrap())
    };
    let check_ignored = |reply, diagnostic: &str| {
        if cfg!(debug_assertions) {
            assert!(matches!(reply, Err(JsonMethodCodecError::Platform(error))
                if error.code == "error" && error.details.is_null() && error.stacktrace.is_none()
                && error.message.as_deref().is_some_and(|message| message.contains(diagnostic))));
        } else {
            assert_eq!(reply.unwrap(), Value::Null);
        }
    };
    let action = "ContextMenu.onPerformCustomAction";
    check_ignored(
        send(action, json!([0, "test-id"])),
        "no visible system menu",
    );
    assert_eq!(
        send("System.requestAppExit", Value::Null).unwrap(),
        "other service"
    );

    let owner = Controller::new();
    let (item, calls) = custom("Active");
    let id = custom_ids(
        &mut menus.borrow_mut(),
        &owner,
        rect(0., 20.),
        vec![item],
        &["Active"],
    )
    .remove(0);
    check_ignored(send(action, json!([1, "unknown"])), "no action with ID");
    assert_eq!(calls.get(), 0);
    assert_eq!(send(action, json!([1, &id])).unwrap(), Value::Null);
    assert_eq!(calls.get(), 1);
    assert!(menus.borrow_mut().hide(&owner).is_some());
    check_ignored(send(action, json!([1, &id])), "no visible system menu");
    assert_eq!(calls.get(), 1);
}

#[derive(Default)]
struct Wire(Vec<MethodCall<Value>>);

impl FlutterPlatformMessenger for Wire {
    type Error = Infallible;

    fn send_platform_message(
        &mut self,
        channel: &'static str,
        bytes: Option<Vec<u8>>,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, Self::Error>> {
        assert_eq!(channel, "flutter/platform");
        self.0
            .push(JsonMethodCodec::decode_method_call(&bytes.expect("method call bytes")).unwrap());
        ready(Ok(None))
    }
}

impl Wire {
    fn send(&mut self, command: Option<Command>) {
        if let Some(command) = command {
            let mut cx = Context::from_waker(Waker::noop());
            assert!(matches!(
                pin!(command.send(self)).poll(&mut cx),
                Poll::Ready(Ok(()))
            ));
        }
    }

    fn expect(&mut self, method: &str, arguments: Value) {
        assert_eq!(
            std::mem::take(&mut self.0),
            [MethodCall {
                method: method.into(),
                arguments
            }]
        );
    }
}

fn rect(x: f32, length: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, x), Size::new(length, length))
}

fn show_args(x: f32, length: f32, types: Value) -> Value {
    json!({
        "targetRect": {"x": x, "y": x, "width": length, "height": length},
        "items": types,
    })
}

fn item(kind: &str) -> Value {
    json!({"type": kind, "callbackId": 0})
}

#[test]
fn showing_and_hiding_one_controller_is_idempotent() {
    let (mut menus, mut wire) = (Menus::default(), Wire::default());
    let controller = Controller::new();
    let first = rect(0.0, 100.0);
    let next = rect(1.0, 200.0);
    assert!(!menus.is_visible(&controller));
    assert!(wire.0.is_empty());

    for (target, x, width) in [(first, 0.0, 100.0), (next, 1.0, 200.0)] {
        let command = menus
            .show_with_items(&controller, CLIENT, target, vec![Item::Copy])
            .unwrap();
        assert!(menus.is_visible(&controller));
        wire.send(command);
        wire.expect(
            "ContextMenu.showSystemContextMenu",
            show_args(x, width, json!([item("copy")])),
        );
        assert!(
            menus
                .show_with_items(&controller, CLIENT, target, vec![Item::Copy])
                .unwrap()
                .is_none()
        );
        assert!(menus.is_visible(&controller));
        assert!(wire.0.is_empty());
    }

    wire.send(menus.hide(&controller));
    assert!(!menus.is_visible(&controller));
    wire.expect("ContextMenu.hideSystemContextMenu", Value::Null);
    assert!(menus.hide(&controller).is_none());
    assert!(wire.0.is_empty());

    wire.send(
        menus
            .show_with_items(&controller, CLIENT, next, vec![Item::Copy])
            .unwrap(),
    );
    assert!(menus.is_visible(&controller));
    wire.expect(
        "ContextMenu.showSystemContextMenu",
        show_args(1.0, 200.0, json!([item("copy")])),
    );
    wire.send(menus.hide(&controller));
    assert!(!menus.is_visible(&controller));
    wire.expect("ContextMenu.hideSystemContextMenu", Value::Null);
}

#[test]
fn platform_dismissal_clears_visibility_without_echoing_hide() {
    let (mut menus, mut wire) = (Menus::default(), Wire::default());
    let count = Rc::new(Cell::new(0));
    let controller = Controller::with_system_hide_handler({
        let count = count.clone();
        move || count.set(count.get() + 1)
    });
    assert_eq!(count.get(), 0);
    assert!(!menus.is_visible(&controller));

    wire.send(
        menus
            .show_with_items(&controller, CLIENT, rect(0.0, 100.0), vec![Item::Copy])
            .unwrap(),
    );
    wire.expect(
        "ContextMenu.showSystemContextMenu",
        show_args(0.0, 100.0, json!([item("copy")])),
    );
    assert!(menus.is_visible(&controller));
    assert!(
        menus
            .handle_platform_message(br#"{"method":"ContextMenu.onDismissSystemContextMenu"}"#)
            .unwrap()
    );
    assert_eq!(count.get(), 1);
    assert!(!menus.is_visible(&controller));
    assert!(menus.hide(&controller).is_none());
    assert!(wire.0.is_empty());
}

#[test]
fn a_second_controller_cannot_replace_a_visible_distinct_menu() {
    let mut menus = Menus::default();
    let first = Controller::new();
    let second = Controller::new();
    let mut wire = Wire::default();
    assert!(!menus.is_visible(&first));
    let target = rect(0.0, 100.0);
    wire.send(
        menus
            .show_with_items(&first, CLIENT, target, vec![Item::Copy])
            .unwrap(),
    );
    assert!(menus.is_visible(&first));
    assert!(!menus.is_visible(&second));
    assert!(matches!(
        menus.show_with_items(&second, CLIENT, rect(1.0, 200.0), vec![Item::Copy]),
        Err(Error::AlreadyVisible)
    ));
    assert!(menus.is_visible(&first));
    assert!(!menus.is_visible(&second));
    assert!(menus.hide(&first).is_some());
    assert!(!menus.is_visible(&first));
    assert!(!menus.is_visible(&second));
}

#[test]
fn one_controller_cannot_hide_the_other_and_visibility_can_transfer() {
    let (mut menus, mut wire) = (Menus::default(), Wire::default());
    let first = Controller::new();
    let second = Controller::new();
    for (owner, other, x, width) in [(&first, &second, 0.0, 100.0), (&second, &first, 1.0, 200.0)] {
        wire.send(
            menus
                .show_with_items(owner, CLIENT, rect(x, width), vec![Item::Copy])
                .unwrap(),
        );
        assert!(menus.is_visible(owner));
        assert!(!menus.is_visible(other));
        wire.expect(
            "ContextMenu.showSystemContextMenu",
            show_args(x, width, json!([item("copy")])),
        );
        assert!(menus.hide(other).is_none());
        assert!(menus.is_visible(owner));
        assert!(wire.0.is_empty());
        wire.send(menus.hide(owner));
        assert!(!menus.is_visible(owner));
        assert!(!menus.is_visible(other));
        wire.expect("ContextMenu.hideSystemContextMenu", Value::Null);
    }
}

#[test]
fn changing_items_republishes_exact_order_and_localized_title() {
    let (mut menus, mut wire) = (Menus::default(), Wire::default());
    let controller = Controller::new();
    let target = rect(0.0, 100.0);
    let first = vec![
        Item::Cut,
        Item::Copy,
        Item::Paste,
        Item::SelectAll,
        Item::SearchWeb("Special Search".into()),
    ];
    wire.send(
        menus
            .show_with_items(&controller, CLIENT, target, first.clone())
            .unwrap(),
    );
    assert!(menus.is_visible(&controller));
    wire.expect(
        "ContextMenu.showSystemContextMenu",
        show_args(
            0.0,
            100.0,
            json!([
                item("cut"), item("copy"), item("paste"), item("selectAll"),
                {"type": "searchWeb", "callbackId": 0, "title": "Special Search"},
            ]),
        ),
    );
    assert!(
        menus
            .show_with_items(&controller, CLIENT, target, first)
            .unwrap()
            .is_none()
    );
    assert!(menus.is_visible(&controller));
    wire.send(
        menus
            .show_with_items(&controller, CLIENT, target, vec![Item::Cut])
            .unwrap(),
    );
    wire.expect(
        "ContextMenu.showSystemContextMenu",
        show_args(0.0, 100.0, json!([item("cut")])),
    );
    wire.send(menus.hide(&controller));
    assert!(!menus.is_visible(&controller));
}

#[test]
fn empty_menu_and_inactive_text_client_do_not_mutate_visibility() {
    let mut menus = Menus::default();
    let controller = Controller::new();
    let target = rect(0.0, 100.0);
    assert!(!menus.is_visible(&controller));
    assert!(matches!(
        menus.show_with_items(&controller, CLIENT, target, vec![]),
        Err(Error::EmptyItems)
    ));
    assert!(!menus.is_visible(&controller));
    assert!(matches!(
        menus.show_with_items(&controller, None, target, vec![Item::Copy]),
        Err(Error::NoTextInput)
    ));
    assert!(!menus.is_visible(&controller));
    assert!(menus.hide(&controller).is_none());
}

fn custom(title: &str) -> (Item, Rc<Cell<usize>>) {
    let count = Rc::new(Cell::new(0));
    (
        Item::Custom {
            title: title.into(),
            on_pressed: Rc::new({
                let count = count.clone();
                move || count.set(count.get() + 1)
            }),
        },
        count,
    )
}

fn custom_ids(
    menus: &mut Menus,
    owner: &Controller,
    target: Rect,
    items: Vec<Item>,
    titles: &[&str],
) -> Vec<String> {
    let mut wire = Wire::default();
    wire.send(menus.show_with_items(owner, CLIENT, target, items).unwrap());
    let [call] = &wire.0[..] else {
        panic!("expected one platform call to show the menu");
    };
    assert_eq!(call.method, "ContextMenu.showSystemContextMenu");
    let encoded = call.arguments["items"].as_array().unwrap();
    assert_eq!(encoded.len(), titles.len());
    encoded
        .iter()
        .zip(titles)
        .map(|(item, title)| {
            assert_eq!(item["type"], "custom");
            assert_eq!(item["title"], *title);
            item["id"].as_str().unwrap().to_owned()
        })
        .collect()
}

fn click(menus: &mut Menus, id: &str) -> Result<bool, Error> {
    menus.handle_platform_message(
        &serde_json::to_vec(&json!({
            "method": "ContextMenu.onPerformCustomAction",
            "args": [1, id],
        }))
        .unwrap(),
    )
}

#[test]
fn custom_callbacks_route_independently_and_hide_clears_both() {
    let mut menus = Menus::default();
    let owner = Controller::new();
    let (action_one, one) = custom("Action 1");
    let (action_two, two) = custom("Action 2");
    let ids = custom_ids(
        &mut menus,
        &owner,
        rect(0.0, 100.0),
        vec![action_one, action_two],
        &["Action 1", "Action 2"],
    );
    assert!(menus.is_visible(&owner));
    assert_ne!(ids[0], ids[1]);
    assert!(click(&mut menus, &ids[0]).unwrap());
    assert_eq!((one.get(), two.get()), (1, 0));
    assert!(click(&mut menus, &ids[1]).unwrap());
    assert_eq!((one.get(), two.get()), (1, 1));
    let mut wire = Wire::default();
    wire.send(menus.hide(&owner));
    wire.expect("ContextMenu.hideSystemContextMenu", Value::Null);
    assert!(!menus.is_visible(&owner));
    for id in ids {
        assert!(matches!(click(&mut menus, &id), Err(Error::NoVisibleMenu)));
    }
    assert_eq!((one.get(), two.get()), (1, 1));
}

#[test]
fn separate_controllers_never_share_actions() {
    let mut menus = Menus::default();
    let (first, second) = (Controller::new(), Controller::new());
    let (old, old_count) = custom("Controller 1 Action");
    let (new, new_count) = custom("Controller 2 Action");
    let old_id = custom_ids(
        &mut menus,
        &first,
        rect(0.0, 100.0),
        vec![old],
        &["Controller 1 Action"],
    )
    .remove(0);
    assert!(menus.is_visible(&first));
    Wire::default().send(menus.hide(&first));
    assert!(!menus.is_visible(&first));
    let new_id = custom_ids(
        &mut menus,
        &second,
        rect(1.0, 200.0),
        vec![new],
        &["Controller 2 Action"],
    )
    .remove(0);
    assert!(menus.is_visible(&second));
    assert!(click(&mut menus, &new_id).unwrap());
    assert_eq!((old_count.get(), new_count.get()), (0, 1));
    assert!(matches!(click(&mut menus, &old_id), Err(Error::UnknownAction(id)) if id == old_id));
    assert_eq!((old_count.get(), new_count.get()), (0, 1));
}

#[test]
fn dismissed_and_absent_menus_cannot_dispatch_actions() {
    let mut menus = Menus::default();
    assert!(matches!(
        click(&mut menus, "any-id"),
        Err(Error::NoVisibleMenu)
    ));
    let owner = Controller::new();
    let (action, count) = custom("Action");
    let id = custom_ids(
        &mut menus,
        &owner,
        rect(0.0, 100.0),
        vec![action],
        &["Action"],
    )
    .remove(0);
    assert!(menus.is_visible(&owner));
    assert!(matches!(
        click(&mut menus, "non-existent-id"),
        Err(Error::UnknownAction(id)) if id == "non-existent-id"
    ));
    assert_eq!(count.get(), 0);
    assert!(
        menus
            .handle_platform_message(br#"{"method":"ContextMenu.onDismissSystemContextMenu"}"#)
            .unwrap()
    );
    assert!(!menus.is_visible(&owner));
    assert!(matches!(click(&mut menus, &id), Err(Error::NoVisibleMenu)));
    assert_eq!(count.get(), 0);
}

#[test]
fn showing_new_contents_invalidates_ids_but_an_identical_show_does_not_publish() {
    let mut menus = Menus::default();
    let owner = Controller::new();
    let target = rect(0.0, 100.0);
    let (old, old_count) = custom("Old Action");
    let (new, new_count) = custom("New Action");
    let old_id = custom_ids(
        &mut menus,
        &owner,
        target,
        vec![old.clone()],
        &["Old Action"],
    )
    .remove(0);
    assert!(menus.is_visible(&owner));
    assert!(
        menus
            .show_with_items(&owner, CLIENT, target, vec![old])
            .unwrap()
            .is_none()
    );
    let new_id = custom_ids(&mut menus, &owner, target, vec![new], &["New Action"]).remove(0);
    assert!(menus.is_visible(&owner));
    assert!(matches!(click(&mut menus, &old_id), Err(Error::UnknownAction(id)) if id == old_id));
    assert_eq!((old_count.get(), new_count.get()), (0, 0));
    assert!(click(&mut menus, &new_id).unwrap());
    assert_eq!((old_count.get(), new_count.get()), (0, 1));
}

#[test]
fn controller_diagnostics_reflect_visibility_callback_system_hide_and_disposal() {
    let mut menus = Menus::default();
    let controller = Controller::with_system_hide_handler(|| {});
    let values = |menus: &Menus| {
        controller
            .debug_properties(menus)
            .map(|node| (node["name"].clone(), node["value"].clone()))
    };
    assert_eq!(
        values(&menus),
        [
            (json!("isVisible"), json!(false)),
            (json!("onSystemHide"), json!(true)),
            (json!("_hiddenBySystem"), json!(false)),
            (json!("_isDisposed"), json!(false)),
        ]
    );

    let client = Some(incular_platform::TextInputClientId::new(1));
    assert!(
        menus
            .show_with_items(&controller, client, rect(0., 20.), vec![Item::Copy])
            .unwrap()
            .is_some()
    );
    assert_eq!(values(&menus)[0].1, true);
    let dismissal = JsonMethodCodec::encode_method_call(&MethodCall {
        method: "ContextMenu.onDismissSystemContextMenu".into(),
        arguments: Value::Null,
    })
    .unwrap();
    assert!(menus.handle_platform_message(&dismissal).unwrap());
    assert_eq!(values(&menus)[0].1, false);
    assert_eq!(values(&menus)[2].1, true);

    assert!(
        menus
            .show_with_items(&controller, client, rect(0., 20.), vec![Item::Copy])
            .unwrap()
            .is_some()
    );
    assert_eq!(values(&menus)[2].1, false);
    assert!(menus.dispose_controller(&controller).is_some());
    assert!(menus.dispose_controller(&controller).is_none());
    assert_eq!(values(&menus)[0].1, false);
    assert_eq!(values(&menus)[3].1, true);
    assert!(matches!(
        menus.show_with_items(&controller, client, rect(0., 20.), vec![Item::Copy]),
        Err(Error::Disposed)
    ));
}

#[test]
fn look_up_interoperable_menu_item_exposes_only_its_title() {
    assert_item_title(Item::LookUp("my title".into()));
}

#[test]
fn search_web_interoperable_menu_item_exposes_only_its_title() {
    assert_item_title(Item::SearchWeb("my title".into()));
}

#[test]
fn share_interoperable_menu_item_exposes_only_its_title() {
    assert_item_title(Item::Share("my title".into()));
}

fn assert_item_title(item: Item) {
    let properties = item.debug_properties();
    assert_eq!(properties.len(), 1);
    assert_eq!(properties[0]["name"], "title");
    assert_eq!(properties[0]["value"], "my title");
}

#[test]
fn every_builtin_system_item_has_the_reference_wire_type_and_title_policy() {
    let (mut menus, mut wire) = (Menus::default(), Wire::default());
    let controller = Controller::new();
    let target = rect(10., 20.);
    wire.send(
        menus
            .show_with_items(
                &controller,
                CLIENT,
                target,
                vec![
                    Item::Copy,
                    Item::Cut,
                    Item::Paste,
                    Item::SelectAll,
                    Item::LookUp("Look Up".into()),
                    Item::SearchWeb("Search Web".into()),
                    Item::Share("Share".into()),
                    Item::LiveText,
                ],
            )
            .unwrap(),
    );
    wire.expect(
        "ContextMenu.showSystemContextMenu",
        show_args(
            10.,
            20.,
            json!([
                item("copy"), item("cut"), item("paste"), item("selectAll"),
                {"type": "lookUp", "callbackId": 0, "title": "Look Up"},
                {"type": "searchWeb", "callbackId": 0, "title": "Search Web"},
                {"type": "share", "callbackId": 0, "title": "Share"},
                item("captureTextFromCamera"),
            ]),
        ),
    );
}

#[test]
fn platform_reader_roundtrips_the_live_text_menu_item_without_a_title() {
    // Flutter's system_context_menu_utils.dart also parses this type in a
    // test utility. The decoder models the platform reader, not a second
    // public API for outgoing menu items.
    #[derive(serde::Deserialize, Debug, PartialEq)]
    #[serde(tag = "type")]
    enum NativeSelection {
        #[serde(rename = "captureTextFromCamera")]
        LiveText,
    }

    let (mut menus, mut wire) = (Menus::default(), Wire::default());
    wire.send(
        menus
            .show_with_items(
                &Controller::new(),
                CLIENT,
                rect(0., 10.),
                vec![Item::LiveText],
            )
            .unwrap(),
    );
    let call = wire.0.pop().unwrap();
    let payload = call.arguments;
    let item = payload["items"][0].clone();
    assert_eq!(
        serde_json::from_value::<NativeSelection>(item).unwrap(),
        NativeSelection::LiveText
    );
}

#[test]
fn standard_copy_and_two_custom_items_keep_their_order_and_action_ids() {
    let (first, first_hits) = custom("Custom Action 1");
    let (second, second_hits) = custom("Custom Action 2");
    let mut menus = Menus::default();
    let mut wire = Wire::default();
    let controller = Controller::new();
    wire.send(
        menus
            .show_with_items(
                &controller,
                CLIENT,
                rect(0., 20.),
                vec![Item::Copy, first, second],
            )
            .unwrap(),
    );
    let args = wire.0.pop().unwrap().arguments;
    let [copy, first, second] = args["items"].as_array().unwrap().as_slice() else {
        panic!("expected a built-in and two custom items")
    };
    assert_eq!(copy, &item("copy"));
    assert_eq!(first["title"], "Custom Action 1");
    assert_eq!(second["title"], "Custom Action 2");
    let first_id = first["id"].as_str().unwrap();
    let second_id = second["id"].as_str().unwrap();
    assert_ne!(first_id, second_id);
    assert!(click(&mut menus, first_id).unwrap());
    assert_eq!((first_hits.get(), second_hits.get()), (1, 0));
    assert!(click(&mut menus, second_id).unwrap());
    assert_eq!((first_hits.get(), second_hits.get()), (1, 1));
}

/// A host that draws the menu itself reads the same command without a channel
/// and answers with plain calls.
#[test]
fn a_native_host_reads_the_items_and_reports_choices_directly() {
    use incular_platform::{SystemContextMenuEntry as Entry, SystemContextMenuRequest as Request};
    let (item, hits) = custom("Shout");
    let hidden = Rc::new(Cell::new(0));
    let controller = Controller::with_system_hide_handler({
        let hidden = hidden.clone();
        move || hidden.set(hidden.get() + 1)
    });
    let mut menus = Menus::default();
    let command = menus
        .show_with_items(
            &controller,
            CLIENT,
            rect(4., 20.),
            vec![
                Item::Cut,
                Item::Copy,
                Item::Paste,
                Item::SelectAll,
                Item::LiveText,
                Item::LookUp("Look up".into()),
                Item::SearchWeb("Search".into()),
                Item::Share("Share".into()),
                item,
            ],
        )
        .unwrap()
        .expect("a menu to show");
    let Request::Show { target, items } = command.request() else {
        panic!("the menu shows")
    };
    assert_eq!(target, rect(4., 20.));
    let Some((Entry::Custom { id, title }, system)) = items.split_last() else {
        panic!("the custom item is last")
    };
    assert_eq!(title, "Shout");
    assert_eq!(
        system,
        [
            Entry::Cut,
            Entry::Copy,
            Entry::Paste,
            Entry::SelectAll,
            Entry::LiveText,
            Entry::LookUp("Look up".into()),
            Entry::SearchWeb("Search".into()),
            Entry::Share("Share".into()),
        ]
    );
    menus.perform_action(id).unwrap();
    assert_eq!(hits.get(), 1);
    assert!(matches!(
        menus.perform_action("nothing"),
        Err(Error::UnknownAction(_))
    ));

    menus.dismissed_by_system().unwrap();
    assert_eq!(hidden.get(), 1);
    assert!(!menus.is_visible(&controller));
    assert!(matches!(
        menus.dismissed_by_system(),
        Err(Error::NoVisibleMenu)
    ));

    let _ = menus
        .show_with_items(&controller, CLIENT, rect(4., 20.), vec![Item::Copy])
        .unwrap();
    let hide = menus.hide(&controller).expect("the menu was up");
    assert_eq!(hide.request(), Request::Hide);
}
