use std::{cell::RefCell, rc::Rc};

use incular_animation::scheduler::{has_ready_scheduled_task, run_one_scheduled_task};
use incular_config::{Constraints, RuntimeEnvironment, TextDirection};
use incular_core::{
    Size,
    standard_message_codec::{MessageCodecError, MessageValue, StandardMessageCodec},
};
use incular_platform::{AccessibilityMessenger, SemanticsEvent, SemanticsService};
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextEditingValue, TextSelection};
use incular_widgets::{
    EditableText, FocusNode, RawAutocomplete, SemanticsAnnouncementError,
    SemanticsAnnouncementHost, SizedBox, View, ViewController, ViewId, ViewMetrics, Widget,
    WidgetsApp,
};

type Traffic = Rc<RefCell<Vec<MessageValue>>>;
type Errors = Rc<RefCell<Vec<SemanticsAnnouncementError>>>;

struct Messenger {
    messages: Traffic,
    fail: bool,
}

impl AccessibilityMessenger for Messenger {
    type Error = MessageCodecError;

    async fn send_accessibility_message(
        &mut self,
        channel: &'static str,
        payload: Vec<u8>,
    ) -> Result<(), Self::Error> {
        assert_eq!(channel, "flutter/accessibility");
        let envelope = StandardMessageCodec::decode_message(Some(&payload)).unwrap();
        self.messages.borrow_mut().push(envelope);
        if self.fail {
            StandardMessageCodec::decode_message(Some(&[255])).map(|_| ())
        } else {
            Ok(())
        }
    }
}

fn mount(
    view: Option<ViewId>,
    supports_announce: bool,
    fail: bool,
) -> (Runtime, TextEditingController, FocusNode, Traffic, Errors) {
    let controller = TextEditingController::new();
    let focus = FocusNode::new();
    let options = RawAutocomplete::new(["chameleon", "elephant"], |value| (*value).to_owned())
        .text_editing_controller(controller.clone())
        .focus_node(focus.clone())
        .options_builder(|value| {
            ["chameleon", "elephant"]
                .into_iter()
                .filter(|name| name.contains(value.text.as_str()))
                .collect()
        })
        .field_view_builder(|_, editing, focus, _| {
            EditableText::new(editing.clone())
                .focus_node(focus.clone())
                .text_direction(TextDirection::Ltr)
                .size(Size::new(800., 30.))
                .into()
        })
        .options_view_builder(|_, _, _| Widget::from(SizedBox::expand()).with_key("options"));
    let messages = Traffic::default();
    let errors = Errors::default();
    let hosted = SemanticsAnnouncementHost::new(
        {
            let messages = messages.clone();
            move |announcement| {
                let messages = messages.clone();
                async move {
                    SemanticsService::new(Messenger { messages, fail })
                        .send_announcement(announcement)
                        .await
                }
            }
        },
        options,
    )
    .on_error({
        let errors = errors.clone();
        move |error| errors.borrow_mut().push(error)
    });
    let app = WidgetsApp::new(hosted);
    let environment = RuntimeEnvironment {
        supports_announce,
        viewport: Size::new(800., 600.),
        ..Default::default()
    };
    let widget = if let Some(id) = view {
        View::with_controller(
            ViewController::new(id, ViewMetrics::new(800, 600, 1.), environment.clone()),
            app,
        )
        .into_widget()
    } else {
        app.into()
    };
    let mut runtime = Runtime::new(widget).unwrap();
    runtime.set_environment(environment);
    (runtime, controller, focus, messages, errors)
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    for _ in 0..12 {
        if !has_ready_scheduled_task() {
            break;
        }
        let _ = run_one_scheduled_task();
    }
    assert!(!has_ready_scheduled_task());
}

fn edit(controller: &TextEditingController, text: &str) {
    controller.set_value(
        TextEditingValue::new(text).with_selection(TextSelection::collapsed(text.len())),
    );
}

fn options_visible(runtime: &Runtime) -> bool {
    runtime.tree().element_with_key(&"options".into()).is_some()
}

fn announcement(view_id: i64, message: &str) -> MessageValue {
    use MessageValue::{Int, Map, String};
    let value = |key: &str, value| (String(key.into()), value);
    Map(vec![
        value("type", String("announce".into())),
        value(
            "data",
            Map(vec![
                value("viewId", Int(view_id)),
                value("message", String(message.into())),
                value("textDirection", Int(1)),
            ]),
        ),
    ])
}

