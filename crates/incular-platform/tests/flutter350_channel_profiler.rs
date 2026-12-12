use std::{
    collections::VecDeque,
    future::{Future, poll_fn},
    pin::pin,
    task::{Context, Poll, Waker},
};

use incular_platform::{
    FlutterJsonMethodChannel, FlutterPlatformMessenger, PlatformChannelProfiler,
    ProfiledFlutterPlatformMessenger,
    message_codecs::{JsonMethodCodec, MethodCall},
};
use serde_json::json;

type Response = Result<Option<Vec<u8>>, &'static str>;

#[derive(Default)]
struct Host {
    responses: VecDeque<Response>,
    requests: Vec<(&'static str, Option<Vec<u8>>)>,
    defer_once: bool,
}

impl FlutterPlatformMessenger for Host {
    type Error = &'static str;

    async fn send_platform_message(
        &mut self,
        channel: &'static str,
        bytes: Option<Vec<u8>>,
    ) -> Response {
        self.requests.push((channel, bytes));
        if self.defer_once {
            self.defer_once = false;
            let mut ready = false;
            poll_fn(|_| {
                if std::mem::replace(&mut ready, true) {
                    Poll::Ready(())
                } else {
                    Poll::Pending
                }
            })
            .await;
        }
        self.responses.pop_front().unwrap_or(Ok(None))
    }
}

fn ready<T>(future: impl Future<Output = T>) -> T {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(result) => result,
        Poll::Pending => panic!("unexpected pending local transport"),
    }
}

#[test]
fn a_disabled_profiler_is_inert_and_enabled_methods_report_only_counts_and_lengths() {
    let profiler = PlatformChannelProfiler::default();
    let answer = JsonMethodCodec::encode_success_envelope(&json!({"accepted":true})).unwrap();
    let mut transport = ProfiledFlutterPlatformMessenger::new(
        Host {
            responses: VecDeque::from([
                Ok(None),
                Ok(Some(answer.clone())),
                Err("host unavailable"),
                Ok(None),
            ]),
            ..Host::default()
        },
        profiler.clone(),
    );
    let channel = FlutterJsonMethodChannel::new("testing/commands");
    assert!(!profiler.enabled());
    assert_eq!(
        ready(transport.send_platform_message("testing/startup", None)),
        Ok(None)
    );
    assert!(profiler.take_profile().channels.is_empty());

    assert!(profiler.set_enabled(true));
    assert!(!profiler.set_enabled(true));
    assert!(profiler.enabled());
    let argument = json!("private fixture contents");
    assert_eq!(
        ready(channel.invoke(&mut transport, "read", argument.clone())).unwrap(),
        json!({"accepted":true})
    );
    assert_eq!(
        ready(transport.send_platform_message("testing/commands", Some(vec![]))),
        Err("host unavailable")
    );
    assert_eq!(
        ready(transport.send_platform_message("testing/empty", None)),
        Ok(None)
    );
    assert!(profiler.set_enabled(false));
    assert!(!profiler.enabled());

    let snapshot = profiler.take_profile();
    assert_eq!(snapshot.channels.len(), 2);
    assert_eq!(snapshot.channels[0].0, "testing/commands");
    let command = snapshot.channels[0].1;
    let input = JsonMethodCodec::encode_method_call(&MethodCall {
        method: "read".to_owned(),
        arguments: argument,
    })
    .unwrap();
    assert_eq!(
        (
            command.requests,
            command.sent_bytes,
            command.replies,
            command.received_bytes,
            command.transport_errors
        ),
        (2, input.len() as u64, 1, answer.len() as u64, 1)
    );
    let empty = snapshot.channels[1].1;
    assert_eq!(
        (
            empty.requests,
            empty.replies,
            empty.sent_bytes,
            empty.received_bytes
        ),
        (1, 1, 0, 0)
    );
    assert!(!format!("{snapshot:?}").contains("private fixture"));
    assert!(profiler.take_profile().channels.is_empty());
    assert_eq!(transport.into_inner().requests[1].1, Some(input));
}

#[test]
fn a_reply_from_a_drained_or_disabled_interval_cannot_change_the_next_interval() {
    for by_disable in [false, true] {
        let profiler = PlatformChannelProfiler::default();
        assert!(profiler.set_enabled(true));
        let mut old = ProfiledFlutterPlatformMessenger::new(
            Host {
                defer_once: true,
                responses: VecDeque::from([Ok(Some(vec![4, 5, 6]))]),
                ..Host::default()
            },
            profiler.clone(),
        );
        let mut current = ProfiledFlutterPlatformMessenger::new(Host::default(), profiler.clone());
        let mut old_reply = pin!(old.send_platform_message("same", Some(vec![1, 2])));
        assert!(
            old_reply
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
        if by_disable {
            assert!(profiler.set_enabled(false));
        }
        let drained = profiler.take_profile();
        assert_eq!(
            (
                drained.channels[0].1.requests,
                drained.channels[0].1.replies
            ),
            (1, 0)
        );
        if by_disable {
            assert!(profiler.set_enabled(true));
        }
        assert_eq!(ready(current.send_platform_message("same", None)), Ok(None));
        assert_eq!(ready(old_reply), Ok(Some(vec![4, 5, 6])));
        let next = profiler.take_profile().channels[0].1;
        assert_eq!(
            (
                next.requests,
                next.replies,
                next.sent_bytes,
                next.received_bytes
            ),
            (1, 1, 0, 0)
        );
    }
}

#[test]
fn distinct_channel_storage_is_bounded_without_dropping_real_messages() {
    const PREFIX: &str = concat!(
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "aaaa",
    );
    let profiler = PlatformChannelProfiler::default();
    let mut transport = ProfiledFlutterPlatformMessenger::new(Host::default(), profiler.clone());
    assert!(profiler.set_enabled(true));
    for size in 1..=PREFIX.len() {
        assert_eq!(
            ready(transport.send_platform_message(&PREFIX[..size], None)),
            Ok(None)
        );
    }
    let snapshot = profiler.take_profile();
    assert_eq!(snapshot.channels.len(), 128);
    assert_eq!(snapshot.untracked_requests, 4);
    assert_eq!(transport.into_inner().requests.len(), PREFIX.len());
}
