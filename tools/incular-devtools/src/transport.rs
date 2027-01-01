use crate::activity::RequestStatus;
use crate::inspector::{ConnectionState, InspectorModel, Shared};
use futures_util::{SinkExt, StreamExt};
use incular_devtools_protocol::{
    DiscoveryRecord, ErrorCode, Hello, Message, PROTOCOL_VERSION, PeerKind, RequestMethod,
    ResponsePayload, TargetEvent,
};
use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, AtomicUsize, Ordering},
};
use std::thread;
use std::time::{Duration, Instant};

const REQUEST_QUEUE_CAPACITY: usize = 128;
const REQUEST_MESSAGE_LIMIT: usize = 64 * 1024;
const REQUEST_PAYLOAD_BUDGET: usize = 2 * 1024 * 1024;
const INCOMING_TARGET_MESSAGE_LIMIT: usize = 16 * 1024 * 1024;
const MAX_IN_FLIGHT_REQUESTS: usize = 64;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RequestTicket(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClientSendError {
    Full,
    Disconnected,
    Oversized,
    Encoding,
    Exhausted,
}

struct QueuedRequest {
    ticket: RequestTicket,
    body: RequestMethod,
    permit: RequestBytePermit,
}

#[derive(Clone, Copy, Debug)]
enum ClientControl {
    /// Scan for targets again right now.
    Retry,
    /// Connect to one discovered target, optionally ending another window's session.
    Connect { pid: u32, take_over: bool },
}

struct PendingRequest {
    activity_id: u64,
    _ticket: RequestTicket,
    body: RequestMethod,
    sent_at: Instant,
    _permit: Option<RequestBytePermit>,
}

#[derive(serde::Deserialize)]
struct IncomingEnvelope {
    #[serde(rename = "type")]
    kind: String,
    request_id: Option<u64>,
}

struct RequestBytePermit {
    used: Arc<AtomicUsize>,
    bytes: usize,
}

impl RequestBytePermit {
    fn try_acquire(used: &Arc<AtomicUsize>, bytes: usize) -> Option<Self> {
        used.try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
            current
                .checked_add(bytes)
                .filter(|next| *next <= REQUEST_PAYLOAD_BUDGET)
        })
        .ok()?;
        Some(Self {
            used: Arc::clone(used),
            bytes,
        })
    }
}

impl Drop for RequestBytePermit {
    fn drop(&mut self) {
        self.used.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}

#[derive(Default)]
struct ClientWorker {
    join: Mutex<Option<thread::JoinHandle<()>>>,
}

impl Drop for ClientWorker {
    fn drop(&mut self) {
        if let Ok(join) = self.join.get_mut()
            && let Some(join) = join.take()
        {
            let _ = join.join();
        }
    }
}

#[derive(Clone)]
pub(crate) struct ClientBridge {
    requests: tokio::sync::mpsc::Sender<QueuedRequest>,
    controls: tokio::sync::mpsc::Sender<ClientControl>,
    pub(crate) updates: Arc<tokio::sync::Notify>,
    next_ticket: Arc<AtomicU64>,
    model: Shared,
    _worker: Arc<ClientWorker>,
    request_payload_bytes: Arc<AtomicUsize>,
}
impl ClientBridge {
    pub(crate) fn send(&self, request: RequestMethod) -> Result<RequestTicket, ClientSendError> {
        if self
            .model
            .lock()
            .map_or(true, |state| state.connection != ConnectionState::Connected)
        {
            return Err(ClientSendError::Disconnected);
        }
        let mut counter = ByteCounter::default();
        serde_json::to_writer(&mut counter, &request).map_err(|_| ClientSendError::Encoding)?;
        if counter.0 > REQUEST_MESSAGE_LIMIT {
            return Err(ClientSendError::Oversized);
        }
        let permit = RequestBytePermit::try_acquire(&self.request_payload_bytes, counter.0)
            .ok_or(ClientSendError::Full)?;
        let ticket = self
            .next_ticket
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                current.checked_add(1)
            })
            .map(RequestTicket)
            .map_err(|_| ClientSendError::Exhausted)?;
        match self.requests.try_send(QueuedRequest {
            ticket,
            body: request,
            permit,
        }) {
            Ok(()) => Ok(ticket),
            Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => Err(ClientSendError::Full),
            Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => {
                Err(ClientSendError::Disconnected)
            }
        }
    }

    pub(crate) fn send_or_report(&self, request: RequestMethod) {
        match self.send(request) {
            Ok(_) => {}
            // The header already says we are offline; reporting every dropped
            // request would flood the console with the same cause.
            Err(ClientSendError::Disconnected) => {}
            Err(error) => note_request_error(
                &self.model,
                &self.updates,
                format!("request admission failed: {error:?}"),
            ),
        }
    }

    pub(crate) fn retry(&self) {
        self.control(ClientControl::Retry, ConnectionState::Discovering);
    }

    /// Connects to a discovered target; `take_over` ends another window's session.
    pub(crate) fn connect(&self, pid: u32, take_over: bool) {
        self.control(
            ClientControl::Connect { pid, take_over },
            ConnectionState::Connecting,
        );
    }

    fn control(&self, control: ClientControl, immediate: ConnectionState) {
        match self.controls.try_send(control) {
            Ok(()) => set_connection_state(&self.model, &self.updates, immediate, None),
            Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {
                note_request_error(&self.model, &self.updates, "retry already pending".into());
            }
            Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => {
                note_connection_error(
                    &self.model,
                    &self.updates,
                    "DevTools client has stopped".into(),
                );
            }
        }
    }
}

pub(crate) fn start_client(
    record: Option<DiscoveryRecord>,
    target_pid: Option<u32>,
    model: Shared,
) -> ClientBridge {
    let (requests, receiver) = tokio::sync::mpsc::channel(REQUEST_QUEUE_CAPACITY);
    let (controls, control_receiver) = tokio::sync::mpsc::channel(4);
    let updates = Arc::new(tokio::sync::Notify::new());
    if record.is_none() {
        set_connection_state(&model, &updates, ConnectionState::Discovering, None);
    }
    let request_payload_bytes = Arc::new(AtomicUsize::new(0));
    let worker = match thread::Builder::new()
        .name("incular-devtools-ui-client".into())
        .spawn({
            let model = Arc::clone(&model);
            let updates = Arc::clone(&updates);
            move || {
                run_client(
                    record,
                    target_pid,
                    model,
                    receiver,
                    control_receiver,
                    updates,
                )
            }
        }) {
        Ok(join) => Arc::new(ClientWorker {
            join: Mutex::new(Some(join)),
        }),
        Err(error) => {
            note_connection_error(
                &model,
                &updates,
                format!("unable to start DevTools client thread: {error}"),
            );
            Arc::new(ClientWorker::default())
        }
    };
    ClientBridge {
        requests,
        controls,
        updates,
        next_ticket: Arc::new(AtomicU64::new(1)),
        model,
        _worker: worker,
        request_payload_bytes,
    }
}

