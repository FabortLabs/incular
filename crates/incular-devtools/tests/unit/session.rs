use super::*;
use std::{sync::Mutex, time::Duration};

#[tokio::test]
async fn takeover_before_the_first_poll_is_not_discarded() {
    let (_agent, mut state, _completion) = crate::prepare_agent(Arc::new(|| {}));
    let messages = Arc::new(Mutex::new(Vec::new()));
    let sink = futures_util::sink::unfold(messages.clone(), |messages, text: String| {
        messages
            .lock()
            .unwrap()
            .push(serde_json::from_str::<Message>(&text).unwrap());
        std::future::ready(Ok::<_, ()>(messages))
    });
    let source = futures_util::stream::pending::<Result<Option<String>, ()>>();
    let takeover = tokio::sync::Notify::new();
    // A second authenticated client (or page shutdown) may be processed
    // before the first session future has ever been polled.
    takeover.notify_one();
    tokio::time::timeout(
        Duration::from_secs(1),
        run_session(sink, source, &mut state, &takeover),
    )
    .await
    .expect("early takeover must not hang")
    .unwrap();
    let messages = messages.lock().unwrap();
    assert!(matches!(
        messages.as_slice(),
        [
            Message::Response {
                request_id: 0,
                payload: Ok(ResponsePayload::TargetInfo(_))
            },
            Message::Rejection {
                code: ErrorCode::SessionBusy,
                ..
            }
        ]
    ));
}
