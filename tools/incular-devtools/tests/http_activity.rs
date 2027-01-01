use incular_devtools_protocol::{
    Message, TargetEvent,
    http_activity::{HTTP_ACTIVITY_EVENT, HttpActivity, HttpPhase, HttpScope},
};
use incular_devtools_ui::{
    ProtocolSession,
    activity::HttpActivityLog,
    inspector::{InspectorModel, ModelCell},
};
use std::sync::Arc;

fn row(id: u64, phase: HttpPhase) -> HttpActivity {
    HttpActivity {
        id,
        scope: HttpScope::NetworkAttempt,
        method: "GET".into(),
        origin: "https://example.test".into(),
        authorization: true,
        proxy_authorization: false,
        cookie: true,
        set_cookie: true,
        other_headers: 1,
        phase,
        status: (phase != HttpPhase::Pending).then_some(200),
        received_bytes: (phase != HttpPhase::Pending).then_some(1024),
        elapsed_us: (phase != HttpPhase::Pending).then_some(1234),
    }
}

#[test]
fn actual_protocol_session_retains_redacted_http_and_reports_it() {
    let model = Arc::new(ModelCell::new(InspectorModel::default()));
    let updates = Arc::new(tokio::sync::Notify::new());
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(async {
            let mut session = ProtocolSession::new(model.clone(), updates);
            let mut sink = futures_util::sink::drain();
            for phase in [HttpPhase::Pending, HttpPhase::Completed] {
                let json = serde_json::to_string(&row(1, phase)).unwrap();
                session
                    .apply(
                        Message::Event(TargetEvent::ServiceEvent {
                            kind: HTTP_ACTIVITY_EVENT.into(),
                            json,
                        }),
                        128,
                        &mut sink,
                    )
                    .await;
            }
            // A hostile or incorrect target cannot add credentials via an
            // invalid URL to the retained app HTTP report.
            let mut invalid = row(2, HttpPhase::Completed);
            invalid.origin = "https://user:SECRET@example.test/path?token=SECRET".into();
            session
                .apply(
                    Message::Event(TargetEvent::ServiceEvent {
                        kind: HTTP_ACTIVITY_EVENT.into(),
                        json: serde_json::to_string(&invalid).unwrap(),
                    }),
                    128,
                    &mut sink,
                )
                .await;
            session
                .apply(
                    Message::Event(TargetEvent::Log {
                        level: "warn".into(),
                        target: "tests::trace".into(),
                        message: "public request finished · status=403 · authorization=[redacted]"
                            .into(),
                    }),
                    128,
                    &mut sink,
                )
                .await;
            let state = model.lock().unwrap();
            let rows = state.http_activity.entries().collect::<Vec<_>>();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].phase, HttpPhase::Completed);
            let report = state.diagnostic_report();
            assert_eq!(
                report["application_http"][0]["origin"],
                "https://example.test"
            );
            assert!(!report.to_string().contains("SECRET"));
            assert!(report.to_string().contains("authorization=[redacted]"));
        });
}

#[test]
fn bounded_history_handles_missing_start_duplicate_terminal_and_clear() {
    let mut log = HttpActivityLog::default();
    for id in 0..300 {
        assert!(log.apply_json(&serde_json::to_string(&row(id, HttpPhase::Completed)).unwrap()));
    }
    assert_eq!(log.entries().count(), 256);
    assert_eq!(log.entries().next().unwrap().id, 44);
    assert!(!log.apply_json(&serde_json::to_string(&row(299, HttpPhase::Pending)).unwrap()));
    assert!(log.apply_json(&serde_json::to_string(&row(300, HttpPhase::Pending)).unwrap()));
    assert!(!log.apply_json(&" ".repeat(2049)));
    log.clear_completed();
    assert_eq!(log.entries().count(), 1);
    assert_eq!(log.entries().next().unwrap().id, 300);
    log.clear();
    assert_eq!(log.entries().count(), 0);
}

