use std::{
    cell::RefCell,
    future::Future,
    pin::pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};

use incular_platform::{
    AndroidGestureRejectionError, AndroidGestureRejectionProtocol, FlutterAndroidViewGestures,
    FlutterPlatformMessenger, PlatformViewCommand, PlatformViewId,
    message_codecs::{
        MessageValue, MethodCall, MethodCodecError, PlatformException, StandardMethodCodec,
    },
};

type Call = (&'static str, MethodCall<MessageValue>);
type Calls = Rc<RefCell<Vec<Call>>>;

#[derive(Clone)]
struct Messenger {
    calls: Calls,
    reply: Option<Vec<u8>>,
}

impl FlutterPlatformMessenger for Messenger {
    type Error = &'static str;

    async fn send_platform_message(
        &mut self,
        channel: &'static str,
        payload: Option<Vec<u8>>,
    ) -> Result<Option<Vec<u8>>, Self::Error> {
        let call = StandardMethodCodec::decode_method_call(&payload.expect("binary call")).unwrap();
        self.calls.borrow_mut().push((channel, call));
        Ok(self.reply.clone())
    }
}

fn finish<T>(future: impl Future<Output = T>) -> T {
    match pin!(future)
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(result) => result,
        Poll::Pending => panic!("fixture's messenger completes immediately"),
    }
}

fn rejection(view: i64, gesture: Option<i64>) -> MethodCall<MessageValue> {
    let mut fields = vec![(MessageValue::String("id".into()), MessageValue::Int(view))];
    if let Some(gesture) = gesture {
        fields.push((
            MessageValue::String("gestureId".into()),
            MessageValue::Int(gesture),
        ));
    }
    MethodCall {
        method: "rejectGesture".into(),
        arguments: MessageValue::Map(fields),
    }
}

fn success(calls: &Calls) -> Messenger {
    Messenger {
        calls: calls.clone(),
        reply: Some(StandardMethodCodec::encode_success_envelope(&MessageValue::Null).unwrap()),
    }
}

/// services/platform_views_test.dart:747: Hybrid uses the alternate
/// StandardMethodCodec channel, and an optional value changes only the map.
#[test]
fn hybrid_rejections_use_views_2_with_optional_gesture_identity() {
    let calls = Calls::default();
    let mut host =
        FlutterAndroidViewGestures::new(success(&calls), AndroidGestureRejectionProtocol::Hybrid);
    finish(host.reject_gesture(PlatformViewId(42), None)).unwrap();
    assert_eq!(
        calls.take(),
        [("flutter/platform_views_2", rejection(42, None))]
    );
    assert!(
        finish(
            host.dispatch_rejection(&PlatformViewCommand::RejectGesture {
                id: PlatformViewId(42),
                embedder_id: 999,
            })
        )
        .unwrap()
    );
    assert_eq!(
        calls.take(),
        [("flutter/platform_views_2", rejection(42, Some(999)))]
    );
}

/// services/platform_views_test.dart:779, :806, :832. The Expensive, Texture,
/// and Surface hosts use the same legacy channel format.
#[test]
fn legacy_rejections_omit_absent_gesture_identity() {
    let calls = Calls::default();
    let mut host =
        FlutterAndroidViewGestures::new(success(&calls), AndroidGestureRejectionProtocol::Legacy);
    for id in [43_u64, 44, 45] {
        finish(host.reject_gesture(PlatformViewId(id), None)).unwrap();
        assert_eq!(
            calls.take(),
            [("flutter/platform_views", rejection(id as i64, None))]
        );
    }
    assert!(
        !finish(host.dispatch_rejection(&PlatformViewCommand::Dispose {
            id: PlatformViewId(45),
        }))
        .unwrap()
    );
    assert!(
        !finish(
            host.dispatch_rejection(&PlatformViewCommand::RejectCurrentDarwinGesture {
                id: PlatformViewId(45),
            })
        )
        .unwrap()
    );
    assert!(calls.borrow().is_empty());
}

#[test]
fn rejection_errors_are_not_scattered_to_other_channels() {
    let calls = Calls::default();
    let mut missing = FlutterAndroidViewGestures::new(
        Messenger {
            calls: calls.clone(),
            reply: None,
        },
        AndroidGestureRejectionProtocol::Legacy,
    );
    assert!(matches!(
        finish(missing.reject_gesture(PlatformViewId(7), None)),
        Err(AndroidGestureRejectionError::MissingPlugin(_))
    ));
    assert_eq!(
        calls.take(),
        [("flutter/platform_views", rejection(7, None))]
    );

    let mut bad = FlutterAndroidViewGestures::new(
        Messenger {
            calls: calls.clone(),
            reply: Some(
                StandardMethodCodec::encode_error_envelope(&PlatformException {
                    code: "NOT_FOUND".into(),
                    message: Some("view not found".into()),
                    details: MessageValue::Null,
                    stacktrace: None,
                })
                .unwrap(),
            ),
        },
        AndroidGestureRejectionProtocol::Hybrid,
    );
    assert!(matches!(
        finish(bad.reject_gesture(PlatformViewId(7), Some(8))),
        Err(AndroidGestureRejectionError::Codec(MethodCodecError::Platform(error)))
            if error.code == "NOT_FOUND"
    ));
    assert_eq!(
        calls.take(),
        [("flutter/platform_views_2", rejection(7, Some(8)))]
    );
    assert!(matches!(
        finish(bad.reject_gesture(PlatformViewId(7), Some(u64::MAX))),
        Err(AndroidGestureRejectionError::IdOutOfRange(u64::MAX))
    ));
    assert!(calls.borrow().is_empty());
}
