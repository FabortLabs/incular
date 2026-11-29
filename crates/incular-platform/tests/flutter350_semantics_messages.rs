//! Flutter 3.50 accessibility announcement and event delivery.
use std::{
    cell::RefCell,
    future::{Future, ready},
    io,
    rc::Rc,
    task::{Context, Poll, Waker},
};

use incular_config::TextDirection;
use incular_platform::{
    AccessibilityFocus, AccessibilityFocusMessageError, AccessibilityFocusNotice,
    AccessibilityMessenger, Assertiveness, SemanticsAnnouncement, SemanticsEvent,
    SemanticsMessageError, SemanticsService,
    message_codecs::{MessageValue as Msg, StandardMessageCodec},
};

type Calls = Rc<RefCell<Vec<(&'static str, Msg)>>>;

struct Capture(Calls);

impl AccessibilityMessenger for Capture {
    type Error = io::Error;
    fn send_accessibility_message(
        &mut self,
        channel: &'static str,
        bytes: Vec<u8>,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.0.borrow_mut().push((
            channel,
            StandardMessageCodec::decode_message(Some(&bytes)).unwrap(),
        ));
        ready(Ok(()))
    }
}

fn keyed(entries: impl IntoIterator<Item = (&'static str, Msg)>) -> Msg {
    Msg::Map(
        entries
            .into_iter()
            .map(|(k, v)| (Msg::String(k.into()), v))
            .collect(),
    )
}

fn immediate<T>(future: impl Future<Output = T>) -> T {
    let mut future = std::pin::pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(result) => result,
        Poll::Pending => panic!("capture replies immediately"),
    }
}

#[test]
fn only_the_platform_gain_notification_decodes_as_accessibility_focus() {
    let decode = |message| {
        let bytes = StandardMessageCodec::encode_message(&message)
            .unwrap()
            .unwrap();
        AccessibilityFocusNotice::decode(&bytes)
    };
    for node_id in [0, 5, i64::from(i32::MAX) + 1] {
        assert_eq!(
            decode(keyed([
                ("type", Msg::String("didGainFocus".into())),
                ("nodeId", Msg::Int(node_id)),
            ]))
            .unwrap(),
            Some(AccessibilityFocusNotice { node_id }),
        );
    }
    let request = SemanticsEvent::Focus.encode(Some(5)).unwrap();
    assert_eq!(AccessibilityFocusNotice::decode(&request).unwrap(), None);
    assert_eq!(
        decode(keyed([("type", Msg::String("didLoseFocus".into()))])).unwrap(),
        None,
    );
    for bad_id in [Msg::Null, Msg::Float(5.), Msg::String("5".into())] {
        assert!(matches!(
            decode(keyed([
                ("type", Msg::String("didGainFocus".into())),
                ("nodeId", bad_id),
            ])),
            Err(AccessibilityFocusMessageError::InvalidNodeId),
        ));
    }
    assert!(matches!(
        decode(keyed([("type", Msg::String("didGainFocus".into()))])),
        Err(AccessibilityFocusMessageError::InvalidNodeId),
    ));
    assert!(matches!(
        decode(keyed([("type", Msg::Int(5))])),
        Err(AccessibilityFocusMessageError::InvalidMessage),
    ));
    assert!(matches!(
        AccessibilityFocusNotice::decode(&[0xff]),
        Err(AccessibilityFocusMessageError::Codec(_)),
    ));
    assert_eq!(
        decode(keyed([
            ("type", Msg::String("didGainFocus".into())),
            ("nodeId", Msg::Int(5)),
            ("nodeId", Msg::Int(7)),
        ]))
        .unwrap(),
        Some(AccessibilityFocusNotice { node_id: 7 }),
    );
}

#[test]
fn incoming_focus_listeners_see_only_changes_in_their_binding() {
    let binding = AccessibilityFocus::default();
    let independent = AccessibilityFocus::default();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let _sub = binding.add_listener({
        let focus = binding.clone();
        let calls = calls.clone();
        move || calls.borrow_mut().push(focus.node_id().unwrap())
    });
    let receive = |node_id| {
        let data = keyed([
            ("type", Msg::String("didGainFocus".into())),
            ("nodeId", Msg::Int(node_id)),
        ]);
        let bytes = StandardMessageCodec::encode_message(&data)
            .unwrap()
            .unwrap();
        binding.handle_message(&bytes).unwrap()
    };
    assert_eq!(binding.node_id(), None);
    assert!(receive(5));
    assert!(!receive(5));
    assert!(
        !binding
            .handle_message(&SemanticsEvent::Focus.encode(Some(3)).unwrap())
            .unwrap()
    );
    assert!(binding.handle_message(&[0xff]).is_err());
    assert_eq!(binding.node_id(), Some(5));
    assert!(receive(8));
    assert_eq!(*calls.borrow(), [5, 8]);
    assert_eq!(independent.node_id(), None);
}

#[test]
fn announcements_use_view_id_and_flutter_direction_and_priority_ordinals() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let mut service = SemanticsService::new(Capture(calls.clone()));
    immediate(service.send_announcement(SemanticsAnnouncement::new(
        0,
        "announcement 1",
        TextDirection::Ltr,
    )))
    .unwrap();
    immediate(
        service.send_announcement(
            SemanticsAnnouncement::new(0, "announcement 2", TextDirection::Rtl)
                .assertiveness(Assertiveness::Assertive),
        ),
    )
    .unwrap();

    let announce = |message: &str, direction, assertive| {
        let mut data = vec![
            ("viewId", Msg::Int(0)),
            ("message", Msg::String(message.into())),
            ("textDirection", Msg::Int(direction)),
        ];
        if assertive {
            data.push(("assertiveness", Msg::Int(1)));
        }
        (
            "flutter/accessibility",
            keyed([
                ("type", Msg::String("announce".into())),
                ("data", keyed(data)),
            ]),
        )
    };
    assert_eq!(
        *calls.borrow(),
        [
            announce("announcement 1", 1, false),
            announce("announcement 2", 0, true)
        ]
    );
}

