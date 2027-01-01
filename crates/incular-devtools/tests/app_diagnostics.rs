//! Actual authenticated WebSocket transport receives only redacted HTTP and
//! tracing metadata. Arbitrary clients opt in at their adapter boundary.
use futures_util::{SinkExt, StreamExt};
use incular_devtools::{
    app_diagnostics::automatic_tracing_installed,
    discovery::list_sessions,
    session::{SessionConfig, generate_token},
    spawn,
};
use incular_devtools_protocol::{
    DEVTOOLS_VERSION, Hello, Message, PROTOCOL_VERSION, PeerKind, RequestMethod, ResponsePayload,
    TargetEvent,
    http_activity::{APP_DIAGNOSTICS_CAPTURE, HTTP_ACTIVITY_EVENT, HttpActivity, HttpPhase},
};
use incular_runtime::http_diagnostics::{HttpObserver, HttpTrace};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio_tungstenite::tungstenite::Message as Ws;

const SECRET: &str = "NEVER_CAPTURE_THIS_SECRET_123";

#[tokio::test]
async fn authenticated_transport_captures_redacted_requests_and_tracing() {
    let name = format!("httpdiag-{}", generate_token().unwrap());
    let handle = spawn(
        SessionConfig {
            app_name: name.clone(),
        },
        tokio::runtime::Handle::current(),
        Arc::new(|| {}),
    )
    .unwrap();
    let (record, _) = list_sessions()
        .into_iter()
        .find(|(record, _)| record.app_name == name)
        .unwrap();
    let (mut client, _) =
        tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{}", record.port))
            .await
            .unwrap();
    let hello = Hello {
        protocol_version: PROTOCOL_VERSION,
        devtools_version: DEVTOOLS_VERSION.into(),
        kind: PeerKind::Devtools,
        auth_token: record.auth_token,
        take_over: false,
    };
    client
        .send(Ws::Text(serde_json::to_string(&hello).unwrap()))
        .await
        .unwrap();
    assert!(
        tokio::time::timeout(Duration::from_secs(3), client.next())
            .await
            .unwrap()
            .is_some()
    );
    let mut request = HttpTrace::begin(
        "GET",
        &format!("https://user:{SECRET}@example.test:443/{SECRET}?q={SECRET}#{SECRET}"),
        ["aUtHoRiZaTiOn", "PROXY-AUTHORIZATION", "cOoKiE", SECRET],
    );
    request.response(403, ["sEt-CoOkIe"]);
    request.received(17);
    request.received(19);
    request.finish(true);
    assert!(automatic_tracing_installed());
    struct NeverFormat;
    impl std::fmt::Debug for NeverFormat {
        fn fmt(&self, _: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            panic!("diagnostics must never format arbitrary fields");
        }
    }
    tracing::warn!(name: "public request finished", target: "tests::httpdiag", authorization = SECRET, cookie = SECRET, raw = ?NeverFormat, status = 403, elapsed_ms = 5, success = false, "secret message {SECRET}");

    let (pending, finished, log) = tokio::time::timeout(Duration::from_secs(3), async {
        let (mut pending, mut finished, mut log) = (None, None, None);
        while let Some(Ok(Ws::Text(text))) = client.next().await {
            assert!(!text.contains(SECRET), "secret must never be serialized");
            match serde_json::from_str::<Message>(&text) {
                Ok(Message::Event(TargetEvent::ServiceEvent { kind, json }))
                    if kind == HTTP_ACTIVITY_EVENT =>
                {
                    let event: HttpActivity = serde_json::from_str(&json).unwrap();
                    assert!(event.valid());
                    match event.phase {
                        HttpPhase::Pending => pending = Some(event),
                        HttpPhase::Completed => finished = Some(event),
                        _ => {}
                    }
                }
                Ok(Message::Event(TargetEvent::Log {
                    level,
                    target,
                    message,
                })) if target == "tests::httpdiag" => {
                    assert_eq!(level, "warn");
                    assert!(message.contains("public request finished"));
                    assert!(message.contains("authorization=[redacted]"));
                    assert!(message.contains("status=403"));
                    assert!(message.contains("elapsed_ms=5"));
                    assert!(message.contains("success=false"));
                    log = Some(message);
                }
                _ => {}
            }
            if pending.is_some() && finished.is_some() && log.is_some() {
                break;
            }
        }
        (pending.unwrap(), finished.unwrap(), log.unwrap())
    })
    .await
    .unwrap();
    assert_eq!(pending.id, finished.id);
    assert_eq!(finished.origin, "https://example.test:443");
    assert!(
        finished.authorization
            && finished.proxy_authorization
            && finished.cookie
            && finished.set_cookie
    );
    assert_eq!(finished.other_headers, 1);
    assert_eq!(finished.status, Some(403));
    assert_eq!(finished.received_bytes, Some(36));
    assert!(finished.elapsed_us.is_some() && finished.failed());
    assert!(!log.contains(SECRET));

    // Disable and re-enable with an old in-flight request. Its completion
    // cannot enter a new capture. New requests still work.
    let stale = HttpTrace::begin("POST", "https://stale.test", []);
    for (id, value) in [(71, false), (72, true)] {
        let request = Message::Request {
            request_id: id,
            body: RequestMethod::CallServiceExtension {
                name: APP_DIAGNOSTICS_CAPTURE.into(),
                parameters: [("enabled".into(), value.to_string())].into(),
            },
        };
        client
            .send(Ws::Text(serde_json::to_string(&request).unwrap()))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(3), async {
            while let Some(Ok(Ws::Text(text))) = client.next().await {
                if let Ok(Message::Response {
                    request_id,
                    payload: Ok(ResponsePayload::ServiceExtension { json }),
                }) = serde_json::from_str::<Message>(&text)
                    && request_id == id
                {
                    assert_eq!(
                        serde_json::from_str::<serde_json::Value>(&json).unwrap()["enabled"],
                        value
                    );
                    return;
                }
            }
            panic!("capture control response missing");
        })
        .await
        .unwrap();
        if !value {
            assert!(!HttpTrace::begin("GET", "https://disabled.test", []).is_recording());
        }
    }
    stale.finish(true);
    HttpTrace::begin("HEAD", "https://fresh.test", []).finish(false);
    tokio::time::timeout(Duration::from_secs(3), async {
        while let Some(Ok(Ws::Text(text))) = client.next().await {
            if let Ok(Message::Event(TargetEvent::ServiceEvent { kind, json })) =
                serde_json::from_str::<Message>(&text)
                && kind == HTTP_ACTIVITY_EVENT
            {
                let row: HttpActivity = serde_json::from_str(&json).unwrap();
                assert_ne!(row.origin, "https://disabled.test");
                assert!(!(row.origin == "https://stale.test" && row.phase != HttpPhase::Pending));
                if row.origin == "https://fresh.test" && row.phase == HttpPhase::Failed {
                    return;
                }
            }
        }
        panic!("missing fresh failure");
    })
    .await
    .unwrap();
    handle.stop();
    assert!(!HttpTrace::begin("GET", "https://after-stop.test", []).is_recording());
}