/// How one connection attempt ended, which decides what the client does next.
enum Outcome {
    /// The UI is gone; stop the worker.
    Stop,
    /// A plain disconnect or failed attempt: reconnect with backoff.
    Retry { reason: String, was_connected: bool },
    /// Busy, taken over or an unusable target: wait for the user to act.
    Blocked,
}

/// Delay before reconnect attempt number `attempt` (0-based): 1, 2, 4, 8, 8 s.
const fn backoff(attempt: u32) -> Duration {
    let exponent = if attempt > 3 { 3 } else { attempt };
    Duration::from_secs(1 << exponent)
}

const SEARCH_INTERVAL: Duration = Duration::from_secs(2);
const MAX_WORK_COUNT_ROWS: usize = 200;
const INSPECTION_PAYLOAD_LIMIT: usize = 8 * 1024 * 1024;

fn scan_into_model(
    model: &Shared,
    updates: &Arc<tokio::sync::Notify>,
) -> crate::session::DiscoveryReport {
    let report = crate::session::scan_sessions();
    if let Ok(mut state) = model.lock() {
        state.targets = report.sessions.clone();
        if state.discovery_warnings != report.warnings {
            for warning in &report.warnings {
                state.push_console("warn", "devtools", format!("discovery: {warning}"));
            }
            state.discovery_warnings = report.warnings.clone();
        }
    }
    notify(model, updates, Change::Content);
    report
}

/// Picks the target to connect to: an explicitly pinned pid wins, then the
/// pid we were last connected to, then the newest live target.
fn choose_target(
    sessions: &[DiscoveryRecord],
    pinned: Option<u32>,
    sticky: Option<u32>,
) -> Option<DiscoveryRecord> {
    if pinned.is_some() {
        return crate::session::select_session(sessions, pinned);
    }
    crate::session::select_session(sessions, sticky)
        .or_else(|| crate::session::select_session(sessions, None))
}

/// Which target to look for and how long to wait before scanning.
struct Search<'a> {
    pinned: &'a mut Option<u32>,
    sticky: Option<u32>,
    attempt: u32,
    wait: Option<Duration>,
}

/// Waits until a target should be connected, honouring user controls.
///
/// `wait` is the delay before the next automatic scan; `None` means the client
/// is blocked (busy or taken over) and only acts on explicit user controls.
async fn acquire_target(
    model: &Shared,
    updates: &Arc<tokio::sync::Notify>,
    controls: &mut tokio::sync::mpsc::Receiver<ClientControl>,
    requests: &mut tokio::sync::mpsc::Receiver<QueuedRequest>,
    search: Search<'_>,
) -> Option<(DiscoveryRecord, bool)> {
    let Search {
        pinned,
        sticky,
        attempt,
        wait,
    } = search;
    let mut deadline = wait.map(|delay| tokio::time::Instant::now() + delay);
    loop {
        if deadline.is_some_and(|at| tokio::time::Instant::now() >= at) {
            let report = scan_into_model(model, updates);
            if let Some(record) = choose_target(&report.sessions, *pinned, sticky) {
                return Some((record, false));
            }
            let delay = if pinned.is_some() {
                backoff(attempt)
            } else {
                SEARCH_INTERVAL
            };
            if let Ok(mut state) = model.lock() {
                match *pinned {
                    Some(pid) => state.transition(
                        ConnectionState::Disconnected,
                        Some(format!("No live DevTools target found for PID {pid}")),
                        Some(delay),
                    ),
                    None => state.transition(ConnectionState::Discovering, None, None),
                }
            }
            notify(model, updates, Change::Content);
            deadline = Some(tokio::time::Instant::now() + delay);
        }
        tokio::select! {
            control = controls.recv() => match control {
                None => return None,
                Some(ClientControl::Retry) => deadline = Some(tokio::time::Instant::now()),
                Some(ClientControl::Connect { pid, take_over }) => {
                    let report = scan_into_model(model, updates);
                    if let Some(record) = report.sessions.iter().find(|r| r.pid == pid).cloned() {
                        *pinned = Some(pid);
                        return Some((record, take_over));
                    }
                    if let Ok(mut state) = model.lock() {
                        state.transition(
                            ConnectionState::Disconnected,
                            Some(format!("Target PID {pid} is no longer running")),
                            None,
                        );
                    }
                    notify(model, updates, Change::Content);
                    deadline = None;
                }
            },
            request = requests.recv() => {
                // Requests made while offline are dropped silently: the state
                // is already shown in the header, so logging each one would
                // only bury the real cause in the console.
                request.as_ref()?;
            }
            () = tokio::time::sleep(Duration::from_secs(1)) => {
                // Redraw once a second so the retry countdown stays current.
                notify(model, updates, Change::Content);
            }
        }
    }
}

fn run_client(
    record: Option<DiscoveryRecord>,
    requested_pid: Option<u32>,
    model: Shared,
    mut requests: tokio::sync::mpsc::Receiver<QueuedRequest>,
    mut controls: tokio::sync::mpsc::Receiver<ClientControl>,
    updates: Arc<tokio::sync::Notify>,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            return note_connection_error(&model, &updates, format!("Tokio runtime: {error}"));
        }
    };
    runtime.block_on(async move {
        let mut pinned = requested_pid;
        let mut sticky = None::<u32>;
        let mut next = record.map(|record| (record, false));
        let mut attempt = 0_u32;
        let mut wait = Some(Duration::ZERO);
        loop {
            let (record, take_over) = match next.take() {
                Some(next) => next,
                None => match acquire_target(
                    &model,
                    &updates,
                    &mut controls,
                    &mut requests,
                    Search {
                        pinned: &mut pinned,
                        sticky,
                        attempt,
                        wait,
                    },
                )
                .await
                {
                    Some(found) => found,
                    None => {
                        set_connection_state(&model, &updates, ConnectionState::Stopping, None);
                        break;
                    }
                },
            };
            if pinned.is_none() {
                sticky = Some(record.pid);
            }
            let outcome = run_connection(record, take_over, &model, &updates, &mut requests).await;
            while requests.try_recv().is_ok() {}
            match outcome {
                Outcome::Stop => {
                    set_connection_state(&model, &updates, ConnectionState::Stopping, None);
                    break;
                }
                Outcome::Retry {
                    reason,
                    was_connected,
                } => {
                    if was_connected {
                        attempt = 0;
                    }
                    let delay = backoff(attempt);
                    attempt = attempt.saturating_add(1);
                    wait = Some(delay);
                    if let Ok(mut state) = model.lock() {
                        state.transition(ConnectionState::Disconnected, Some(reason), Some(delay));
                    }
                    notify(&model, &updates, Change::Content);
                }
                Outcome::Blocked => wait = None,
            }
        }
    });
}

