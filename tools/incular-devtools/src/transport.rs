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
    let mut next_request = 1_u64;
    let mut pending = HashMap::<u64, PendingRequest>::new();
    let mut timeout_tick = tokio::time::interval(Duration::from_secs(1));
    let mut fps_tick = tokio::time::interval(Duration::from_millis(250));
    loop {
        tokio::select! {
            incoming = source.next() => {
                let Some(Ok(message)) = incoming else {
                    report_pending_disconnect(model, updates, &pending);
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
                            && let Some(request) = pending.remove(&id)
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
                    report_pending_disconnect(model, updates, &pending);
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
                apply_message(model, updates, message, text.len(), &mut sink, &mut next_request, &mut pending).await;
            }
            request = requests.recv() => {
                let Some(request) = request else { return Outcome::Stop };
                if pending.len() >= MAX_IN_FLIGHT_REQUESTS {
                    note_request_error(
                        model,
                        updates,
                        "request rejected: DevTools already has 64 in-flight requests".into(),
                    );
                    continue;
                }
                if send_request(model,
                    &mut sink,
                    &mut next_request,
                    &mut pending,
                    request.ticket,
                    request.body,
                    Some(request.permit),
                ).await.is_err() {
                    report_pending_disconnect(model, updates, &pending);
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
                let timed_out = pending
                    .iter()
                    .filter_map(|(id, request)|
                        (now.duration_since(request.sent_at) >= REQUEST_TIMEOUT).then_some(*id))
                    .collect::<Vec<_>>();
                for id in timed_out {
                    if let Some(request) = pending.remove(&id) {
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
                    && !pending.values().any(|request| {
                        matches!(request.body, RequestMethod::GetRuntimeDiagnostics { .. })
                    })
                {
                    let _ = send_internal_request(
                        model, &mut sink, &mut next_request, &mut pending,
                        RequestMethod::GetRuntimeDiagnostics { window },
                    ).await;
                    let _ = send_internal_request(
                        model, &mut sink, &mut next_request, &mut pending,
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

#[cfg(test)]
mod tests {
    use super::*;
    use incular::prelude::{Column, Constraints, Size, Text, TextDirection};
    use incular::runtime::Application;
    use incular_devtools_protocol::{DevWindowId, TreeDelta};

    #[test]
    fn opening_another_window_keeps_the_selection_and_closing_it_switches_cleanly() {
        check_window_membership_refresh(false);
    }

    #[test]
    fn dropped_window_close_recovers_with_live_membership() {
        check_window_membership_refresh(true);
    }

    fn check_window_membership_refresh(dropped: bool) {
        use incular::prelude::{SizedBox, Widget};
        use incular_devtools_protocol::TargetInfo;

        let mut app = Application::new(|_| SizedBox::square(20.).into()).unwrap();
        let primary = app.primary_window();
        let first = DevWindowId::new(
            u64::from(primary.index()) + 1,
            u64::from(primary.generation()),
        );
        app.run_window_frame_at(
            primary,
            Constraints::tight(Size::new(200., 100.)),
            Instant::now(),
        )
        .unwrap();
        let original = app.devtools_widget_tree(first).unwrap();
        let TreeDelta::Snapshot { root, .. } = &original[0] else {
            panic!("first window snapshot");
        };
        let id = root.id;
        let before = app.devtools_node_details(id).unwrap();
        let mut state = InspectorModel::default();
        state.transition(ConnectionState::Connected, None, None);
        state.apply_tree(1, original);
        state.windows = app.devtools_windows();
        state.details = Some(before.clone());
        let selection_revision = state.selection_revision;

        let auxiliary = app
            .open_window(
                incular::platform::WindowOptions::default(),
                Widget::from(SizedBox::square(30.)),
            )
            .unwrap()
            .id();
        let second = DevWindowId::new(
            u64::from(auxiliary.index()) + 1,
            u64::from(auxiliary.generation()),
        );
        app.run_window_frame_at(
            auxiliary,
            Constraints::tight(Size::new(210., 110.)),
            Instant::now(),
        )
        .unwrap();
        let info = |app: &Application| {
            Box::new(TargetInfo {
                protocol_version: PROTOCOL_VERSION,
                framework_version: "test".into(),
                pid: 1,
                executable: "devtools-target".into(),
                platform: "test".into(),
                windows: app.devtools_windows(),
            })
        };
        let opened = info(&app);
        assert!(app.close_window(primary));
        let closed = info(&app);
        let replacement = app.devtools_widget_tree(second).unwrap();

        let model = Arc::new(crate::inspector::ModelCell::new(state));
        let updates = Arc::new(tokio::sync::Notify::new());
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
            let mut sink = futures_util::sink::drain();
            let mut next = 1;
            let mut pending = HashMap::new();
            for (info, change) in [(opened, false), (closed, true)] {
                let request_id = next;
                let lost = change && dropped;
                let event = if lost {
                    TargetEvent::DroppedTelemetry { count: 1 }
                } else {
                    TargetEvent::WindowsChanged
                };
                apply_message(
                    &model, &updates, Message::Event(event),
                    0, &mut sink, &mut next, &mut pending,
                ).await;
                assert!(matches!(pending[&request_id].body, RequestMethod::GetTargetInfo));
                if lost {
                    let stale_request = next - 1;
                    assert_ne!(stale_request, request_id);
                    assert!(matches!(pending[&stale_request].body, RequestMethod::GetWidgetTree { window } if window == first));
                    apply_message(
                        &model, &updates,
                        Message::Response { request_id: stale_request, payload: Err(ErrorCode::StaleId) },
                        0, &mut sink, &mut next, &mut pending,
                    ).await;
                    assert!(model.lock().unwrap().error.is_none());
                    assert_eq!(pending.len(), 1, "stale tree must not duplicate in-flight membership refresh");
                }
                apply_message(
                    &model, &updates,
                    Message::Response { request_id, payload: Ok(ResponsePayload::TargetInfo(info)) },
                    0, &mut sink, &mut next, &mut pending,
                ).await;
                let state = model.lock().unwrap();
                if change {
                    assert_eq!(state.active_window, Some(second));
                    assert_eq!(state.windows.len(), 1);
                    assert!(state.selected.is_none() && state.details.is_none());
                    assert!(state.rows.is_empty());
                    assert_eq!(pending.len(), 1);
                    assert!(matches!(pending[&(next - 1)].body, RequestMethod::GetWidgetTree { window } if window == second));
                } else {
                    assert_eq!(state.active_window, Some(first));
                    assert_eq!(state.windows.len(), 2);
                    assert_eq!(state.selected_node(), Some(id));
                    assert_eq!(state.details, Some(before.clone()));
                    assert_eq!(state.selection_revision, selection_revision);
                    assert!(pending.is_empty(), "opening an unrelated window does not refetch the active tree");
                }
            }
            let request_id = next - 1;
            apply_message(
                &model, &updates,
                Message::Response { request_id, payload: Ok(ResponsePayload::WidgetTree { deltas: replacement, tree_revision: 1 }) },
                0, &mut sink, &mut next, &mut pending,
            ).await;
            let state = model.lock().unwrap();
            assert_eq!(state.active_window, Some(second));
            assert!(!state.rows.is_empty());
            assert_ne!(state.selected_node(), Some(id));
        });
    }

    #[test]
    fn a_delayed_window_list_cannot_restore_a_retired_window() {
        use incular_devtools_protocol::{TargetInfo, WindowSummary};
        let old = DevWindowId::new(2, 10);
        let live = DevWindowId::new(2, 11);
        let info = |window: DevWindowId| {
            Box::new(TargetInfo {
                protocol_version: PROTOCOL_VERSION,
                framework_version: "test".into(),
                pid: 1,
                executable: "devtools-target".into(),
                platform: "test".into(),
                windows: vec![WindowSummary {
                    id: window,
                    title: "Window".into(),
                    logical_size: [200., 120.],
                    scale_factor: 1.,
                }],
            })
        };
        let mut state = InspectorModel::default();
        state.transition(ConnectionState::Connected, None, None);
        state.active_window = Some(old);
        state.windows = info(old).windows;
        let model = Arc::new(crate::inspector::ModelCell::new(state));
        let updates = Arc::new(tokio::sync::Notify::new());
        tokio::runtime::Builder::new_current_thread()
            .build().unwrap().block_on(async {
                let mut sink = futures_util::sink::drain();
                let mut next = 1;
                let mut pending = HashMap::new();
                for _ in 0..2 {
                    apply_message(
                        &model, &updates, Message::Event(TargetEvent::WindowsChanged),
                        0, &mut sink, &mut next, &mut pending,
                    ).await;
                }
                for (request_id, window) in [(2, live), (1, old)] {
                    apply_message(
                        &model, &updates,
                        Message::Response { request_id, payload: Ok(ResponsePayload::TargetInfo(info(window))) },
                        0, &mut sink, &mut next, &mut pending,
                    ).await;
                    let state = model.lock().unwrap();
                    assert_eq!(state.active_window, Some(live));
                    assert_eq!(state.windows[0].id, live);
                }
                assert_eq!(pending.len(), 1);
                assert!(matches!(pending[&3].body, RequestMethod::GetWidgetTree { window } if window == live));

                // Reconnecting starts a new request sequence on the same model.
                pending.clear();
                next = 1;
                let mut hello = info(live);
                hello.windows.clear();
                apply_message(
                    &model, &updates,
                    Message::Response { request_id: 0, payload: Ok(ResponsePayload::TargetInfo(hello)) },
                    0, &mut sink, &mut next, &mut pending,
                ).await;
                assert!(matches!(pending[&1].body, RequestMethod::GetTargetInfo));
                let reconnected = DevWindowId::new(2, 12);
                apply_message(
                    &model, &updates,
                    Message::Response { request_id: 1, payload: Ok(ResponsePayload::TargetInfo(info(reconnected))) },
                    0, &mut sink, &mut next, &mut pending,
                ).await;
                assert_eq!(model.lock().unwrap().active_window, Some(reconnected));
            });
    }

    #[test]
    fn repeated_selected_descriptor_refetches_details_without_changing_selection() {
        use incular::prelude::{Center, SizedBox, Widget};
        let mut app = Application::new(|_| {
            Center::new(Widget::from(SizedBox::square(20.)).with_key("layout-only")).into()
        })
        .unwrap();
        let primary = app.primary_window();
        let window = DevWindowId::new(
            u64::from(primary.index()) + 1,
            u64::from(primary.generation()),
        );
        let snapshot = |app: &mut Application, size| {
            app.run_window_frame_at(primary, Constraints::tight(size), Instant::now())
                .unwrap();
            app.devtools_widget_tree(window).unwrap().pop().unwrap()
        };
        let initial = snapshot(&mut app, Size::new(200., 120.));
        let TreeDelta::Snapshot { root, nodes, .. } = &initial else {
            panic!("snapshot");
        };
        let root = root.as_ref().clone();
        let node = nodes
            .iter()
            .find(|node| {
                node.key
                    .as_deref()
                    .is_some_and(|key| key.contains("layout-only"))
            })
            .unwrap()
            .clone();
        let id = node.id;
        let before = app.devtools_node_details(id).unwrap();
        assert_eq!(snapshot(&mut app, Size::new(280., 140.)), initial);
        let after = app.devtools_node_details(id).unwrap();
        assert_eq!(before.state.world_bounds, Some([90., 50., 20., 20.]));
        assert_eq!(after.state.world_bounds, Some([130., 60., 20., 20.]));

        let mut state = InspectorModel::default();
        state.apply_tree(1, [initial]);
        assert!(state.select_node(id));
        let revision = state.selection_revision;
        state.details = Some(before);
        let model = Arc::new(crate::inspector::ModelCell::new(state));
        let updates = Arc::new(tokio::sync::Notify::new());
        tokio::runtime::Builder::new_current_thread()
            .build().unwrap().block_on(async {
                let mut sink = futures_util::sink::drain();
                let mut next = 1;
                let mut pending = HashMap::new();
                for (node, tree_revision) in [(root, 2), (node, 3)] {
                    apply_message(
                        &model, &updates,
                        Message::Event(TargetEvent::WidgetTreeDeltas {
                            window, deltas: vec![TreeDelta::Update { node: Box::new(node) }], tree_revision,
                        }),
                        0, &mut sink, &mut next, &mut pending,
                    ).await;
                    assert_eq!(pending.len(), usize::from(tree_revision == 3));
                }
                assert!(matches!(pending[&1].body, RequestMethod::GetNodeDetails { id: requested } if requested == id));
                apply_message(
                    &model, &updates,
                    Message::Response { request_id: 1, payload: Ok(ResponsePayload::NodeDetails(Box::new(after.clone()))) },
                    0, &mut sink, &mut next, &mut pending,
                ).await;
                let state = model.lock().unwrap();
                assert_eq!(state.selected_node(), Some(id));
                assert_eq!(state.selection_revision, revision);
                assert_eq!(state.details, Some(after));
                assert_eq!(state.tree_revision, 3);
                assert!(state.rows.iter().any(|row| row.id == id));
            });
    }

    #[test]
    fn streamed_ancestor_replacement_keeps_the_reparented_inspector_selection() {
        use incular::prelude::{
            Align, Alignment, KeyedSubtree, Padding, ValueListenableBuilder, ValueNotifier, Widget,
        };
        use incular::widgets::GlobalKey;
        use incular_devtools_protocol::DevWidgetId;
        let step = ValueNotifier::new(0);
        let mut app = Application::new({
            let step = step.clone();
            let retained = Widget::from(KeyedSubtree::new(
                GlobalKey::new(),
                Column::new([Text::new("Retained descendant").text_direction(TextDirection::Ltr)]),
            ));
            move |_| {
                ValueListenableBuilder::new(step.clone(), {
                    let retained = retained.clone();
                    move |_, step, _| {
                        Column::new([match step {
                            0 => Widget::from(Padding::all(9., retained.clone())),
                            1 => Widget::from(Align::new(Alignment::TOP_LEFT, retained.clone())),
                            _ => Text::new("Replacement")
                                .text_direction(TextDirection::Ltr)
                                .into(),
                        }])
                        .into()
                    }
                })
                .into()
            }
        })
        .unwrap();
        let primary = app.primary_window();
        let window = DevWindowId::new(
            u64::from(primary.index()) + 1,
            u64::from(primary.generation()),
        );
        let constraints = Constraints::tight(Size::new(200., 100.));
        let frame = |app: &mut Application| {
            app.run_window_frame_at(primary, constraints, Instant::now())
                .unwrap();
            app.devtools_widget_tree(window).unwrap().pop().unwrap()
        };
        let flatten = |snapshot: &TreeDelta| {
            let TreeDelta::Snapshot { root, nodes, .. } = snapshot else {
                panic!("widget tree snapshot");
            };
            std::iter::once(root.as_ref())
                .chain(nodes)
                .cloned()
                .map(|node| (node.id, node))
                .collect::<HashMap<_, _>>()
        };
        let delta =
            |before: &HashMap<DevWidgetId, incular_devtools_protocol::WidgetNode>,
             after: &HashMap<DevWidgetId, incular_devtools_protocol::WidgetNode>| {
                let mut deltas: Vec<_> = before
                    .keys()
                    .filter(|id| !after.contains_key(id))
                    .map(|id| TreeDelta::Remove { id: *id })
                    .collect();
                for (id, node) in after {
                    match before.get(id) {
                        None => deltas.push(TreeDelta::Insert {
                            node: Box::new(node.clone()),
                        }),
                        Some(old) if old != node => deltas.push(TreeDelta::Update {
                            node: Box::new(node.clone()),
                        }),
                        Some(_) => {}
                    }
                }
                deltas
            };

        let initial = frame(&mut app);
        let before = flatten(&initial);
        let leaf = before
            .values()
            .find(|node| node.label.as_deref() == Some("Retained descendant"))
            .unwrap()
            .id;
        let old_parent = before
            .values()
            .find(|node| node.type_name == "Padding")
            .unwrap()
            .id;
        let mut state = InspectorModel::default();
        state.apply_tree(1, [initial]);
        assert!(state.select_node(leaf));
        assert!(state.ancestor_path(leaf).contains(&old_parent));
        state.focus_subtree(Some(old_parent));
        let previous_selection_revision = state.selection_revision;
        let initial_details = app.devtools_node_details(leaf).unwrap();
        state.details = Some(initial_details.clone());

        step.set_value(1);
        let moved = flatten(&frame(&mut app));
        assert!(
            moved.contains_key(&leaf),
            "the actual target retained the selected leaf"
        );
        assert!(!moved.contains_key(&old_parent));
        let new_parent = moved
            .values()
            .find(|node| node.type_name == "Align")
            .unwrap()
            .id;
        let fresh_details = app.devtools_node_details(leaf).unwrap();
        assert_ne!(
            fresh_details.state.world_bounds,
            initial_details.state.world_bounds
        );
        let movement = delta(&before, &moved);

        step.set_value(2);
        let removed = flatten(&frame(&mut app));
        assert!(!removed.contains_key(&leaf));
        let removal = delta(&moved, &removed);
        let model = Arc::new(crate::inspector::ModelCell::new(state));
        let updates = Arc::new(tokio::sync::Notify::new());
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
            let mut sink = futures_util::sink::drain();
            let mut next = 1;
            let mut pending = HashMap::new();
            let old_request = next;
            send_internal_request(
                &model, &mut sink, &mut next, &mut pending, RequestMethod::GetNodeDetails { id: leaf },
            ).await.unwrap();
            apply_message(
                &model, &updates,
                Message::Event(TargetEvent::WidgetTreeDeltas { window, deltas: movement, tree_revision: 2 }),
                0, &mut sink, &mut next, &mut pending,
            ).await;
            {
                let state = model.lock().unwrap();
                assert_eq!(state.selected_node(), Some(leaf));
                assert_eq!(state.details, Some(initial_details.clone()));
                let path = state.ancestor_path(leaf);
                assert!(path.contains(&new_parent) && !path.contains(&old_parent));
                assert!(state.is_expanded(new_parent));
                assert!(state.selection_revision > previous_selection_revision);
                assert_eq!(state.focused_root, None);
            }
            let live = next - 1;
            assert_ne!(live, old_request);
            assert!(matches!(pending[&live].body, RequestMethod::GetNodeDetails { id } if id == leaf));
            for (request_id, detail) in [(live, fresh_details.clone()), (old_request, initial_details)] {
                apply_message(
                    &model, &updates,
                    Message::Response { request_id, payload: Ok(ResponsePayload::NodeDetails(Box::new(detail))) },
                    0, &mut sink, &mut next, &mut pending,
                ).await;
            }
            assert_eq!(model.lock().unwrap().details, Some(fresh_details));
            apply_message(
                &model, &updates,
                Message::Event(TargetEvent::WidgetTreeDeltas { window, deltas: removal, tree_revision: 3 }),
                0, &mut sink, &mut next, &mut pending,
            ).await;
            let state = model.lock().unwrap();
            assert_eq!(state.selected_node(), None);
            assert!(state.details.is_none());
        });
    }

    #[test]
    fn late_picker_events_from_the_old_window_do_not_interrupt_a_new_pick() {
        use incular_devtools_protocol::DevWidgetId;
        let first = DevWindowId::new(1, 0);
        let second = DevWindowId::new(2, 0);
        let mut state = InspectorModel::default();
        state.activate_window(first);
        state.begin_pick();
        state.choose_window(second);
        state.begin_pick();
        let model = Arc::new(crate::inspector::ModelCell::new(state));
        let updates = Arc::new(tokio::sync::Notify::new());

        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(async {
                let mut sink = futures_util::sink::drain();
                let mut next = 1;
                let mut pending = HashMap::new();
                for old_event in [
                    TargetEvent::InspectModeEnded { window: first },
                    TargetEvent::WidgetSelectedByUser {
                        window: first,
                        id: DevWidgetId::new(1, 0),
                    },
                ] {
                    apply_message(
                        &model,
                        &updates,
                        Message::Event(old_event),
                        0,
                        &mut sink,
                        &mut next,
                        &mut pending,
                    )
                    .await;
                    let state = model.lock().unwrap();
                    assert_eq!(state.active_window, Some(second));
                    assert!(
                        state.select_mode_active(),
                        "the new window still owns the picker"
                    );
                    assert_eq!(state.selected_node(), None);
                    assert!(pending.is_empty());
                }

                apply_message(
                    &model,
                    &updates,
                    Message::Event(TargetEvent::InspectModeEnded { window: second }),
                    0,
                    &mut sink,
                    &mut next,
                    &mut pending,
                )
                .await;
                assert!(!model.lock().unwrap().select_mode_active());
            });
    }

    #[test]
    fn choosing_another_window_stops_the_previous_picker_first() {
        let first = DevWindowId::new(1, 0);
        let second = DevWindowId::new(2, 0);
        let mut state = InspectorModel::default();
        state.activate_window(first);
        assert!(matches!(state.begin_pick().as_slice(),
            [RequestMethod::StartInspectMode { window }] if *window == first));
        assert!(state.select_mode_active());
        assert!(matches!(state.choose_window(second).as_slice(),
            [RequestMethod::StopInspectMode { window: old }, RequestMethod::GetWidgetTree { window: new }]
                if *old == first && *new == second));
        assert_eq!(state.active_window, Some(second));
        assert!(!state.select_mode_active());
        assert!(state.choose_window(second).is_empty());
    }

    #[test]
    fn a_pick_in_an_unloaded_window_replaces_the_tree_before_loading_details() {
        use incular::prelude::{Center, Widget, WindowOptions};
        let scene = |name| {
            Widget::from(Center::new(
                Text::new(name).text_direction(TextDirection::Ltr),
            ))
        };
        let mut app = Application::new(move |_| scene("First window")).unwrap();
        let first = app.primary_window();
        let second = app
            .open_window(WindowOptions::default(), scene("Second window"))
            .unwrap()
            .id();
        let mut capture = |window, name| {
            app.run_window_frame_at(
                window,
                Constraints::tight(Size::new(200., 100.)),
                Instant::now(),
            )
            .unwrap();
            let window = DevWindowId::new(
                u64::from(window.index()) + 1,
                u64::from(window.generation()),
            );
            let snapshot = app.devtools_widget_tree(window).unwrap().pop().unwrap();
            let TreeDelta::Snapshot { root, nodes, .. } = &snapshot else {
                panic!("expected the live window snapshot");
            };
            let leaf = std::iter::once(root.as_ref())
                .chain(nodes)
                .find(|node| node.label.as_deref() == Some(name))
                .unwrap();
            let details = app.devtools_node_details(leaf.id).unwrap();
            (window, snapshot, details)
        };
        let (first_window, first_snapshot, first_details) = capture(first, "First window");
        let (second_window, second_snapshot, second_details) = capture(second, "Second window");
        assert_ne!(first_details.id, second_details.id);
        let mut state = InspectorModel::default();
        state.apply_tree(9, [first_snapshot]);
        assert!(state.select_node(first_details.id));
        state.details = Some(first_details.clone());
        let model = Arc::new(crate::inspector::ModelCell::new(state));
        let updates = Arc::new(tokio::sync::Notify::new());
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
            let mut sink = futures_util::sink::drain();
            let mut next = 1;
            let mut pending = HashMap::new();
            let first_request = next;
            send_internal_request(
                &model, &mut sink, &mut next, &mut pending,
                RequestMethod::GetNodeDetails { id: first_details.id },
            ).await.unwrap();
            let old_tree_request = next;
            send_internal_request(
                &model, &mut sink, &mut next, &mut pending, RequestMethod::GetWidgetTree { window: first_window },
            ).await.unwrap();
            let new_tree_request = next;
            apply_message(
                &model, &updates,
                Message::Event(TargetEvent::WidgetSelectedByUser { window: second_window, id: second_details.id }),
                0, &mut sink, &mut next, &mut pending,
            ).await;
            {
                let state = model.lock().unwrap();
                assert_eq!(state.active_window, Some(second_window));
                assert_eq!(state.selected_node(), Some(second_details.id));
                assert!(state.details.is_none(), "the old window's attributes must disappear immediately");
                assert!(state.nodes.is_empty() && state.rows.is_empty());
            }
            assert!(matches!(pending[&new_tree_request].body, RequestMethod::GetWidgetTree { window } if window == second_window));
            let first_snapshot = app.devtools_widget_tree(first_window).unwrap();
            for (request_id, payload) in [
                (first_request, ResponsePayload::NodeDetails(Box::new(first_details))),
                (old_tree_request, ResponsePayload::WidgetTree { tree_revision: 10, deltas: first_snapshot }),
                (new_tree_request, ResponsePayload::WidgetTree { tree_revision: 1, deltas: vec![second_snapshot] }),
            ] {
                apply_message(
                    &model, &updates,
                    Message::Response { request_id, payload: Ok(payload) },
                    0, &mut sink, &mut next, &mut pending,
                ).await;
            }
            let details_request = next - 1;
            assert!(matches!(pending[&details_request].body, RequestMethod::GetNodeDetails { id } if id == second_details.id));
            {
                let state = model.lock().unwrap();
                assert!(state.rows.iter().any(|row| row.id == second_details.id));
                assert!(state.details.is_none());
            }
            apply_message(
                &model, &updates,
                Message::Response { request_id: details_request, payload: Ok(ResponsePayload::NodeDetails(Box::new(second_details.clone()))) },
                0, &mut sink, &mut next, &mut pending,
            ).await;
            assert_eq!(model.lock().unwrap().details, Some(second_details));
        });
    }

    #[test]
    fn a_streamed_root_replacement_requests_one_authoritative_snapshot() {
        use incular::prelude::{Center, Widget};
        use incular::runtime::Runtime;
        let first = Widget::from(Column::new([
            Text::new("Old root child").text_direction(TextDirection::Ltr)
        ]));
        let second = Widget::from(Center::new(
            Text::new("New root child").text_direction(TextDirection::Ltr),
        ));
        let mut runtime = Runtime::new(first).unwrap();
        let window = DevWindowId::new(1, 0);
        let snapshot = |runtime: &mut Runtime| {
            runtime
                .run_frame_at(Constraints::tight(Size::new(200., 100.)), Instant::now())
                .unwrap();
            let tree = runtime.tree();
            let (mut nodes, truncated) = tree.devtools_snapshot(tree.root().unwrap(), false);
            let root = Box::new(nodes.remove(0));
            TreeDelta::Snapshot {
                window,
                root,
                nodes,
                truncated,
            }
        };
        let first = snapshot(&mut runtime);
        let TreeDelta::Snapshot {
            root: old_root,
            nodes: old_nodes,
            ..
        } = &first
        else {
            unreachable!();
        };
        let old_id = old_root.id;
        let old_leaf = old_nodes
            .iter()
            .find(|node| node.label.as_deref() == Some("Old root child"))
            .unwrap()
            .id;
        let mut delta: Vec<_> = std::iter::once(old_root.as_ref())
            .chain(old_nodes)
            .map(|node| TreeDelta::Remove { id: node.id })
            .collect();
        let mut state = InspectorModel::default();
        state.apply_tree(1, [first]);
        assert!(state.select_node(old_leaf));

        runtime.tree_mut().mount(second).unwrap();
        let snapshot = snapshot(&mut runtime);
        let TreeDelta::Snapshot { root, nodes, .. } = &snapshot else {
            unreachable!();
        };
        let new_root = root.id;
        assert_ne!(new_root, old_id);
        delta.extend(
            std::iter::once(root.as_ref())
                .chain(nodes)
                .cloned()
                .map(|node| TreeDelta::Insert {
                    node: Box::new(node),
                }),
        );
        let model = Arc::new(crate::inspector::ModelCell::new(state));
        let updates = Arc::new(tokio::sync::Notify::new());
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
            let mut sink = futures_util::sink::drain();
            let mut next = 1;
            let mut pending = HashMap::new();
            for _ in 0..2 {
                apply_message(
                    &model, &updates,
                    Message::Event(TargetEvent::WidgetTreeDeltas {
                        window, deltas: delta.clone(), tree_revision: 2,
                    }),
                    0, &mut sink, &mut next, &mut pending,
                ).await;
            }
            apply_message(
                &model,
                &updates,
                Message::Event(TargetEvent::FrameRecord(incular_devtools_protocol::FrameRecordEvent {
                    window,
                    frame: 2,
                    timings: Default::default(),
                    budget_us: None,
                    over_budget: false,
                    draw_calls: 0,
                    instances: 0,
                    upload_bytes: 0,
                    pipelines_created: 0,
                })),
                0,
                &mut sink,
                &mut next,
                &mut pending,
            ).await;
            assert_eq!(next, 2, "a replaced root must request exactly one repair");
            assert!(matches!(pending[&1].body, RequestMethod::GetWidgetTree { window: requested } if requested == window));
            {
                let state = model.lock().unwrap();
                assert_eq!(state.selected_node(), None);
                assert!(!state.nodes.contains_key(&old_leaf));
                assert!(state.tree_resync_pending);
            }
            apply_message(
                &model, &updates,
                Message::Response {
                    request_id: 1,
                    payload: Ok(ResponsePayload::WidgetTree { deltas: vec![snapshot], tree_revision: 2 }),
                },
                0, &mut sink, &mut next, &mut pending,
            ).await;
            let state = model.lock().unwrap();
            assert_eq!(state.selected_node(), Some(new_root));
            assert_eq!(state.rows.first().map(|row| row.id), Some(new_root));
            assert!(!state.tree_resync_pending);
        });
    }

    #[test]
    fn repaired_tree_refreshes_only_the_live_inspector_selection() {
        // Start with details produced by a mounted target, not invented JSON.
        let (window, root, nodes, child_details, root_details) = {
            let mut app = Application::new(|_| {
                Column::new([Text::new("Retired child").text_direction(TextDirection::Ltr)]).into()
            })
            .unwrap();
            let window = app.primary_window();
            app.run_window_frame_at(
                window,
                Constraints::tight(Size::new(200., 100.)),
                Instant::now(),
            )
            .unwrap();
            let window = DevWindowId::new(
                u64::from(window.index()) + 1,
                u64::from(window.generation()),
            );
            let TreeDelta::Snapshot { root, nodes, .. } =
                app.devtools_widget_tree(window).unwrap().pop().unwrap()
            else {
                panic!("the mounted target must return a complete snapshot")
            };
            let child = nodes
                .iter()
                .find(|node| node.label.as_deref() == Some("Retired child"))
                .expect("mounted text");
            let child_details = app.devtools_node_details(child.id).unwrap();
            let root_details = app.devtools_node_details(root.id).unwrap();
            (window, root, nodes, child_details, root_details)
        };
        let child = child_details.id;
        let root_id = root.id;
        let snapshot = |include_child: bool, truncated: bool| {
            let mut root = root.clone();
            if !include_child && !truncated {
                root.child_ids.clear();
            }
            TreeDelta::Snapshot {
                window,
                root,
                nodes: if include_child {
                    nodes.clone()
                } else {
                    Vec::new()
                },
                truncated,
            }
        };

        let mut state = InspectorModel::default();
        state.apply_tree(1, [snapshot(true, false)]);
        assert!(state.select_node(child));
        let model = Arc::new(crate::inspector::ModelCell::new(state));
        let updates = Arc::new(tokio::sync::Notify::new());

        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
            let mut sink = futures_util::sink::drain();
            let mut next = 1;
            let mut pending = HashMap::new();
            macro_rules! request {
                ($body:expr) => {{
                    let id = next;
                    send_internal_request(&model, &mut sink, &mut next, &mut pending, $body)
                        .await.unwrap();
                    id
                }};
            }
            macro_rules! reply {
                ($id:expr, $payload:expr) => {
                    apply_message(
                        &model, &updates,
                        Message::Response { request_id: $id, payload: $payload },
                        0, &mut sink, &mut next, &mut pending,
                    ).await
                };
            }
            macro_rules! tree_reply {
                ($revision:expr, $include_child:expr, $truncated:expr) => {{
                    let id = request!(RequestMethod::GetWidgetTree { window });
                    reply!(id, Ok(ResponsePayload::WidgetTree {
                        deltas: vec![snapshot($include_child, $truncated)],
                        tree_revision: $revision,
                    }));
                }};
            }
            let selected = request!(RequestMethod::GetNodeDetails { id: child });
            reply!(selected, Ok(ResponsePayload::NodeDetails(Box::new(child_details.clone()))));

            tree_reply!(2, true, false);
            assert_eq!(model.lock().unwrap().details, Some(child_details.clone()));
            let refresh = next - 1;
            assert!(matches!(pending[&refresh].body, RequestMethod::GetNodeDetails { id } if id == child));
            reply!(refresh, Ok(ResponsePayload::NodeDetails(Box::new(child_details.clone()))));

            // Omission from a truncated snapshot does not establish removal.
            tree_reply!(3, false, true);
            {
                let state = model.lock().unwrap();
                assert_eq!(state.selected, Some(child));
                assert_eq!(state.details, Some(child_details.clone()));
            }
            let obsolete = next - 1;
            assert!(matches!(pending[&obsolete].body, RequestMethod::GetNodeDetails { id } if id == child));
            let late_success = request!(RequestMethod::GetNodeDetails { id: child });

            tree_reply!(4, false, false);
            {
                let state = model.lock().unwrap();
                assert_eq!(state.selected, Some(root_id));
                assert!(state.details.is_none());
            }
            let live = next - 1;
            assert!(matches!(pending[&live].body, RequestMethod::GetNodeDetails { id } if id == root_id));
            reply!(live, Ok(ResponsePayload::NodeDetails(Box::new(root_details.clone()))));
            reply!(late_success, Ok(ResponsePayload::NodeDetails(Box::new(child_details))));
            reply!(obsolete, Err(ErrorCode::StaleId));
            {
                let state = model.lock().unwrap();
                assert_eq!(state.details, Some(root_details.clone()));
                assert!(state.error.is_none());
            }

            let before = next;
            tree_reply!(2, true, false);
            assert_eq!(next, before + 1, "an older snapshot does not reschedule details");
            assert_eq!(model.lock().unwrap().selected, Some(root_id));

            // Concurrent detail requests may complete out of order even
            // when sent for the same still-mounted widget.
            let older = request!(RequestMethod::GetNodeDetails { id: root_id });
            let older_failure = request!(RequestMethod::GetNodeDetails { id: root_id });
            let newer = request!(RequestMethod::GetNodeDetails { id: root_id });
            let mut fresh = root_details.clone();
            fresh.state.builds += 1;
            reply!(newer, Ok(ResponsePayload::NodeDetails(Box::new(fresh.clone()))));
            reply!(older, Ok(ResponsePayload::NodeDetails(Box::new(root_details))));
            reply!(older_failure, Err(ErrorCode::StaleId));
            {
                let state = model.lock().unwrap();
                assert_eq!(state.selected, Some(root_id));
                assert_eq!(state.details, Some(fresh));
                assert!(state.error.is_none());
            }

            let current = request!(RequestMethod::GetNodeDetails { id: root_id });
            reply!(current, Err(ErrorCode::StaleId));
            let state = model.lock().unwrap();
            assert!(state.selected.is_none());
            assert!(state.details.is_none());
            assert!(!state.nodes.contains_key(&root_id));
        });
    }
}