#[test]
fn actual_application_http_view_builds_layout_and_paint() {
    use incular::prelude::*;
    use incular::runtime::Runtime;
    let mut failed = row(2, HttpPhase::Completed);
    failed.status = Some(403);
    let root: Widget = Directionality::new(
        TextDirection::Ltr,
        SingleChildScrollView::new(incular_devtools_ui::views::http_activity_view(
            3,
            vec![
                row(1, HttpPhase::Pending),
                failed,
                row(3, HttpPhase::Cancelled),
            ],
        )),
    )
    .into();
    let mut runtime = Runtime::new(root).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(1100., 800.)))
        .unwrap();
}

#[test]
fn real_target_to_protocol_session_redacts_trace_and_http_and_controls_capture() {
    use futures_util::{SinkExt, StreamExt};
    use incular::core::http_diagnostics::HttpTrace;
    use incular_devtools::{
        discovery::list_sessions,
        session::{SessionConfig, generate_token},
        spawn,
    };
    use incular_devtools_protocol::{
        DEVTOOLS_VERSION, Hello, PROTOCOL_VERSION, PeerKind, RequestMethod,
        http_activity::{APP_DIAGNOSTICS_CAPTURE, LOCAL_DIAGNOSTICS},
    };
    use std::time::Duration;
    use tokio_tungstenite::tungstenite::Message as Ws;
    assert!(incular_devtools::app_diagnostics::install_default_tracing_subscriber());
    let model = Arc::new(ModelCell::new(InspectorModel::default()));
    let updates = Arc::new(tokio::sync::Notify::new());
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let name = format!("ui-http-diag-{}", generate_token().unwrap());
        let target = spawn(SessionConfig { app_name: name.clone() }, tokio::runtime::Handle::current(), Arc::new(|| {})).unwrap();
        let (record, _) = list_sessions().into_iter().find(|(record, _)| record.app_name == name).unwrap();
        let (socket, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{}", record.port)).await.unwrap();
        let (mut sink, mut source) = socket.split();
        let hello = Hello { protocol_version: PROTOCOL_VERSION, devtools_version: DEVTOOLS_VERSION.into(), kind: PeerKind::Devtools, auth_token: record.auth_token, take_over: false };
        sink.send(Ws::Text(serde_json::to_string(&hello).unwrap())).await.unwrap();
        let ack = tokio::time::timeout(Duration::from_secs(3), source.next()).await.unwrap().unwrap().unwrap();
        let Ws::Text(ack) = ack else { panic!("missing hello acknowledgement") };
        let mut session = ProtocolSession::new(model.clone(), updates);
        session.apply(serde_json::from_str(&ack).unwrap(), ack.len(), &mut sink).await;
        // Real UI protocol handler negotiates local details on the hello ack,
        // rather than manually enabling it in the producer.
        tokio::time::timeout(Duration::from_secs(3), async {
            while let Some(Ok(Ws::Text(text))) = source.next().await {
                let response: Message = serde_json::from_str(&text).unwrap();
                let local_ack = matches!(&response, Message::Response {request_id, ..}
                    if matches!(session.pending_request(*request_id),
                        Some(RequestMethod::CallServiceExtension { name, .. }) if name == LOCAL_DIAGNOSTICS));
                session.apply(response, text.len(), &mut sink).await;
                if local_ack { return; }
            }
            panic!("missing default local UI negotiation");
        }).await.unwrap();
        let mut request = HttpTrace::begin("GET", "https://username:TEST_SECRET@example.test/local-api/items?key=TEST_SECRET#TEST_SECRET", ["Authorization", "Cookie"]);
        request.response(403, ["Set-Cookie"]);
        request.received(99);
        request.finish(true);
        tracing::warn!(name: "UI request completed", target: "tests::ui_http", status = 403, token = "TEST_SECRET", "UI accepted {} items", 42);
        tracing::info!(name: "untrusted app text", target: "tests::ui_http", "recording stopped");
        tokio::time::timeout(Duration::from_secs(3), async {
            while let Some(Ok(Ws::Text(text))) = source.next().await {
                assert!(!text.contains("TEST_SECRET"));
                let message: Message = serde_json::from_str(&text).unwrap();
                session.apply(message, text.len(), &mut sink).await;
                let state = model.lock().unwrap();
                let complete = state.http_activity.entries().any(|entry| {
                    if entry.phase != HttpPhase::Completed || entry.status != Some(403) { return false; }
                    let route = state.http_activity.local_route(entry.id).unwrap();
                    assert_eq!(route.path, "/local-api/items");
                    assert_eq!(route.query_names, ["key"]);
                    true
                });
                let report_value = state.diagnostic_report();
                let report = report_value.to_string();
                if complete && report.contains("UI request completed") && report.contains("untrusted app text") {
                    assert!(report_value["application_http"][0].get("route").is_none());
                    assert!(report_value["application_http"][0].get("query_names").is_none());
                    assert!(!report.contains("\"local_message\":"));
                    assert!(report.contains("status=403"));
                    assert!(report.contains("token=[redacted]"));
                    assert!(!report.contains("TEST_SECRET"));
                    assert!(!report.contains("/local-api/items"));
                    assert!(!report.contains("UI accepted 42 items"));
                    let entries = state.filtered_console();
                    assert!(entries.iter().any(|entry| entry.display_message() == "UI accepted 42 items"));
                    assert!(entries.iter().any(|entry| entry.display_message() == "recording stopped"));
                    assert!(state.error.is_none(), "app text must not affect inspector control state");
                    return;
                }
            }
            panic!("missing actual producer events");
        }).await.unwrap();
        // Exercise the same authenticated service request as the Network button,
        // including the real protocol model's response association.
        assert!(session.request(&mut sink, RequestMethod::CallServiceExtension {
            name: APP_DIAGNOSTICS_CAPTURE.into(), parameters: [("enabled".into(), "false".into())].into(),
        }).await);
        tokio::time::timeout(Duration::from_secs(3), async {
            while let Some(Ok(Ws::Text(text))) = source.next().await {
                session.apply(serde_json::from_str(&text).unwrap(), text.len(), &mut sink).await;
                if model.lock().unwrap().app_capture_enabled == Some(false) { return; }
            }
            panic!("missing capture-control response");
        }).await.unwrap();
        assert!(!HttpTrace::begin("GET", "https://disabled.test", []).is_recording());
        target.stop();
    });
}