async fn run_connection(
    record: DiscoveryRecord,
    take_over: bool,
    model: &Shared,
    updates: &Arc<tokio::sync::Notify>,
    requests: &mut tokio::sync::mpsc::Receiver<QueuedRequest>,
) -> Outcome {
    if !(incular_devtools_protocol::MIN_SUPPORTED_PROTOCOL_VERSION..=PROTOCOL_VERSION)
        .contains(&record.protocol_version)
    {
        if let Ok(mut state) = model.lock() {
            state.transition(
                ConnectionState::Disconnected,
                Some(format!(
                    "protocol mismatch: target uses {}, this DevTools supports {}..={PROTOCOL_VERSION}; rebuild the DevTools UI",
                    record.protocol_version,
                    incular_devtools_protocol::MIN_SUPPORTED_PROTOCOL_VERSION,
                )),
                None,
            );
        }
        notify(model, updates, Change::Content);
        return Outcome::Blocked;
    }
    if let Ok(mut state) = model.lock() {
        state.connect_pid = Some(record.pid);
        state.connect_app = Some(record.app_name.clone());
        state.target_protocol = Some(record.protocol_version);
        state.details_request = None;
        state.diagnostics.clear();
        state.work_counts.clear();
        state.semantics = Default::default();
        state.layers = Default::default();
    }
    set_connection_state(model, updates, ConnectionState::Connecting, None);
    let websocket_config = tokio_tungstenite::tungstenite::protocol::WebSocketConfig {
        max_message_size: Some(INCOMING_TARGET_MESSAGE_LIMIT),
        max_frame_size: Some(INCOMING_TARGET_MESSAGE_LIMIT),
        ..Default::default()
    };
    let (websocket, _) = match tokio_tungstenite::connect_async_with_config(
        format!("ws://127.0.0.1:{}/", record.port),
        Some(websocket_config),
        false,
    )
    .await
    {
        Ok(connected) => connected,
        Err(error) => return retry_outcome(model, format!("connection failed: {error}")),
    };
    let (mut sink, mut source) = websocket.split();
    set_connection_state(model, updates, ConnectionState::Authenticating, None);
    let hello = Hello {
        protocol_version: PROTOCOL_VERSION,
        devtools_version: incular_devtools_protocol::DEVTOOLS_VERSION.into(),
        kind: PeerKind::Devtools,
        auth_token: record.auth_token,
        take_over,
    };
    let Ok(text) = serde_json::to_string(&hello) else {
        return retry_outcome(model, "handshake encoding failed");
    };
    if sink
        .send(tokio_tungstenite::tungstenite::Message::Text(text))
        .await
        .is_err()
    {
        return retry_outcome(model, "handshake failed");
    }
    let mut session = ProtocolSession::new(model.clone(), updates.clone());
    let mut timeout_tick = tokio::time::interval(Duration::from_secs(1));
    let mut fps_tick = tokio::time::interval(Duration::from_millis(250));
    loop {
        tokio::select! {
            incoming = source.next() => {
                let Some(Ok(message)) = incoming else {
                    report_pending_disconnect(model, updates, &session.pending);
                    return retry_outcome(model, "target disconnected");
                };
                let Ok(text) = message.into_text() else { continue };
                let message = match serde_json::from_str::<Message>(&text) {
                    Ok(message) => message,
                    Err(error) => {
                        let mut context = "target message".to_owned();
                        if let Ok(envelope) = serde_json::from_str::<IncomingEnvelope>(&text)
                            && envelope.kind == "response"
                            && let Some(id) = envelope.request_id
                            && let Some(request) = session.pending.remove(&id)
                        {
                            context = format!("{} response {id}", request_kind(&request.body));
                            finish_activity(model, &request, RequestStatus::Failed, text.len());
                        }
                        note_request_error(model, updates,
                            format!("Could not decode {context} at line {}, column {}", error.line(), error.column()));
                        continue;
                    }
                };
                if let Message::Rejection { code, message } = &message {
                    report_pending_disconnect(model, updates, &session.pending);
                    let was_connected = model.lock().is_ok_and(|state| state.connected);
                    if *code == ErrorCode::SessionBusy {
                        let taken = was_connected || message.contains("took over");
                        if let Ok(mut state) = model.lock() {
                            state.transition(
                                if taken { ConnectionState::TakenOver } else { ConnectionState::Busy },
                                Some(message.clone()),
                                None,
                            );
                        }
                        notify(model, updates, Change::Content);
                        return Outcome::Blocked;
                    }
                    return retry_outcome(
                        model,
                        format!("target rejected connection ({code:?}): {message}"),
                    );
                }
                session.apply(message, text.len(), &mut sink).await;
            }
            request = requests.recv() => {
                let Some(request) = request else { return Outcome::Stop };
                if session.pending.len() >= MAX_IN_FLIGHT_REQUESTS {
                    note_request_error(
                        model,
                        updates,
                        "request rejected: DevTools already has 64 in-flight requests".into(),
                    );
                    continue;
                }
                if send_request(model,
                    &mut sink,
                    &mut session.next,
                    &mut session.pending,
                    request.ticket,
                    request.body,
                    Some(request.permit),
                ).await.is_err() {
                    report_pending_disconnect(model, updates, &session.pending);
                    return retry_outcome(model, "request send failed");
                }
                notify(model, updates, Change::Content);
            }
            _ = fps_tick.tick() => {
                // The header FPS decays as frames age out of the 1 s window even
                // when nothing arrives, so redraw when the reading changes.
                if model.lock().is_ok_and(|mut state| state.live_fps_changed(Instant::now())) {
                    notify(model, updates, Change::Header);
                }
            }
            _ = timeout_tick.tick() => {
                let now = Instant::now();
                let timed_out = session.pending
                    .iter()
                    .filter_map(|(id, request)|
                        (now.duration_since(request.sent_at) >= REQUEST_TIMEOUT).then_some(*id))
                    .collect::<Vec<_>>();
                for id in timed_out {
                    if let Some(request) = session.pending.remove(&id) {
                        finish_activity(model, &request, RequestStatus::TimedOut, 0);
                        let suffix = if request_is_mutation(&request.body) {
                            "; the target may have applied this mutation, so refresh state before retrying"
                        } else {
                            ""
                        };
                        note_request_error(
                            model,
                            updates,
                            format!(
                                "request {id} timed out after {}s{suffix}",
                                REQUEST_TIMEOUT.as_secs()
                            ),
                        );
                    }
                }
                // The Rendering view is live: poll its counters while visible,
                // but never queue a second poll behind an unanswered one.
                let poll_window = model.lock().ok().and_then(|state| {
                    (state.connected && state.poll_rendering && state.supports_inspection())
                        .then_some(state.active_window)
                        .flatten()
                });
                if let Some(window) = poll_window
                    && !session.pending.values().any(|request| {
                        matches!(request.body, RequestMethod::GetRuntimeDiagnostics { .. })
                    })
                {
                    let _ = send_internal_request(
                        model, &mut sink, &mut session.next, &mut session.pending,
                        RequestMethod::GetRuntimeDiagnostics { window },
                    ).await;
                    let _ = send_internal_request(
                        model, &mut sink, &mut session.next, &mut session.pending,
                        RequestMethod::GetWorkCounts { window, limit: 50 },
                    ).await;
                }
            }
        }
    }
}

