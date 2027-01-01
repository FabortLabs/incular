//! WebSocket session: handshake, request routing, telemetry streaming.

use crate::commands;
use futures_util::{FutureExt, SinkExt, StreamExt, stream::FuturesUnordered};
use incular_devtools_protocol::{
    ErrorCode, Hello, Message, PROTOCOL_VERSION, PeerKind, ResponsePayload, TargetEvent,
    TargetInfo, check_hello,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};

const INCOMING_REQUEST_LIMIT: usize = 64 * 1024;
const SEND_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

#[expect(
    clippy::result_large_err,
    reason = "Tungstenite's handshake callback requires an unboxed HTTP error response"
)]
fn accept_native_upgrade(request: &Request, response: Response) -> Result<Response, ErrorResponse> {
    if request.headers().contains_key("origin") {
        let mut rejection = ErrorResponse::new(Some(
            "browser-origin DevTools connections are not supported".into(),
        ));
        *rejection.status_mut() = tokio_tungstenite::tungstenite::http::StatusCode::FORBIDDEN;
        Err(rejection)
    } else {
        Ok(response)
    }
}

/// Configuration used when starting a target-side DevTools session.
pub struct SessionConfig {
    /// Human-readable application name shown in target discovery.
    pub app_name: String,
}

/// Transport state passed from the platform runner to the DevTools accept loop.
pub(crate) struct ServeArgs {
    /// OS-generated session token required during the WebSocket handshake.
    pub token: String,
    /// Bound localhost listener transferred to the async accept loop.
    pub listener: std::net::TcpListener,
    /// Bounded UI command queue populated by connected DevTools clients.
    pub command_sender: std::sync::mpsc::SyncSender<commands::UiCommand>,
    pub command_payload_bytes: Arc<AtomicUsize>,
    pub response_payload_bytes: Arc<AtomicUsize>,
    /// Wakes the native event loop when new DevTools work becomes pending.
    pub command_wake: std::sync::Arc<dyn Fn() + Send + Sync>,
    /// Coalesces native event-loop wakes across queued commands.
    pub wake_pending: std::sync::Arc<AtomicBool>,
    /// Bounded telemetry queue produced by the application runtime.
    pub telemetry_receiver: tokio::sync::mpsc::Receiver<crate::BudgetedTelemetry>,
    /// Number of telemetry messages dropped because the queue was full.
    pub dropped: Arc<AtomicU64>,
    /// Set by the platform runner to stop the accept loop.
    pub shutdown: Arc<AtomicBool>,
    pub shutdown_notify: Arc<tokio::sync::Notify>,
    pub session_cleanup_pending: Arc<AtomicBool>,
    pub stopped: Arc<AtomicBool>,
    pub stopped_notify: Arc<tokio::sync::Notify>,
    pub diagnostics: Arc<crate::app_diagnostics::CaptureControl>,
}

struct SessionState {
    command_sender: std::sync::mpsc::SyncSender<commands::UiCommand>,
    command_payload_bytes: Arc<AtomicUsize>,
    response_payload_bytes: Arc<AtomicUsize>,
    command_wake: std::sync::Arc<dyn Fn() + Send + Sync>,
    wake_pending: std::sync::Arc<AtomicBool>,
    telemetry_receiver: tokio::sync::mpsc::Receiver<crate::BudgetedTelemetry>,
    dropped: Arc<AtomicU64>,
    shutdown: Arc<AtomicBool>,
    shutdown_notify: Arc<tokio::sync::Notify>,
    session_cleanup_pending: Arc<AtomicBool>,
    diagnostics: Arc<crate::app_diagnostics::CaptureControl>,
}

struct StopCompletion {
    stopped: Arc<AtomicBool>,
    notify: Arc<tokio::sync::Notify>,
}

impl Drop for StopCompletion {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        self.notify.notify_waiters();
    }
}

/// Generates a 128-bit hexadecimal session token from the platform OS random
/// source. DevTools is local-only, but the token still protects the session
/// from other local processes that can reach the discovery endpoint.
/// Returns `None` when the platform cannot provide OS-backed entropy.
#[must_use]
pub fn generate_token() -> Option<String> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).ok()?;
    Some(
        bytes
            .iter()
            .flat_map(|byte| {
                let byte = *byte;
                [HEX[(byte >> 4) as usize], HEX[(byte & 0xF) as usize]]
            })
            .map(|nibble| nibble as char)
            .collect(),
    )
}

