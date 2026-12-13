use std::{future::ready, pin::pin, task::Poll};

use incular_devtools::{
    preview_execution::{PreviewExecution, PreviewExecutionKind},
    preview_host_control::{PreviewControlError, PreviewHostControl, PreviewInspectorAddressError},
};
use serde_json::json;
use url::Url;

const RESTART: &str = PreviewHostControl::HOT_RESTART;
const INSPECTOR: &str = PreviewHostControl::GET_DEVTOOLS_URI;
const APP: &str = "ws://localhost:1234";

fn url(uri: &str) -> Url {
    Url::parse(uri).unwrap()
}

#[tokio::test]
async fn restart_request_reaches_the_host_and_is_rejected_after_shutdown() {
    let mut execution = PreviewExecution::new();
    let requests = execution.requests();
    let (host, _) = PreviewHostControl::new(requests.clone());
    let expected = json!({"type": "Success"});
    let mut operations = Vec::new();
    {
        let mut next = pin!(execution.perform_next(|kind| {
            operations.push(kind);
            ready(())
        }));
        assert_eq!(futures_util::poll!(next.as_mut()), Poll::Pending);
        assert_eq!(host.call(RESTART).await.unwrap(), expected);
        assert_eq!(futures_util::poll!(next.as_mut()), Poll::Pending);
        assert!(requests.connected());
        next.await.unwrap();
    }
    assert_eq!(operations, [PreviewExecutionKind::HotRestart]);
    assert_eq!(host.call("invalid").await.unwrap_err().code(), -32601);
    assert_eq!(host.call(RESTART).await.unwrap(), expected);
    assert_eq!(
        execution.perform_next(ready).await,
        Some(PreviewExecutionKind::HotRestart)
    );
    requests.stop();
    assert!(matches!(
        host.call(RESTART).await,
        Err(PreviewControlError::HostStopped)
    ));
}

#[tokio::test]
async fn inspector_requests_wait_for_and_share_the_same_published_uri() {
    let execution = PreviewExecution::new();
    let (host, address) = PreviewHostControl::new(execution.requests());
    let clone = host.clone();
    let mut first = pin!(host.call(INSPECTOR));
    let mut second = pin!(clone.call(INSPECTOR));
    assert!(futures_util::poll!(first.as_mut()).is_pending());
    assert!(futures_util::poll!(second.as_mut()).is_pending());
    {
        let mut cancelled = pin!(clone.call(INSPECTOR));
        assert!(futures_util::poll!(cancelled.as_mut()).is_pending());
    }
    address
        .publish(url("http://localhost:8282/devtools"), APP)
        .unwrap();
    let expected = json!({
        "type": "StringResponse",
        "value": "http://localhost:8282/devtools/inspector?embedMode=one&uri=ws%3A%2F%2Flocalhost%3A1234"
    });
    assert_eq!(first.await.unwrap(), expected);
    assert_eq!(second.await.unwrap(), expected);
    assert!(matches!(
        address.publish(url("http://localhost:8283"), APP),
        Err(PreviewInspectorAddressError::AlreadyPublished)
    ));
    drop(address);
    assert_eq!(host.call(INSPECTOR).await.unwrap(), expected);
}

#[tokio::test]
async fn inspector_uri_preserves_existing_options_and_encodes_the_nested_endpoint() {
    let execution = PreviewExecution::new();
    let (host, address) = PreviewHostControl::new(execution.requests());
    assert!(matches!(
        address.publish(url("mailto:someone@example.test"), APP),
        Err(PreviewInspectorAddressError::InvalidServerAddress)
    ));
    assert!(matches!(
        address.publish(url("http://localhost:8282"), "relative-path"),
        Err(PreviewInspectorAddressError::InvalidApplicationAddress)
    ));
    let app = "wss://localhost:1234/preview%20app?workspace=a+b#frame";
    address
        .publish(
            url("https://localhost:8282//tool%20pane/?contrast=high&embedMode=old&uri=old#tab"),
            app,
        )
        .unwrap();
    let response = host.call(INSPECTOR).await.unwrap();
    let address = url(response["value"].as_str().unwrap());
    assert_eq!(address.scheme(), "https");
    assert_eq!(address.path(), "/tool%20pane/inspector");
    assert_eq!(address.fragment(), Some("tab"));
    assert_eq!(
        address.query_pairs().into_owned().collect::<Vec<_>>(),
        [
            ("contrast".into(), "high".into()),
            ("embedMode".into(), "one".into()),
            ("uri".into(), app.into())
        ]
    );
}

#[tokio::test]
async fn stopping_before_publication_does_not_strand_a_waiting_inspector() {
    let execution = PreviewExecution::new();
    let (host, address) = PreviewHostControl::new(execution.requests());
    let mut pending = pin!(host.call(INSPECTOR));
    assert!(futures_util::poll!(pending.as_mut()).is_pending());
    drop(address);
    assert!(matches!(
        pending.await,
        Err(PreviewControlError::HostStopped)
    ));
}