/// What a model update touched, so the UI redraws only what shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    /// Anything a view may show: tree, details, console, connection, requests.
    Content,
    /// Streamed frame records and deep traces.
    Telemetry,
    /// The header's live FPS reading.
    Header,
}

/// Records `change` in the model's revisions and wakes the UI.
fn notify(model: &Shared, updates: &tokio::sync::Notify, change: Change) {
    if let Ok(mut state) = model.lock() {
        let revisions = &mut state.revisions;
        let counter = match change {
            Change::Content => &mut revisions.content,
            Change::Telemetry => &mut revisions.telemetry,
            Change::Header => &mut revisions.header,
        };
        *counter = counter.wrapping_add(1);
    }
    updates.notify_one();
}

fn retry_outcome(model: &Shared, reason: impl Into<String>) -> Outcome {
    Outcome::Retry {
        reason: reason.into(),
        was_connected: model.lock().is_ok_and(|state| state.connected),
    }
}

/// One connection's protocol state: the shared inspector model, its redraw
/// signal, and the requests sent and still awaiting a response. Applying a
/// target message updates the model and may send follow-up requests.
pub struct ProtocolSession {
    model: Shared,
    updates: Arc<tokio::sync::Notify>,
    next: u64,
    pending: HashMap<u64, PendingRequest>,
}

impl ProtocolSession {
    /// A session with no requests in flight.
    #[must_use]
    pub fn new(model: Arc<crate::inspector::ModelCell>, updates: Arc<tokio::sync::Notify>) -> Self {
        Self {
            model,
            updates,
            next: 1,
            pending: HashMap::new(),
        }
    }

    /// Applies one target message of `response_bytes` encoded bytes,
    /// sending any follow-up requests to `sink`.
    pub async fn apply<S>(&mut self, message: Message, response_bytes: usize, sink: &mut S)
    where
        S: futures_util::Sink<tokio_tungstenite::tungstenite::Message> + Unpin,
    {
        apply_message(
            &self.model,
            &self.updates,
            message,
            response_bytes,
            sink,
            &mut self.next,
            &mut self.pending,
        )
        .await;
    }

    /// Sends a request on the session's own behalf. Returns `false` when it
    /// could not be sent.
    pub async fn request<S>(&mut self, sink: &mut S, body: RequestMethod) -> bool
    where
        S: futures_util::Sink<tokio_tungstenite::tungstenite::Message> + Unpin,
    {
        send_internal_request(&self.model, sink, &mut self.next, &mut self.pending, body)
            .await
            .is_ok()
    }

    /// The id the next request will use.
    #[must_use]
    pub fn next_request_id(&self) -> u64 {
        self.next
    }

    /// How many requests await a response.
    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// The body of a request awaiting a response.
    #[must_use]
    pub fn pending_request(&self, id: u64) -> Option<&RequestMethod> {
        self.pending.get(&id).map(|request| &request.body)
    }
}