/// Validates a DevTools hello against the target's session token.
pub fn validate(
    hello: &Hello,
    expected_token: &str,
) -> Result<(), incular_devtools_protocol::ErrorCode> {
    check_hello(hello, PeerKind::Devtools, Some(expected_token))
}

const MAX_PENDING_HANDSHAKES: usize = 8;
const BUSY_MESSAGE: &str = "This application is already being inspected by another DevTools window";
const TAKEN_OVER_MESSAGE: &str = "Another DevTools window took over this session";

type Websocket = tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>;

/// A connection that finished the HTTP upgrade and authenticated Hello.
struct Authenticated {
    websocket: Websocket,
    take_over: bool,
}

type SessionFuture = std::pin::Pin<Box<dyn std::future::Future<Output = SessionState> + Send>>;

/// Accept loop. One DevTools session is active at a time, but new clients are
/// always upgraded and authenticated concurrently so a second window receives
/// an immediate [`ErrorCode::SessionBusy`] rejection (or takes the session over)
/// instead of hanging until a timeout.
pub(crate) async fn serve(args: ServeArgs) {
    let ServeArgs {
        listener,
        token,
        command_sender,
        command_payload_bytes,
        response_payload_bytes,
        command_wake,
        wake_pending,
        telemetry_receiver,
        dropped,
        shutdown,
        shutdown_notify,
        session_cleanup_pending,
        stopped,
        stopped_notify,
        diagnostics,
    } = args;
    let _completion = StopCompletion {
        stopped,
        notify: stopped_notify,
    };
    // Convert the blocking socket now that a Tokio reactor exists.
    if listener.set_nonblocking(true).is_err() {
        return;
    }
    let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
        return;
    };
    let mut idle_state = Some(SessionState {
        command_sender,
        command_payload_bytes,
        response_payload_bytes,
        command_wake,
        wake_pending,
        telemetry_receiver,
        dropped,
        shutdown: shutdown.clone(),
        shutdown_notify: shutdown_notify.clone(),
        session_cleanup_pending,
        diagnostics,
    });
    let takeover = Arc::new(tokio::sync::Notify::new());
    let mut active: Option<SessionFuture> = None;
    let mut handshakes = FuturesUnordered::new();

    loop {
        if shutdown.load(Ordering::Relaxed) {
            break;
        }
        // A finished client frees the state for the next one.
        let active_done = async {
            match active.as_mut() {
                Some(session) => session.await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = shutdown_notify.notified() => break,
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => {
                    if handshakes.len() < MAX_PENDING_HANDSHAKES {
                        let token = token.clone();
                        let notify = shutdown_notify.clone();
                        handshakes.push(async move {
                            authenticate(stream, &token, &notify).await
                        }.boxed());
                    }
                }
                Err(_) => {
                    if shutdown.load(Ordering::Relaxed) {
                        break;
                    }
                    tokio::select! {
                        _ = shutdown_notify.notified() => break,
                        _ = tokio::time::sleep(std::time::Duration::from_millis(100)) => {}
                    }
                }
            },
            state = active_done => {
                active = None;
                idle_state = Some(finish_session(state));
            }
            ready = handshakes.next(), if !handshakes.is_empty() => {
                let Some(Some(mut client)) = ready else { continue };
                if active.is_some() {
                    if client.take_over {
                        takeover.notify_one();
                        // The old session sends its own rejection and ends.
                        if let Some(session) = active.take() {
                            let state = tokio::select! {
                                _ = shutdown_notify.notified() => break,
                                state = session => state,
                            };
                            idle_state = Some(finish_session(state));
                        }
                    } else {
                        let _ = send_message(&mut client.websocket, &Message::Rejection {
                            code: ErrorCode::SessionBusy,
                            message: BUSY_MESSAGE.into(),
                        }).await;
                        let _ = client.websocket.close(None).await;
                        continue;
                    }
                }
                if let Some(state) = idle_state.take() {
                    active = Some(Box::pin(run_session_owned(
                        client.websocket,
                        state,
                        Arc::clone(&takeover),
                    )));
                }
            }
        }
    }
}

/// Signals the application thread that the previous client's retained
/// DevTools state (inspect mode, overlays, subscriptions) must be reset.
fn finish_session(state: SessionState) -> SessionState {
    state.session_cleanup_pending.store(true, Ordering::Release);
    if !state.wake_pending.swap(true, Ordering::AcqRel) {
        (state.command_wake)();
    }
    state
}