#[test]
fn announcements_track_empty_to_nonempty_changes_only_and_respect_the_host_capability() {
    for supports in [true, false] {
        let (mut runtime, controller, focus, messages, errors) = mount(None, supports, false);
        frame(&mut runtime);
        assert!(!options_visible(&runtime));
        assert!(messages.borrow().is_empty());

        focus.request_focus();
        frame(&mut runtime);
        assert!(options_visible(&runtime));
        if supports {
            assert_eq!(
                *messages.borrow(),
                [announcement(0, "Search results found")]
            );
        } else {
            assert!(messages.borrow().is_empty());
        }
        messages.borrow_mut().clear();
        edit(&controller, "a");
        frame(&mut runtime);
        assert!(options_visible(&runtime));
        assert!(messages.borrow().is_empty());
        edit(&controller, "zzzz");
        frame(&mut runtime);
        assert!(!options_visible(&runtime));
        if supports {
            assert_eq!(*messages.borrow(), [announcement(0, "No results found")]);
        } else {
            assert!(messages.borrow().is_empty());
        }
        assert!(errors.borrow().is_empty());
    }
}

#[test]
fn failing_accessibility_transport_reports_the_context_without_hiding_the_results() {
    let (mut runtime, _, focus, messages, errors) = mount(None, true, true);
    frame(&mut runtime);
    focus.request_focus();
    frame(&mut runtime);
    assert!(options_visible(&runtime));
    assert_eq!(
        *messages.borrow(),
        [announcement(0, "Search results found")]
    );
    let errors = errors.borrow();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].announcement.view_id, 0);
    assert_eq!(errors[0].library, "widgets library");
    assert_eq!(errors[0].context, "while sending semantics announcement");
    assert!(
        errors[0]
            .detail
            .contains("unknown standard message type 255")
    );
}

#[test]
fn a_nonprimary_view_announces_on_its_own_id_not_the_primary_view() {
    let (mut primary, _, primary_focus, primary_traffic, _) = mount(None, true, false);
    let (mut secondary, _, secondary_focus, secondary_traffic, errors) =
        mount(Some(ViewId::new(1)), true, false);
    frame(&mut primary);
    frame(&mut secondary);
    assert!(primary_traffic.borrow().is_empty());
    assert!(secondary_traffic.borrow().is_empty());

    secondary_focus.request_focus();
    frame(&mut secondary);
    assert!(options_visible(&secondary));
    assert!(primary_traffic.borrow().is_empty());
    assert_eq!(
        *secondary_traffic.borrow(),
        [announcement(1, "Search results found")]
    );
    primary_focus.request_focus();
    frame(&mut primary);
    assert_eq!(
        *primary_traffic.borrow(),
        [announcement(0, "Search results found")]
    );
    assert_eq!(secondary_traffic.borrow().len(), 1);
    assert!(errors.borrow().is_empty());
}

#[test]
fn without_a_host_of_its_own_the_window_announces() {
    let controller = TextEditingController::new();
    let focus = FocusNode::new();
    let field = RawAutocomplete::new(["chameleon"], |value| (*value).to_owned())
        .text_editing_controller(controller.clone())
        .focus_node(focus.clone())
        .options_builder(|value| {
            ["chameleon"]
                .into_iter()
                .filter(|name| name.contains(value.text.as_str()))
                .collect()
        })
        .field_view_builder(|_, editing, focus, _| {
            EditableText::new(editing.clone())
                .focus_node(focus.clone())
                .size(Size::new(800., 30.))
                .into()
        })
        .options_view_builder(|_, _, _| SizedBox::expand().into());
    let mut runtime = Runtime::new(WidgetsApp::new(field).into()).unwrap();
    runtime.set_environment(RuntimeEnvironment {
        supports_announce: true,
        viewport: Size::new(800., 600.),
        ..Default::default()
    });
    let said = Rc::new(RefCell::new(Vec::new()));
    runtime.set_semantics_event_handler(Some(Rc::new({
        let said = said.clone();
        move |node, event| {
            if let SemanticsEvent::Announce(announcement) = event {
                assert_eq!(node, None);
                said.borrow_mut().push(announcement.message);
            }
        }
    })));
    frame(&mut runtime);
    focus.request_focus();
    frame(&mut runtime);
    edit(&controller, "zebra");
    frame(&mut runtime);
    assert_eq!(said.borrow().last().unwrap(), "No results found");
}