async fn apply_message<S>(
    model: &Shared,
    updates: &Arc<tokio::sync::Notify>,
    message: Message,
    response_bytes: usize,
    sink: &mut S,
    next: &mut u64,
    pending: &mut HashMap<u64, PendingRequest>,
) where
    S: futures_util::Sink<tokio_tungstenite::tungstenite::Message> + Unpin,
{
    // Frame records and traces stream at the target's frame rate; only the
    // views that chart them need to redraw for them.
    let telemetry = matches!(
        &message,
        Message::Event(TargetEvent::FrameRecord(_) | TargetEvent::DeepTrace(_))
    );
    let request = match &message {
        Message::Response { request_id: 0, .. } => None,
        Message::Response {
            request_id,
            payload,
        } => match pending.remove(request_id) {
            Some(request) => {
                if !response_matches_request(&request.body, payload) {
                    finish_activity(model, &request, RequestStatus::Failed, response_bytes);
                    note_request_error(
                        model,
                        updates,
                        format!("ignored mismatched response for request id {request_id}"),
                    );
                    return;
                }
                let status =
                    if payload.is_err() || matches!(payload, Ok(ResponsePayload::Error { .. })) {
                        RequestStatus::Failed
                    } else {
                        RequestStatus::Completed
                    };
                finish_activity(model, &request, status, response_bytes);
                Some(request.body)
            }
            None => {
                note_request_error(
                    model,
                    updates,
                    format!("ignored response for unknown request id {request_id}"),
                );
                return;
            }
        },
        _ => None,
    };
    match message {
        Message::Response {
            payload: Ok(ResponsePayload::TargetInfo(info)),
            request_id,
        } => {
            let info = *info;
            if !payload_fits(&info, InspectorModel::MAX_TARGET_INFO_PAYLOAD_BYTES) {
                note_request_error(
                    model,
                    updates,
                    "target info exceeded retained model budget".into(),
                );
                return;
            }
            let (window, load_tree, starting) = if let Ok(mut state) = model.lock() {
                // Requests are ordered within one connection; replies can
                // arrive later. A new connection's id-zero ack resets the
                // cursor before its request IDs start over.
                if request_id != 0 && request_id < state.latest_target_info_response {
                    drop(state);
                    notify(model, updates, Change::Content);
                    return;
                }
                state.latest_target_info_response = request_id;
                let starting = request_id == 0 || state.active_window.is_none();
                if starting {
                    state.transition(ConnectionState::Connected, None, None);
                }
                state.target_protocol = Some(info.protocol_version);
                state.target = format!("pid {} · {}", info.pid, info.platform);
                state.windows = info.windows.clone();
                let live = state
                    .windows
                    .iter()
                    .map(|window| window.id)
                    .collect::<HashSet<_>>();
                state
                    .frame_arrivals
                    .retain(|window, _| live.contains(window));
                state.roots.retain(|window, _| live.contains(window));
                let window = state
                    .active_window
                    .filter(|active| live.contains(active))
                    .or_else(|| state.windows.first().map(|window| window.id));
                let switched = state.switch_window(window);
                if request_id == 0 {
                    state.push_console(
                        "info",
                        "devtools",
                        format!("connected to {} ({})", info.executable, info.platform),
                    );
                }
                state.target_info = Some(info);
                (window, switched || starting, starting)
            } else {
                (None, false, false)
            };
            if request_id == 0 && window.is_none() {
                let _ =
                    send_internal_request(model, sink, next, pending, RequestMethod::GetTargetInfo)
                        .await;
            } else if load_tree && let Some(window) = window {
                let _ = send_internal_request(
                    model,
                    sink,
                    next,
                    pending,
                    RequestMethod::GetWidgetTree { window },
                )
                .await;
                if starting {
                    let _ = send_internal_request(
                        model,
                        sink,
                        next,
                        pending,
                        RequestMethod::ListSignals,
                    )
                    .await;
                    send_request(
                        model,
                        sink,
                        next,
                        pending,
                        RequestTicket(0),
                        RequestMethod::TakeMemorySnapshot {
                            label: "connected".into(),
                        },
                        None,
                    )
                    .await
                    .ok();
                }
            }
            // Explicitly identify the authenticated native developer UI.
            // Older/automation clients never receive local detail events.
            if request_id == 0
                && model
                    .lock()
                    .is_ok_and(|state| state.target_protocol.is_some_and(|v| v >= 6))
            {
                let _ = send_internal_request(
                    model,
                    sink,
                    next,
                    pending,
                    RequestMethod::CallServiceExtension {
                        name: incular_devtools_protocol::http_activity::LOCAL_DIAGNOSTICS.into(),
                        parameters: Default::default(),
                    },
                )
                .await;
            }
        }
        Message::Response {
            payload:
                Ok(ResponsePayload::WidgetTree {
                    deltas,
                    tree_revision,
                }),
            ..
        } => {
            let requested_window = match request.as_ref() {
                Some(RequestMethod::GetWidgetTree { window }) => Some(*window),
                _ => None,
            };
            let selected = if let Ok(mut state) = model.lock() {
                if requested_window.is_some() && requested_window != state.active_window {
                    return;
                }
                state.tree_resync_pending = false;
                if tree_revision < state.tree_revision {
                    None
                } else {
                    let deferred_pick = state.selected.filter(|id| !state.nodes.contains_key(id));
                    state.apply_tree(tree_revision, deltas);
                    if let Some(id) = deferred_pick.filter(|id| state.selected == Some(*id)) {
                        state.select_node(id);
                    }
                    state.selected
                }
            } else {
                None
            };
            if let Some(id) = selected {
                let _ = send_internal_request(
                    model,
                    sink,
                    next,
                    pending,
                    RequestMethod::GetNodeDetails { id },
                )
                .await;
            }
        }
        Message::Response {
            request_id,
            payload: Ok(ResponsePayload::NodeDetails(details)),
        } => {
            if !model.lock().is_ok_and(|state| {
                state.owns_details_request(request_id, details.id)
                    && state.active_window == Some(details.window)
            }) {
                notify(model, updates, Change::Content);
                return;
            }
            if !payload_fits(&details, InspectorModel::MAX_DETAILS_PAYLOAD_BYTES) {
                note_request_error(
                    model,
                    updates,
                    "node details exceeded retained model budget".into(),
                );
                return;
            }
            if let Ok(mut state) = model.lock()
                && state.owns_details_request(request_id, details.id)
                && state.active_window == Some(details.window)
            {
                state.details = Some(*details);
            }
        }
        Message::Response {
            payload: Ok(ResponsePayload::MemorySnapshot(snapshot)),
            ..
        } => {
            if let Ok(mut state) = model.lock() {
                state.push_memory_snapshot(*snapshot);
            }
        }
        Message::Response {
            payload: Ok(ResponsePayload::Signals { signals }),
            ..
        } => {
            if !payload_fits(&signals, InspectorModel::MAX_SIGNALS_PAYLOAD_BYTES) {
                note_request_error(
                    model,
                    updates,
                    "signal list exceeded retained model budget".into(),
                );
                return;
            }
            if let Ok(mut state) = model.lock() {
                state.signals = signals;
            }
        }
        Message::Response {
            payload: Ok(ResponsePayload::SignalSubscribers { subscribers }),
            ..
        } => {
            if !payload_fits(&subscribers, InspectorModel::MAX_SUBSCRIBERS_PAYLOAD_BYTES) {
                note_request_error(
                    model,
                    updates,
                    "signal subscribers exceeded retained model budget".into(),
                );
                return;
            }
            if let Ok(mut state) = model.lock()
                && match request.as_ref() {
                    Some(RequestMethod::GetSignalSubscribers { id }) => {
                        state.selected_signal == Some(*id)
                    }
                    _ => false,
                }
            {
                state.signal_subscribers = subscribers;
            }
        }
        Message::Response {
            payload: Ok(ResponsePayload::Edited),
            ..
        } => {
            if let Some(RequestMethod::EditProperty { id, name, .. }) = request.as_ref()
                && let Ok(mut state) = model.lock()
                && state
                    .property_error
                    .as_ref()
                    .is_some_and(|(error_id, error_name, _)| error_id == id && error_name == name)
            {
                state.property_error = None;
            }
            // A successful edit follows the target's normal Signal::set path;
            // refresh bounded summaries rather than assuming a local value.
            let _ =
                send_internal_request(model, sink, next, pending, RequestMethod::ListSignals).await;
            let selected = model.lock().ok().and_then(|state| state.selected);
            if let Some(id) = selected {
                let _ = send_internal_request(
                    model,
                    sink,
                    next,
                    pending,
                    RequestMethod::GetNodeDetails { id },
                )
                .await;
            }
        }
        Message::Response {
            payload: Ok(ResponsePayload::OverridesReset),
            ..
        } => {
            let selected = model.lock().ok().and_then(|state| state.selected);
            if let Some(id) = selected {
                let _ = send_internal_request(
                    model,
                    sink,
                    next,
                    pending,
                    RequestMethod::GetNodeDetails { id },
                )
                .await;
            }
        }
        Message::Response {
            payload: Ok(ResponsePayload::ProfilerModeSet(mode)),
            ..
        } => {
            if let Ok(mut state) = model.lock() {
                state.profiler_mode = mode;
            }
        }
        Message::Response {
            payload: Ok(ResponsePayload::AnimationSpeedSet(scale)),
            ..
        } => {
            if let Ok(mut state) = model.lock() {
                state.animation_scale = Some(scale);
            }
        }
        Message::Response {
            payload: Ok(ResponsePayload::RecordingStarted),
            ..
        } => {
            if let Ok(mut state) = model.lock() {
                state.recording = true;
                state.frames.clear();
                state.deep_traces.clear();
                state.deep_trace_events = 0;
                state.selected_frame = None;
                state.selected_range = None;
                state.range_anchor = None;
                state.timeline_offset = 0;
            }
        }
        Message::Response {
            payload: Ok(ResponsePayload::RecordingStopped { .. }),
            ..
        } => {
            if let Ok(mut state) = model.lock() {
                state.recording = false;
            }
        }
        Message::Response {
            payload: Ok(ResponsePayload::RuntimeDiagnostics(wire)),
            ..
        } => {
            if let Ok(mut state) = model.lock() {
                state.diagnostics.push(*wire, Instant::now());
            }
        }
        Message::Response {
            payload:
                Ok(ResponsePayload::SemanticsTree {
                    window,
                    nodes,
                    truncated,
                }),
            ..
        } => {
            if !payload_fits(&nodes, INSPECTION_PAYLOAD_LIMIT) {
                note_request_error(
                    model,
                    updates,
                    "semantics tree exceeded retained model budget".into(),
                );
                return;
            }
            if let Ok(mut state) = model.lock()
                && state.active_window == Some(window)
            {
                state.set_semantics(nodes, truncated);
            }
        }
        Message::Response {
            payload:
                Ok(ResponsePayload::LayerTree {
                    window,
                    layers,
                    truncated,
                }),
            ..
        } => {
            if !payload_fits(&layers, INSPECTION_PAYLOAD_LIMIT) {
                note_request_error(
                    model,
                    updates,
                    "layer tree exceeded retained model budget".into(),
                );
                return;
            }
            if let Ok(mut state) = model.lock()
                && state.active_window == Some(window)
            {
                state.set_layers(layers, truncated);
            }
        }
        Message::Response {
            payload:
                Ok(ResponsePayload::WorkCounts {
                    window,
                    mut entries,
                }),
            ..
        } => {
            entries.truncate(MAX_WORK_COUNT_ROWS);
            if let Ok(mut state) = model.lock()
                && state.active_window == Some(window)
            {
                state.work_counts = entries;
            }
        }
        Message::Response {
            request_id,
            payload: Ok(ResponsePayload::Error { code, message }),
        } => {
            record_property_error(model, request.as_ref(), &message);
            let request = request
                .as_ref()
                .map(request_kind)
                .unwrap_or("unknown request");
            note_request_error(
                model,
                updates,
                format!("target rejected {request} request {request_id}: {code:?}: {message}"),
            );
        }
        Message::Event(TargetEvent::FrameRecord(frame)) => {
            let retry_window = if let Ok(mut state) = model.lock() {
                state.note_frame_arrival(frame.window);
                let retry_window =
                    (!state.tree_retry_sent && !state.tree_resync_pending && state.rows.is_empty())
                        .then_some(state.active_window)
                        .flatten();
                if retry_window.is_some() {
                    state.tree_retry_sent = true;
                }
                if state.frames.len() == InspectorModel::FRAME_HISTORY {
                    state.frames.pop_front();
                }
                state.frames.push_back(frame);
                retry_window
            } else {
                None
            };
            if let Some(window) = retry_window {
                let _ = send_internal_request(
                    model,
                    sink,
                    next,
                    pending,
                    RequestMethod::GetWidgetTree { window },
                )
                .await;
            }
        }
        Message::Event(TargetEvent::DeepTrace(trace)) => {
            if let Ok(mut state) = model.lock() {
                state.push_deep_trace(trace);
            }
        }
        Message::Event(TargetEvent::WidgetTreeDeltas {
            window,
            deltas,
            tree_revision,
        }) => {
            let follow_up = if let Ok(mut state) = model.lock()
                && state.active_window == Some(window)
            {
                let live_root = |state: &InspectorModel| {
                    state
                        .roots
                        .get(&window)
                        .is_some_and(|root| state.nodes.contains_key(root))
                };
                let had_root = live_root(&state);
                let refresh = state.apply_streamed_tree(tree_revision, deltas);
                if had_root && !live_root(&state) && !state.tree_resync_pending {
                    // A structural delta can remove the old root but does
                    // not nominate the next root. Ask the target once rather
                    // than selecting an arbitrary inserted node.
                    state.tree_resync_pending = true;
                    Some(RequestMethod::GetWidgetTree { window })
                } else {
                    refresh.map(|id| RequestMethod::GetNodeDetails { id })
                }
            } else {
                None
            };
            if let Some(request) = follow_up {
                let repairing = matches!(request, RequestMethod::GetWidgetTree { .. });
                if send_internal_request(model, sink, next, pending, request)
                    .await
                    .is_err()
                    && repairing
                    && let Ok(mut state) = model.lock()
                    && state.active_window == Some(window)
                {
                    state.tree_resync_pending = false;
                }
            }
        }
        Message::Event(TargetEvent::WidgetSelectedByUser { window, id }) => {
            let inspection = if let Ok(mut state) = model.lock() {
                // A live picker is armed for exactly one window. A late
                // result from another window must not replace that pick.
                if state.select_mode && state.active_window != Some(window) {
                    return;
                }
                state.switch_window(Some(window));
                state.hovered = None;
                state.select_mode = false;
                state.picked_revision = state.picked_revision.saturating_add(1);
                if state.select_node(id) {
                    RequestMethod::GetNodeDetails { id }
                } else {
                    // The picker can report a live target before the UI has
                    // that window's tree or before its next streamed delta.
                    state.selected = Some(id);
                    state.selection_revision = state.selection_revision.saturating_add(1);
                    state.details_request = None;
                    state.details = None;
                    RequestMethod::GetWidgetTree { window }
                }
            } else {
                return;
            };
            let _ = send_internal_request(model, sink, next, pending, inspection).await;
            let _ = send_internal_request(
                model,
                sink,
                next,
                pending,
                // A pick selects; it must not leave an overlay behind. Clear
                // whatever the target kept for the picked widget.
                RequestMethod::HighlightNode { window, id: None },
            )
            .await;
        }
        Message::Event(TargetEvent::Log {
            level,
            target,
            message,
        }) => {
            if let Ok(mut state) = model.lock() {
                state.push_console(level, target, message.clone());
                if message.contains("recording stopped") {
                    state.recording = false;
                    state.error = Some(message);
                }
            }
        }
        Message::Event(TargetEvent::WindowsChanged) => {
            let _ = send_internal_request(model, sink, next, pending, RequestMethod::GetTargetInfo)
                .await;
        }
        Message::Event(TargetEvent::DroppedTelemetry { count }) => {
            let refresh = if let Ok(mut state) = model.lock() {
                state.push_console(
                    "warn",
                    "devtools",
                    format!("target dropped {count} telemetry events"),
                );
                if state.tree_resync_pending {
                    None
                } else {
                    state.tree_resync_pending = state.active_window.is_some();
                    state.active_window
                }
            } else {
                None
            };
            // A dropped frame and a dropped window-close notification are
            // indistinguishable here. Refresh membership as well as the tree.
            let _ = send_internal_request(model, sink, next, pending, RequestMethod::GetTargetInfo)
                .await;
            if let Some(window) = refresh
                && send_internal_request(
                    model,
                    sink,
                    next,
                    pending,
                    RequestMethod::GetWidgetTree { window },
                )
                .await
                .is_err()
                && let Ok(mut state) = model.lock()
            {
                state.tree_resync_pending = false;
            }
        }
        Message::Response {
            payload: Ok(ResponsePayload::ServiceExtension { json }),
            ..
        } if matches!(request.as_ref(), Some(RequestMethod::CallServiceExtension { name, .. })
            if name == incular_devtools_protocol::http_activity::APP_DIAGNOSTICS_CAPTURE) =>
        {
            if json.len() <= 64
                && let Ok(value) = serde_json::from_str::<serde_json::Value>(&json)
                && let Some(enabled) = value.get("enabled").and_then(serde_json::Value::as_bool)
                && let Ok(mut state) = model.lock()
            {
                state.app_capture_enabled = Some(enabled);
                if !enabled {
                    state.http_activity.clear_pending();
                }
            }
        }
        Message::Response {
            payload: Ok(ResponsePayload::ServiceExtension { json }),
            ..
        } if matches!(request.as_ref(), Some(RequestMethod::CallServiceExtension { name, .. })
            if name == incular_devtools_protocol::http_activity::LOCAL_DIAGNOSTICS) =>
        {
            if json == "{\"local\":true}"
                && let Ok(mut state) = model.lock()
            {
                // Requests in flight before the capture-mode change no longer
                // have a completion in this observer.
                state.http_activity.clear_pending();
            }
        }
        Message::Event(TargetEvent::ServiceEvent { kind, json }) => {
            use incular_devtools_protocol::http_activity::{
                HTTP_ACTIVITY_EVENT, LOCAL_HTTP_ACTIVITY_EVENT, LOCAL_TRACING_EVENT, LocalTracing,
                MAX_LOCAL_TRACING_JSON,
            };
            if let Ok(mut state) = model.lock()
                && state.app_capture_enabled != Some(false)
            {
                let accepted = match kind.as_str() {
                    HTTP_ACTIVITY_EVENT => state.http_activity.apply_json(&json),
                    LOCAL_HTTP_ACTIVITY_EVENT => state.http_activity.apply_local_json(&json),
                    LOCAL_TRACING_EVENT if json.len() <= MAX_LOCAL_TRACING_JSON => {
                        if let Ok(trace) = serde_json::from_str::<LocalTracing>(&json)
                            && trace.valid()
                        {
                            // Presentation/resumable console state only; unlike
                            // raw Log messages, app text cannot affect controls.
                            state.push_local_trace(trace);
                            true
                        } else {
                            false
                        }
                    }
                    _ => false,
                };
                if accepted {
                    state.app_capture_enabled = Some(true);
                }
            }
        }
        Message::Event(TargetEvent::InspectModeEnded { window }) => {
            if let Ok(mut state) = model.lock()
                && state.active_window == Some(window)
            {
                state.select_mode = false;
            }
        }
        Message::Response {
            request_id,
            payload: Err(code),
        } => {
            if matches!(request.as_ref(), Some(RequestMethod::CallServiceExtension { name, .. })
                if name == incular_devtools_protocol::http_activity::LOCAL_DIAGNOSTICS)
            {
                // Older protocol-6 targets do not implement this optional
                // extension. The origin-only views remain useful.
                notify(model, updates, Change::Content);
                return;
            }
            if code == ErrorCode::StaleId
                && let Some(RequestMethod::GetWidgetTree { window }) = request.as_ref()
            {
                let active = model.lock().is_ok_and(|mut state| {
                    if state.active_window != Some(*window) {
                        return false;
                    }
                    state.tree_resync_pending = false;
                    true
                });
                if active
                    && !pending
                        .values()
                        .any(|request| matches!(request.body, RequestMethod::GetTargetInfo))
                {
                    let _ = send_internal_request(
                        model,
                        sink,
                        next,
                        pending,
                        RequestMethod::GetTargetInfo,
                    )
                    .await;
                }
                notify(model, updates, Change::Content);
                return;
            }
            if code == ErrorCode::StaleId
                && let Some(RequestMethod::GetNodeDetails { id }) = request.as_ref()
            {
                let obsolete = model.lock().is_ok_and(|mut state| {
                    if !state.owns_details_request(request_id, *id) {
                        return true;
                    }
                    state.remove_subtree(*id);
                    state.rebuild_rows();
                    false
                });
                if obsolete {
                    notify(model, updates, Change::Content);
                    return;
                }
            }
            record_property_error(model, request.as_ref(), &format!("{code:?}"));
            let request = request
                .as_ref()
                .map(request_kind)
                .unwrap_or("unknown request");
            note_request_error(
                model,
                updates,
                format!("target rejected {request} request {request_id}: {code:?}"),
            );
        }
        Message::Rejection { code, message } => note_request_error(
            model,
            updates,
            format!("target rejected connection ({code:?}): {message}"),
        ),
        _ => {}
    }
    notify(
        model,
        updates,
        if telemetry {
            Change::Telemetry
        } else {
            Change::Content
        },
    );
}