async fn run_session_owned(
    websocket: Websocket,
    mut state: SessionState,
    takeover: Arc<tokio::sync::Notify>,
) -> SessionState {
    let _ = run_session(websocket, &mut state, &takeover).await;
    // A disconnected or superseded UI must not leave local-detail capture
    // enabled for the next authenticated (possibly automation) client.
    state.diagnostics.set_local(false);
    state
}

/// Performs the WebSocket upgrade and authenticated Hello exchange. Failures
/// (timeouts, malformed or unauthorized Hellos) are answered where possible and
/// dropped; the caller never sees an unauthenticated connection.
async fn authenticate(
    stream: tokio::net::TcpStream,
    token: &str,
    shutdown_notify: &tokio::sync::Notify,
) -> Option<Authenticated> {
    let websocket_config = tokio_tungstenite::tungstenite::protocol::WebSocketConfig {
        max_message_size: Some(INCOMING_REQUEST_LIMIT),
        max_frame_size: Some(INCOMING_REQUEST_LIMIT),
        ..Default::default()
    };
    // The HTTP upgrade precedes the authenticated Hello. A silent TCP peer
    // must not hold a handshake slot forever or prevent shutdown.
    let upgrade = tokio_tungstenite::accept_hdr_async_with_config(
        stream,
        accept_native_upgrade,
        Some(websocket_config),
    );
    let mut websocket = tokio::select! {
        _ = shutdown_notify.notified() => return None,
        result = tokio::time::timeout(SEND_TIMEOUT, upgrade) => match result {
            Ok(Ok(websocket)) => websocket,
            _ => return None,
        },
    };
    // ---- Handshake (5 s budget) ----
    let first = tokio::select! {
        _ = shutdown_notify.notified() => return None,
        first = tokio::time::timeout(std::time::Duration::from_secs(5), websocket.next()) => {
            match first {
                Ok(Some(Ok(WsMessage::Text(text)))) => text,
                _ => return None,
            }
        }
    };
    let Ok(hello) = serde_json::from_str::<Hello>(&first) else {
        let _ = send_message(
            &mut websocket,
            &Message::Rejection {
                code: ErrorCode::InvalidRequest,
                message: "handshake must be Hello".into(),
            },
        )
        .await;
        return None;
    };
    if let Err(code) = validate(&hello, token) {
        let message = if code == ErrorCode::ProtocolVersionMismatch {
            format!(
                "unsupported protocol version {}; target supports {}..={PROTOCOL_VERSION}",
                hello.protocol_version,
                incular_devtools_protocol::MIN_SUPPORTED_PROTOCOL_VERSION,
            )
        } else {
            "DevTools handshake rejected".into()
        };
        let _ = send_message(&mut websocket, &Message::Rejection { code, message }).await;
        return None;
    }
    Some(Authenticated {
        websocket,
        take_over: hello.take_over,
    })
}

async fn send_message<S>(sink: &mut S, message: &Message) -> Result<(), ()>
where
    S: SinkExt<WsMessage> + std::marker::Unpin,
{
    let text = serde_json::to_string(message).map_err(|_| ())?;
    tokio::time::timeout(SEND_TIMEOUT, sink.send(WsMessage::Text(text)))
        .await
        .map_err(|_| ())?
        .map_err(|_| ())
}

