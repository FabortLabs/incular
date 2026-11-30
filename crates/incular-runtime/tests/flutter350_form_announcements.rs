//! Form validation announcements through the view's accessibility transport.

use std::{cell::RefCell, rc::Rc};

use incular_animation::scheduler::{has_ready_scheduled_task, run_one_scheduled_task};
use incular_config::{Constraints, RuntimeEnvironment, TextDirection};
use incular_core::{
    Size,
    standard_message_codec::{MessageCodecError, MessageValue, StandardMessageCodec},
};
use incular_platform::{
    AccessibilityMessenger, Assertiveness, SemanticsAnnouncement, SemanticsService,
};
use incular_runtime::Runtime;
use incular_widgets::{
    Column, Directionality, Form, GenericFormField, SemanticsAnnouncementError,
    SemanticsAnnouncementHost, SizedBox, Text, ViewId, Widget, internal::Key,
};

type Deliveries = Rc<RefCell<Vec<SemanticsAnnouncement>>>;
type Wire = Rc<RefCell<Vec<MessageValue>>>;
type Errors = Rc<RefCell<Vec<SemanticsAnnouncementError>>>;

struct Messenger {
    wire: Wire,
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
        self.wire
            .borrow_mut()
            .push(StandardMessageCodec::decode_message(Some(&payload)).unwrap());
        if self.fail {
            StandardMessageCodec::decode_message(Some(&[255])).map(|_| ())
        } else {
            Ok(())
        }
    }
}

fn mount(
    support: bool,
    fail: bool,
    fields: [(&'static str, Option<&'static str>); 2],
) -> (Runtime, Form, Deliveries, Wire, Errors) {
    let form = Form::new();
    let fields = fields.map(|(value, error)| {
        let state = form.register_value(Some(value.to_owned()));
        GenericFormField::new({
            let state = state.clone();
            move |_: Option<&String>| {
                state.error_text().map_or_else(
                    || SizedBox::shrink().into(),
                    |text| Widget::from(Text::new(text.clone())).with_key(text.as_str()),
                )
            }
        })
        .state(state)
        .validator(move |_| error.map(str::to_owned))
    });
    let deliveries = Deliveries::default();
    let wire = Wire::default();
    let errors = Errors::default();
    let hosted = SemanticsAnnouncementHost::new(
        {
            let deliveries = deliveries.clone();
            let wire = wire.clone();
            move |announcement| {
                deliveries.borrow_mut().push(announcement.clone());
                let wire = wire.clone();
                async move {
                    SemanticsService::new(Messenger { wire, fail })
                        .send_announcement(announcement)
                        .await
                }
            }
        },
        Directionality::new(TextDirection::Ltr, form.clone().child(Column::new(fields))),
    )
    .fallback_view(ViewId::new(37))
    .on_error({
        let errors = errors.clone();
        move |error| errors.borrow_mut().push(error)
    });
    let mut runtime = Runtime::new(Column::new([hosted]).into()).unwrap();
    runtime.set_environment(RuntimeEnvironment {
        supports_announce: support,
        ..Default::default()
    });
    frame(&mut runtime);
    (runtime, form, deliveries, wire, errors)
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

fn shown(runtime: &Runtime, label: &str) -> bool {
    runtime.tree().element_with_key(&Key::from(label)).is_some()
}

fn expected(message: &str) -> SemanticsAnnouncement {
    SemanticsAnnouncement::new(37, message, TextDirection::Ltr)
        .assertiveness(Assertiveness::Assertive)
}

#[test]
fn validation_announces_only_the_first_error_when_supported() {
    let cases = [
        ("", Some("First error message")),
        ("", Some("Second error message")),
    ];
    for support in [false, true] {
        let (mut runtime, form, delivered, wire, errors) = mount(support, false, cases);
        form.reset();
        frame(&mut runtime);
        assert!(!shown(&runtime, "First error message"));
        assert!(!shown(&runtime, "Second error message"));
        assert!(!form.validate());
        frame(&mut runtime);
        assert!(shown(&runtime, "First error message"));
        assert!(shown(&runtime, "Second error message"));
        assert!(errors.borrow().is_empty());
        if support {
            assert_eq!(*delivered.borrow(), [expected("First error message")]);
            assert_eq!(wire.borrow().len(), 1);
        } else {
            assert!(delivered.borrow().is_empty());
            assert!(wire.borrow().is_empty());
        }
    }
}

#[test]
fn granular_validation_assertively_announces_the_actual_invalid_field() {
    let (mut runtime, form, delivered, wire, errors) =
        mount(true, false, [("Valid string", None), ("", Some("error"))]);
    assert!(!shown(&runtime, "error"));
    let invalid = form.validate_granularly();
    frame(&mut runtime);
    assert_eq!(invalid.len(), 1);
    assert!(invalid.contains(&form.fields()[1].id()));
    assert!(shown(&runtime, "error"));
    assert_eq!(*delivered.borrow(), [expected("error")]);
    assert_eq!(wire.borrow().len(), 1);
    assert!(errors.borrow().is_empty());
}

#[test]
fn validation_reports_driver_failure_without_removing_the_error() {
    let (mut runtime, form, delivered, wire, errors) =
        mount(true, true, [("", Some("error")), ("Valid string", None)]);
    assert!(!form.validate());
    frame(&mut runtime);
    assert!(shown(&runtime, "error"));
    assert_eq!(*delivered.borrow(), [expected("error")]);
    assert_eq!(wire.borrow().len(), 1);
    let failures = errors.borrow();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].announcement, expected("error"));
    assert!(failures[0].detail.contains("255"), "{}", failures[0].detail);
    assert_eq!(failures[0].library, "widgets library");
    assert_eq!(failures[0].context, "while sending semantics announcement");
}

#[test]
fn an_unmounted_form_cannot_announce_through_its_former_view() {
    let (mut runtime, form, delivered, wire, errors) =
        mount(true, false, [("", Some("first")), ("", Some("second"))]);
    let field = form
        .register_text("")
        .validator(|_| Some("still invalid".into()));
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, Column::new([SizedBox::shrink()]).into())
        .unwrap();
    frame(&mut runtime);
    assert!(!form.validate());
    assert_eq!(field.error().as_deref(), Some("still invalid"));
    frame(&mut runtime);
    assert!(delivered.borrow().is_empty());
    assert!(wire.borrow().is_empty());
    assert!(errors.borrow().is_empty());
}