fn request_kind(request: &RequestMethod) -> &'static str {
    match request {
        RequestMethod::GetTargetInfo => "GetTargetInfo",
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
        RequestMethod::CallServiceExtension { .. } => "CallServiceExtension",
    }
}

async fn send_internal_request<S>(
    model: &Shared,
    sink: &mut S,
    next: &mut u64,
    pending: &mut HashMap<u64, PendingRequest>,
    body: RequestMethod,
) -> Result<(), ()>
where
    S: futures_util::Sink<tokio_tungstenite::tungstenite::Message> + Unpin,
{
    send_request(model, sink, next, pending, RequestTicket(0), body, None).await
}

async fn send_request<S>(
    model: &Shared,
    sink: &mut S,
    next: &mut u64,
    pending: &mut HashMap<u64, PendingRequest>,
    ticket: RequestTicket,
    body: RequestMethod,
    permit: Option<RequestBytePermit>,
) -> Result<(), ()>
where
    S: futures_util::Sink<tokio_tungstenite::tungstenite::Message> + Unpin,
{
    let request_id = *next;
    *next = next.checked_add(1).ok_or(())?;
    let text = serde_json::to_string(&RequestFrame::Request {
        request_id,
        body: &body,
    })
    .map_err(|_| ())?;
    if text.len() > REQUEST_MESSAGE_LIMIT {
        return Err(());
    }
    if pending.len() >= MAX_IN_FLIGHT_REQUESTS {
        return Err(());
    }
    let activity_id = model
        .lock()
        .map(|mut state| {
            if let RequestMethod::GetNodeDetails { id } = &body
                && state.selected == Some(*id)
            {
                state.details_request = Some((request_id, state.selection_revision, *id));
            }
            state
                .activity
                .begin(request_id, request_kind(&body), text.len())
        })
        .unwrap_or(0);
    pending.insert(
        request_id,
        PendingRequest {
            activity_id,
            _ticket: ticket,
            body,
            sent_at: Instant::now(),
            _permit: permit,
        },
    );
    if sink
        .send(tokio_tungstenite::tungstenite::Message::Text(text))
        .await
        .is_err()
    {
        if let Some(request) = pending.remove(&request_id) {
            finish_activity(model, &request, RequestStatus::Failed, 0);
        }
        return Err(());
    }
    Ok(())
}