async fn run_session<S>(
    websocket: tokio_tungstenite::WebSocketStream<S>,
    state: &mut SessionState,
    takeover: &tokio::sync::Notify,
) -> Result<(), ()>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let (mut sink, mut source) = websocket.split();
    // A take-over requested before this session started belongs to the
    // previous session; discard any stored permit.
    while takeover.notified().now_or_never().is_some() {}

    // Telemetry is session-scoped. Do not replay frames or deltas from a
    // previous client into a newly authenticated model; the client's first
    // tree request establishes a fresh delta baseline on the UI thread.
    while state.telemetry_receiver.try_recv().is_ok() {}

    // Handshake ack doubles as TargetInfo delivery.
    let info = TargetInfo {
        protocol_version: PROTOCOL_VERSION,
        framework_version: env!("CARGO_PKG_VERSION").to_owned(),
        pid: std::process::id(),
        executable: std::env::current_exe()
            .ok()
            .and_then(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .unwrap_or_default(),
        platform: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        windows: Vec::new(),
    };
    send_message(
        &mut sink,
        &Message::Response {
            request_id: 0,
            payload: Ok(ResponsePayload::TargetInfo(Box::new(info))),
        },
    )
    .await?;

    // ---- Main loop ----
    let mut local_details = false;
    let mut last_dropped = state.dropped.load(Ordering::Relaxed);
    let mut outstanding = std::collections::HashSet::new();
    let mut completions = FuturesUnordered::new();
    loop {
        if state.shutdown.load(Ordering::Relaxed) {
            break;
        }
        tokio::select! {
            _ = state.shutdown_notify.notified() => break,
            _ = takeover.notified() => {
                let _ = send_message(&mut sink, &Message::Rejection {
                    code: ErrorCode::SessionBusy,
                    message: TAKEN_OVER_MESSAGE.into(),
                }).await;
                let _ = sink.close().await;
                break;
            }
            incoming = source.next() => {
                match incoming {
                    Some(Ok(WsMessage::Text(text))) => {
                        match serde_json::from_str::<Message>(&text) {
                            Ok(Message::Request { request_id, body }) => {
                                if request_id == 0 || outstanding.contains(&request_id) {
                                    send_message(&mut sink, &Message::Response {
                                        request_id,
                                        payload: Err(ErrorCode::InvalidRequest),
                                    }).await.ok();
                                    continue;
                                }
                                if outstanding.len() >= 64 {
                                    reject_internal(
                                        &mut sink,
                                        request_id,
                                        &body,
                                        "target already has 64 requests in flight",
                                    )
                                    .await;
                                    continue;
                                }
                                let Some(request_permit) = crate::BytePermit::try_acquire(
                                    &state.command_payload_bytes,
                                    text.len(),
                                    crate::COMMAND_PAYLOAD_BUDGET,
                                ) else {
                                    reject_internal(
                                        &mut sink,
                                        request_id,
                                        &body,
                                        "target request byte budget exceeded",
                                    )
                                    .await;
                                    continue;
                                };
                                // Only the native developer UI negotiates this
                                // extension. Strict and older peers receive no
                                // route or app message, including after takeover.
                                if let incular_devtools_protocol::RequestMethod::CallServiceExtension { name, parameters } = &body
                                    && name == incular_devtools_protocol::http_activity::LOCAL_DIAGNOSTICS
                                {
                                    let payload = if parameters.is_empty() {
                                        local_details = true;
                                        state.diagnostics.set_local(true);
                                        Ok(ResponsePayload::ServiceExtension { json: "{\"local\":true}".into() })
                                    } else {
                                        Err(ErrorCode::InvalidRequest)
                                    };
                                    send_message(&mut sink, &Message::Response { request_id, payload }).await?;
                                    continue;
                                }
                                // This extension controls the transport-side capture,
                                // not retained UI state. The client is authenticated; no
                                // UI command or window wake is needed.
                                if let incular_devtools_protocol::RequestMethod::CallServiceExtension { name, parameters } = &body
                                    && name == incular_devtools_protocol::http_activity::APP_DIAGNOSTICS_CAPTURE
                                {
                                    let enabled = match (parameters.len(), parameters.get("enabled").map(String::as_str)) {
                                        (0, None) => Some(state.diagnostics.enabled()),
                                        (1, Some("true")) => Some(state.diagnostics.set_enabled(true)),
                                        (1, Some("false")) => Some(state.diagnostics.set_enabled(false)),
                                        _ => None,
                                    };
                                    let payload = enabled.map(|enabled| ResponsePayload::ServiceExtension {
                                        json: format!("{{\"enabled\":{enabled}}}"),
                                    }).ok_or(ErrorCode::InvalidRequest);
                                    send_message(&mut sink, &Message::Response { request_id, payload }).await?;
                                    continue;
                                }
                                let kind = request_kind(&body);
                                let (sender, receiver) = tokio::sync::oneshot::channel();
                                let command = commands::UiCommand {
                                    body,
                                    completion: commands::CommandCompletion::new(
                                        sender,
                                        Arc::clone(&state.response_payload_bytes),
                                        request_id,
                                        kind,
                                    ),
                                    _request_permit: request_permit,
                                };
                                match state.command_sender.try_send(command) {
                                    Ok(()) => {}
                                    Err(std::sync::mpsc::TrySendError::Full(command)) => {
                                        reject_internal(
                                            &mut sink,
                                            request_id,
                                            &command.body,
                                            "target command queue is full",
                                        )
                                        .await;
                                        continue;
                                    }
                                    Err(std::sync::mpsc::TrySendError::Disconnected(command)) => {
                                        reject_internal(
                                            &mut sink,
                                            request_id,
                                            &command.body,
                                            "target command loop has stopped",
                                        )
                                        .await;
                                        continue;
                                    }
                                }
                                outstanding.insert(request_id);
                                completions.push(async move {
                                    (request_id, kind, receiver.await)
                                }.boxed());
                                if !state.wake_pending.swap(true, Ordering::AcqRel) {
                                    (state.command_wake)();
                                }
                            }
                            Ok(_) => {}
                            Err(_) => {
                                send_message(&mut sink, &Message::Rejection {
                                    code: ErrorCode::InvalidRequest,
                                    message: "malformed message".into(),
                                }).await.ok();
                            }
                        }
                    }
                    Some(Ok(_)) => {}
                    _ => break,
                }
            }
            completion = completions.next(), if !completions.is_empty() => {
                if let Some((request_id, kind, completion)) = completion {
                    outstanding.remove(&request_id);
                    let payload = match completion {
                        Ok(payload) => payload.result,
                        Err(_) => {
                            let reason = "target stopped before completing this request";
                            eprintln!(
                                "DevTools target failed request {request_id} ({kind}): {reason}"
                            );
                            Err(ErrorCode::InternalError)
                        }
                    };
                    let message = Message::Response {
                        request_id,
                        payload,
                    };
                    send_message(&mut sink, &message).await?;
                }
            }
            event = state.telemetry_receiver.recv() => {
                let Some(event) = event else { break };
                if !local_details && matches!(
                    &event.event,
                    TargetEvent::ServiceEvent { kind, .. }
                        if kind == incular_devtools_protocol::http_activity::LOCAL_HTTP_ACTIVITY_EVENT
                            || kind == incular_devtools_protocol::http_activity::LOCAL_TRACING_EVENT
                ) {
                    continue;
                }
                let dropped_total = state.dropped.load(Ordering::Relaxed);
                if dropped_total > last_dropped {
                    send_message(&mut sink, &Message::Event(TargetEvent::DroppedTelemetry {
                        count: dropped_total - last_dropped,
                    })).await.ok();
                    last_dropped = dropped_total;
                }
                send_message(&mut sink, &Message::Event(event.event)).await?;
            }
        }
    }
    Ok(())
}

