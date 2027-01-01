//! A synthetic app-side request and tracing event over the real local
//! DevTools transport. No remote HTTP server is contacted.
use futures_util::{SinkExt, StreamExt};
use incular_devtools::{
    discovery::list_sessions,
    session::{SessionConfig, generate_token},
    spawn,
};
use incular_devtools_protocol::{
    DEVTOOLS_VERSION, Hello, Message, PROTOCOL_VERSION, PeerKind, RequestMethod, TargetEvent,
    http_activity::{LOCAL_DIAGNOSTICS, LOCAL_HTTP_ACTIVITY_EVENT, LOCAL_TRACING_EVENT},
};
use incular_runtime::http_diagnostics::HttpTrace;
use std::{sync::Arc, time::Duration};
use tokio_tungstenite::tungstenite::Message as Ws;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let name = format!(
        "diagnostics-example-{}",
        generate_token().ok_or("no entropy")?
    );
    // Run after application setup; an app with its own subscriber should
    // compose DiagnosticsTracingLayer instead.
    assert!(incular_devtools::app_diagnostics::install_default_tracing_subscriber());
    let agent = spawn(
        SessionConfig {
            app_name: name.clone(),
        },
        tokio::runtime::Handle::current(),
        Arc::new(|| {}),
    )?;
    let (record, _) = list_sessions()
        .into_iter()
        .find(|(record, _)| record.app_name == name)
        .ok_or("session not found")?;
    let (mut client, _) =
        tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{}", record.port)).await?;
    let hello = Hello {
        protocol_version: PROTOCOL_VERSION,
        devtools_version: DEVTOOLS_VERSION.into(),
        kind: PeerKind::Devtools,
        auth_token: record.auth_token,
        take_over: false,
    };
    client
        .send(Ws::Text(serde_json::to_string(&hello)?))
        .await?;
    let _ = tokio::time::timeout(Duration::from_secs(3), client.next()).await?;
    client
        .send(Ws::Text(serde_json::to_string(&Message::Request {
            request_id: 1,
            body: RequestMethod::CallServiceExtension {
                name: LOCAL_DIAGNOSTICS.into(),
                parameters: Default::default(),
            },
        })?))
        .await?;
    let _ = tokio::time::timeout(Duration::from_secs(3), client.next()).await?;
    let mut request = HttpTrace::begin(
        "GET",
        "https://user:never-record@example.test/private?token=never-record",
        ["Authorization", "Cookie"],
    );
    request.response(200, ["Set-Cookie"]);
    request.received(1024);
    request.finish(true);
    tracing::info!(name: "Request finished", target: "example::diagnostics", secret = "never-record", status = 200, "Request finished; {} bytes", 1024);
    tokio::time::timeout(Duration::from_secs(3), async {
        let mut count = 0;
        while let Some(Ok(Ws::Text(text))) = client.next().await {
            match serde_json::from_str::<Message>(&text) {
                Ok(Message::Event(TargetEvent::ServiceEvent { kind, json }))
                    if kind == LOCAL_HTTP_ACTIVITY_EVENT || kind == LOCAL_TRACING_EVENT =>
                {
                    println!("{json}");
                    count += 1;
                }
                Ok(Message::Event(TargetEvent::Log {
                    target, message, ..
                })) if target == "example::diagnostics" => {
                    println!("{message}");
                    count += 1;
                }
                _ => {}
            }
            if count == 3 {
                break;
            }
        }
    })
    .await?;
    agent.stop();
    Ok(())
}