pub(crate) fn note_connection_error(
    model: &Shared,
    updates: &Arc<tokio::sync::Notify>,
    message: String,
) {
    if let Ok(mut state) = model.lock() {
        state.transition(ConnectionState::Disconnected, Some(message), None);
    }
    notify(model, updates, Change::Content);
}

/// Counts encoded bytes without keeping them.
#[derive(Default)]
struct ByteCounter(usize);

impl io::Write for ByteCounter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0 += buf.len();
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Accepts bytes until its budget runs out, so size checks never build the encoding.
struct BudgetWriter {
    remaining: usize,
}

impl io::Write for BudgetWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.remaining = self
            .remaining
            .checked_sub(buf.len())
            .ok_or_else(|| io::Error::other("payload over budget"))?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Borrowed mirror of `Message::Request`, so requests encode without cloning the body.
#[derive(serde::Serialize)]
#[serde(rename_all = "snake_case", tag = "type")]
enum RequestFrame<'a> {
    Request {
        request_id: u64,
        body: &'a RequestMethod,
    },
}

fn payload_fits(value: &impl serde::Serialize, limit: usize) -> bool {
    serde_json::to_writer(BudgetWriter { remaining: limit }, value).is_ok()
}

fn response_matches_request(
    request: &RequestMethod,
    payload: &Result<ResponsePayload, incular_devtools_protocol::ErrorCode>,
) -> bool {
    let Ok(payload) = payload else {
        return true;
    };
    if matches!(payload, ResponsePayload::Error { .. }) {
        return true;
    }
    match (request, payload) {
        (RequestMethod::GetTargetInfo, ResponsePayload::TargetInfo(_))
        | (RequestMethod::CallServiceExtension { .. }, ResponsePayload::ServiceExtension { .. })
        | (RequestMethod::GetWidgetTree { .. }, ResponsePayload::WidgetTree { .. })
        | (RequestMethod::GetChildren { .. }, ResponsePayload::Children { .. })
        | (RequestMethod::EditProperty { .. }, ResponsePayload::Edited)
        | (RequestMethod::StartInspectMode { .. }, ResponsePayload::Ok)
        | (RequestMethod::StopInspectMode { .. }, ResponsePayload::Ok)
        | (RequestMethod::HighlightNode { .. }, ResponsePayload::Ok)
        | (RequestMethod::HighlightRect { .. }, ResponsePayload::Ok)
        | (RequestMethod::GetRuntimeDiagnostics { .. }, ResponsePayload::RuntimeDiagnostics(_))
        | (RequestMethod::SetDebugOption { .. }, ResponsePayload::Ok)
        | (RequestMethod::StartRecording, ResponsePayload::RecordingStarted)
        | (RequestMethod::StopRecording, ResponsePayload::RecordingStopped { .. })
        | (RequestMethod::ListSignals, ResponsePayload::Signals { .. })
        | (RequestMethod::EditSignal { .. }, ResponsePayload::Edited)
        | (RequestMethod::ResetOverrides, ResponsePayload::OverridesReset) => true,
        (RequestMethod::GetParentChain { id, .. }, ResponsePayload::ParentChain { path }) => {
            path.last().is_some_and(|selected| selected.node.id == *id)
        }
        (RequestMethod::GetNodeDetails { id }, ResponsePayload::NodeDetails(details)) => {
            details.id == *id
        }
        (
            RequestMethod::TakeMemorySnapshot { label },
            ResponsePayload::MemorySnapshot(snapshot),
        ) => snapshot.label == *label,
        (RequestMethod::GetSignalSubscribers { .. }, ResponsePayload::SignalSubscribers { .. }) => {
            true
        }
        (RequestMethod::ClearCache { which }, ResponsePayload::CacheCleared(report)) => {
            report.which == *which
        }
        (RequestMethod::SetAnimationSpeed { .. }, ResponsePayload::AnimationSpeedSet(_)) => true,
        (
            RequestMethod::GetSemanticsTree { window },
            ResponsePayload::SemanticsTree {
                window: response, ..
            },
        )
        | (
            RequestMethod::GetLayerTree { window },
            ResponsePayload::LayerTree {
                window: response, ..
            },
        )
        | (
            RequestMethod::GetWorkCounts { window, .. },
            ResponsePayload::WorkCounts {
                window: response, ..
            },
        ) => window == response,
        (
            RequestMethod::SetProfilerMode { mode },
            ResponsePayload::ProfilerModeSet(response_mode),
        ) => mode == response_mode,
        _ => false,
    }
}