#[test]
fn a_nodeless_focus_event_is_exactly_the_type_and_empty_data_map() {
    let bytes = SemanticsEvent::Focus.encode(None).unwrap();
    assert_eq!(
        StandardMessageCodec::decode_message(Some(&bytes)).unwrap(),
        keyed([("type", Msg::String("focus".into())), ("data", keyed([])),]),
    );
}

#[test]
fn node_ids_are_optional_and_detached_nodes_do_not_send_events() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let mut service = SemanticsService::new(Capture(calls.clone()));
    assert!(!immediate(service.send_node_event(None, SemanticsEvent::Focus)).unwrap());
    assert!(calls.borrow().is_empty());
    for (event, name, fields) in [
        (
            SemanticsEvent::Tooltip("tip".into()),
            "tooltip",
            vec![("message", Msg::String("tip".into()))],
        ),
        (SemanticsEvent::Tap, "tap", vec![]),
        (SemanticsEvent::LongPress, "longPress", vec![]),
        (SemanticsEvent::Focus, "focus", vec![]),
    ] {
        assert!(immediate(service.send_node_event(Some(7), event)).unwrap());
        assert_eq!(
            calls.borrow_mut().pop().unwrap(),
            (
                "flutter/accessibility",
                keyed([
                    ("type", Msg::String(name.into())),
                    ("data", keyed(fields)),
                    ("nodeId", Msg::Int(7))
                ])
            )
        );
    }
}

struct Failing;

impl AccessibilityMessenger for Failing {
    type Error = io::Error;
    fn send_accessibility_message(
        &mut self,
        _channel: &'static str,
        _bytes: Vec<u8>,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        let mut first = true;
        std::future::poll_fn(move |cx| {
            if std::mem::take(&mut first) {
                cx.waker().wake_by_ref();
                Poll::Pending
            } else {
                Poll::Ready(Err(io::Error::other("Test exception")))
            }
        })
    }
}

#[test]
fn an_attached_node_reports_its_async_transport_error_once_with_context() {
    let mut service = SemanticsService::new(Failing);
    let reports = Rc::new(RefCell::new(Vec::new()));
    let seen = reports.clone();
    service.set_node_error_reporter(move |report| {
        let SemanticsMessageError::Send(source) = report.error else {
            panic!("the transport failure must keep its original error");
        };
        seen.borrow_mut().push((
            report.node_id,
            report.library,
            report.context,
            source.to_string(),
        ));
    });
    assert!(!immediate(service.send_node_event(None, SemanticsEvent::Focus)).unwrap());
    assert!(reports.borrow().is_empty());
    let mut result = std::pin::pin!(service.send_node_event(
        Some(1),
        SemanticsEvent::Announce(SemanticsAnnouncement::new(0, "hello", TextDirection::Ltr)),
    ));
    let mut cx = Context::from_waker(Waker::noop());
    assert!(result.as_mut().poll(&mut cx).is_pending());
    assert!(reports.borrow().is_empty());
    let Poll::Ready(Err(error)) = result.as_mut().poll(&mut cx) else {
        panic!("missing send error");
    };
    assert_eq!(
        error.to_string(),
        "while sending accessibility event: Test exception"
    );
    assert!(
        matches!(error,SemanticsMessageError::Send(source) if source.to_string()=="Test exception")
    );
    assert_eq!(
        *reports.borrow(),
        [(
            1,
            "semantics library",
            "while sending accessibility event",
            "Test exception".to_owned()
        )]
    );
}