async fn reject_internal<S>(
    sink: &mut S,
    request_id: u64,
    request: &incular_devtools_protocol::RequestMethod,
    reason: &str,
) where
    S: SinkExt<WsMessage> + std::marker::Unpin,
{
    let kind = request_kind(request);
    eprintln!("DevTools target rejected request {request_id} ({kind}): {reason}");
    let _ = send_message(
        sink,
        &Message::Response {
            request_id,
            payload: Err(ErrorCode::InternalError),
        },
    )
    .await;
}

fn request_kind(request: &incular_devtools_protocol::RequestMethod) -> &'static str {
    use incular_devtools_protocol::RequestMethod;
    match request {
        RequestMethod::GetTargetInfo => "GetTargetInfo",
        RequestMethod::CallServiceExtension { .. } => "CallServiceExtension",
        RequestMethod::GetWidgetTree { .. } => "GetWidgetTree",
        RequestMethod::GetParentChain { .. } => "GetParentChain",
        RequestMethod::GetChildren { .. } => "GetChildren",
        RequestMethod::GetNodeDetails { .. } => "GetNodeDetails",
        RequestMethod::EditProperty { .. } => "EditProperty",
        RequestMethod::StartInspectMode { .. } => "StartInspectMode",
        RequestMethod::StopInspectMode { .. } => "StopInspectMode",
        RequestMethod::HighlightNode { .. } => "HighlightNode",
        RequestMethod::SetDebugOption { .. } => "SetDebugOption",
        RequestMethod::SetProfilerMode { .. } => "SetProfilerMode",
        RequestMethod::StartRecording => "StartRecording",
        RequestMethod::StopRecording => "StopRecording",
        RequestMethod::TakeMemorySnapshot { .. } => "TakeMemorySnapshot",
        RequestMethod::ListSignals => "ListSignals",
        RequestMethod::GetSignalSubscribers { .. } => "GetSignalSubscribers",
        RequestMethod::EditSignal { .. } => "EditSignal",
        RequestMethod::ResetOverrides => "ResetOverrides",
        RequestMethod::ClearCache { .. } => "ClearCache",
        RequestMethod::SetAnimationSpeed { .. } => "SetAnimationSpeed",
        RequestMethod::GetRuntimeDiagnostics { .. } => "GetRuntimeDiagnostics",
        RequestMethod::GetSemanticsTree { .. } => "GetSemanticsTree",
        RequestMethod::GetLayerTree { .. } => "GetLayerTree",
        RequestMethod::GetWorkCounts { .. } => "GetWorkCounts",
        RequestMethod::HighlightRect { .. } => "HighlightRect",
    }
}