#[test]
fn observer_redacts_malformed_urls_and_never_keeps_raw_headers() {
    let rows = Arc::new(Mutex::new(Vec::new()));
    let stored = rows.clone();
    let _observer =
        HttpObserver::install(move |record| stored.lock().unwrap().push(record)).unwrap();
    for url in [
        format!("https://user:{SECRET}"),
        format!("https://user:{SECRET}\\@example.test"),
        format!("file:///private/{SECRET}"),
        format!("/{SECRET}?secret={SECRET}"),
    ] {
        drop(HttpTrace::begin(SECRET, &url, [SECRET]));
    }
    let rows = rows.lock().unwrap();
    assert_eq!(rows.len(), 8);
    assert!(
        rows.iter()
            .all(|row| row.method == "OTHER" && row.origin.starts_with('<'))
    );
    assert!(!serde_json::to_string(&*rows).unwrap().contains(SECRET));
}

#[test]
fn framework_network_adapters_report_transport_outcomes_without_changing_behavior() {
    use incular_assets::{
        AssetBundle, AssetFetchCallback, AssetFetcher, AssetResponse, NetworkAssetBundle,
    };
    use incular_image::{
        ImageError, NetworkImageHttpClient, NetworkImageRequest, NetworkImageResponse,
    };
    use std::collections::BTreeMap;

    struct Assets;
    impl AssetFetcher for Assets {
        fn fetch(&self, _: &str, done: AssetFetchCallback) {
            done(Ok(AssetResponse::new(200, SECRET.as_bytes())));
        }
        fn fetch_blocking(&self, _: &str) -> Option<Result<AssetResponse, String>> {
            Some(Err(SECRET.into()))
        }
    }
    struct Images;
    impl NetworkImageHttpClient for Images {
        fn get(&self, _: &NetworkImageRequest) -> Result<NetworkImageResponse, ImageError> {
            Ok(NetworkImageResponse::new(
                404,
                None,
                [Ok(SECRET.as_bytes().to_vec())].into_iter(),
            ))
        }
    }
    let rows = Arc::new(Mutex::new(Vec::new()));
    let stored = rows.clone();
    let _observer =
        HttpObserver::install(move |record| stored.lock().unwrap().push(record)).unwrap();
    let bundle = NetworkAssetBundle::new("https://assets.test/", Assets);
    bundle.load_async(
        SECRET,
        Box::new(|response| assert_eq!(response.unwrap().as_ref(), SECRET.as_bytes())),
    );
    assert!(bundle.load(SECRET).is_err());
    assert!(
        NetworkImageRequest::new(format!("https://images.test/{SECRET}?auth={SECRET}"))
            .with_headers(BTreeMap::from([
                ("AUTHORIZATION".into(), SECRET.into()),
                ("Cookie".into(), SECRET.into())
            ]))
            .load(&Images, |_| unreachable!())
            .is_err()
    );
    let rows = rows.lock().unwrap();
    use incular_runtime::http_diagnostics::HttpPhase as Phase;
    let terminal = rows
        .iter()
        .filter(|row| row.phase != Phase::Pending)
        .collect::<Vec<_>>();
    assert_eq!(terminal.len(), 3);
    assert!(
        terminal
            .iter()
            .all(|row| row.scope == incular_runtime::http_diagnostics::HttpScope::AdapterRequest)
    );
    assert_eq!(terminal[0].status, Some(200));
    assert_eq!(terminal[0].received_bytes, Some(SECRET.len() as u64));
    assert_eq!(terminal[1].phase, Phase::Failed);
    assert_eq!(terminal[2].status, Some(404));
    assert_eq!(terminal[2].phase, Phase::Completed);
    assert!(terminal[2].authorization && terminal[2].cookie);
    assert_eq!(terminal[2].received_bytes, Some(SECRET.len() as u64));
    assert!(!serde_json::to_string(&*rows).unwrap().contains(SECRET));
}