fn request_is_mutation(request: &RequestMethod) -> bool {
    !matches!(
        request,
        RequestMethod::GetTargetInfo
            | RequestMethod::GetWidgetTree { .. }
            | RequestMethod::GetParentChain { .. }
            | RequestMethod::GetChildren { .. }
            | RequestMethod::GetNodeDetails { .. }
            | RequestMethod::TakeMemorySnapshot { .. }
            | RequestMethod::ListSignals
            | RequestMethod::GetSignalSubscribers { .. }
            | RequestMethod::GetRuntimeDiagnostics { .. }
            | RequestMethod::GetSemanticsTree { .. }
            | RequestMethod::GetLayerTree { .. }
            | RequestMethod::GetWorkCounts { .. }
    )
}

fn report_pending_disconnect(
    model: &Shared,
    updates: &Arc<tokio::sync::Notify>,
    pending: &HashMap<u64, PendingRequest>,
) {
    for request in pending.values() {
        finish_activity(model, request, RequestStatus::Disconnected, 0);
    }
    let mutations = pending
        .values()
        .filter(|request| request_is_mutation(&request.body))
        .count();
    if mutations > 0 {
        note_request_error(
            model,
            updates,
            format!(
                "{mutations} in-flight mutation request(s) lost their response; effects may have occurred and will not be replayed"
            ),
        );
    }
}

fn finish_activity(
    model: &Shared,
    request: &PendingRequest,
    status: RequestStatus,
    response_bytes: usize,
) {
    if let Ok(mut state) = model.lock() {
        state.activity.finish(
            request.activity_id,
            status,
            u64::try_from(request.sent_at.elapsed().as_micros()).unwrap_or(u64::MAX),
            response_bytes,
        );
    }
}

fn set_connection_state(
    model: &Shared,
    updates: &Arc<tokio::sync::Notify>,
    connection: ConnectionState,
    error: Option<String>,
) {
    if let Ok(mut state) = model.lock() {
        state.transition(connection, error, None);
    }
    notify(model, updates, Change::Content);
}

/// Remembers why the target rejected a property edit, to show inline on its row.
fn record_property_error(model: &Shared, request: Option<&RequestMethod>, message: &str) {
    if let Some(RequestMethod::EditProperty { id, name, .. }) = request
        && let Ok(mut state) = model.lock()
    {
        state.property_error = Some((*id, name.clone(), message.to_owned()));
    }
}

pub(crate) fn note_request_error(
    model: &Shared,
    updates: &Arc<tokio::sync::Notify>,
    message: String,
) {
    if let Ok(mut state) = model.lock() {
        state.push_console("error", "devtools", message.clone());
        state.error = Some(message);
    }
    notify(model, updates, Change::Content);
}