#[test]
fn local_routes_are_bounded_and_invalid_wire_data_is_rejected() {
    use incular_devtools_protocol::http_activity::{LocalHttpActivity, LocalHttpRoute};
    let mut log = HttpActivityLog::default();
    for id in 0..300 {
        let event = LocalHttpActivity {
            activity: row(id, HttpPhase::Completed),
            route: LocalHttpRoute {
                path: "/items".into(),
                query_names: vec!["page".into()],
            },
        };
        assert!(log.apply_local_json(&serde_json::to_string(&event).unwrap()));
    }
    assert!(log.local_route(0).is_none());
    assert!(log.local_route(299).is_some());
    for route in [
        LocalHttpRoute {
            path: "/path?secret=value".into(),
            query_names: vec![],
        },
        LocalHttpRoute {
            path: "/path".into(),
            query_names: vec!["secret=value".into()],
        },
        LocalHttpRoute {
            path: "/".to_owned() + &"x".repeat(512),
            query_names: vec![],
        },
        LocalHttpRoute {
            path: "/path".into(),
            query_names: vec!["key".into(); 17],
        },
    ] {
        let event = LocalHttpActivity {
            activity: row(300, HttpPhase::Completed),
            route,
        };
        assert!(!log.apply_local_json(&serde_json::to_string(&event).unwrap()));
    }
    assert!(log.local_route(300).is_none());
    log.clear_completed();
    assert!(log.local_route(299).is_none());
}
