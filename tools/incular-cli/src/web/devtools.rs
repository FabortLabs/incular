//! Bounded localhost relay for debug browser targets.
//!
//! The app's page authenticates the ordinary DevTools Hello itself. The relay
//! never interprets its command or telemetry JSON; each connection is a
//! separate opaque byte stream, identified only by a short-lived integer.

use incular_devtools_protocol::{
    PROTOCOL_VERSION,
    local_discovery::{DiscoveryFileEntry, DiscoveryRegistration, register_session},
    relay::{self, Bootstrap, Frame, Kind},
};
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tungstenite::{
    Message, WebSocket,
    handshake::server::{ErrorResponse, Request, Response},
    http::{HeaderValue, StatusCode},
    protocol::WebSocketConfig,
};

const MAX_THREADS: usize = relay::MAX_CLIENTS + 3;
const QUEUE: usize = 16;
const BUFFER_BUDGET: usize = 2 * relay::MAX_RESPONSE_BYTES;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const READ_TICK: Duration = Duration::from_millis(25);
const SEND_TIMEOUT: Duration = Duration::from_secs(2);

fn random_token() -> io::Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes)
        .map_err(|_| io::Error::other("secure relay entropy unavailable"))?;
    let mut token = String::with_capacity(32);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(token, "{byte:02x}");
    }
    Ok(token)
}

/// Publicly served only under the exact site's same-origin POST; no token is
/// ever included in a URL or log. The state stays active while the relay owns
/// its listener.
#[derive(Clone)]
pub(crate) struct BootstrapAccess {
    info: Bootstrap,
    origin: String,
    stopped: Arc<AtomicBool>,
}
impl BootstrapAccess {
    pub(crate) fn json(&self, origin: Option<&str>, host: Option<&str>) -> Option<String> {
        if self.stopped.load(Ordering::Acquire)
            || origin != Some(self.origin.as_str())
            || host != self.origin.strip_prefix("http://")
        {
            return None;
        }
        serde_json::to_string(&self.info).ok()
    }

    pub(crate) fn enabled(&self) -> bool {
        !self.stopped.load(Ordering::Acquire)
    }
}

pub(crate) struct Relay {
    listener: Option<JoinHandle<()>>,
    stopped: Arc<AtomicBool>,
    port: u16,
    state: Arc<Mutex<State>>,
}

impl Relay {
    pub(crate) fn start(origin: String, app_name: String) -> io::Result<(Self, BootstrapAccess)> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let info = Bootstrap {
            pid: std::process::id(),
            app_name: app_name.chars().take(128).collect(),
            port,
            relay_token: random_token()?,
            auth_token: random_token()?,
        };
        let stopped = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(State::default()));
        let budget = Arc::new(AtomicUsize::new(0));
        let thread_count = Arc::new(AtomicUsize::new(0));
        let access = BootstrapAccess {
            info,
            origin,
            stopped: stopped.clone(),
        };
        let relay_thread = {
            let state = state.clone();
            let access = access.clone();
            let stopped = stopped.clone();
            thread::Builder::new()
                .name("incular-web-devtools".into())
                .spawn(move || {
                    while !stopped.load(Ordering::Acquire) {
                        let stream = match listener.accept() {
                            Ok((stream, _)) => stream,
                            Err(_) => {
                                thread::sleep(READ_TICK);
                                continue;
                            }
                        };
                        if stopped.load(Ordering::Acquire) {
                            break;
                        }
                        if thread_count
                            .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                                (count < MAX_THREADS).then_some(count + 1)
                            })
                            .is_err()
                        {
                            continue;
                        }
                        let count = ThreadPermit(thread_count.clone());
                        let state = state.clone();
                        let access = access.clone();
                        let budget = budget.clone();
                        // Failure to create one bounded peer worker drops its
                        // connection and permit without taking down the relay.
                        let _ = thread::Builder::new()
                            .name("incular-web-devtools-peer".into())
                            .spawn(move || {
                                let _count = count;
                                connection(stream, &access, &state, budget);
                            });
                    }
                })?
        };
        Ok((
            Self {
                listener: Some(relay_thread),
                stopped,
                port,
                state,
            },
            access,
        ))
    }
}
impl Drop for Relay {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        if let Ok(mut state) = self.state.lock() {
            state.disconnect_page();
        }
        // Wake just our own listener. No foreign address is ever contacted.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(thread) = self.listener.take() {
            let _ = thread.join();
        }
    }
}

struct ThreadPermit(Arc<AtomicUsize>);
impl Drop for ThreadPermit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}
struct Packet {
    message: Message,
    budget: Arc<AtomicUsize>,
    bytes: usize,
}
impl Drop for Packet {
    fn drop(&mut self) {
        self.budget.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}

#[derive(Clone)]
struct Endpoint {
    queue: SyncSender<Packet>,
    active: Arc<AtomicBool>,
    budget: Arc<AtomicUsize>,
}
impl Endpoint {
    fn new(budget: Arc<AtomicUsize>) -> (Self, Receiver<Packet>) {
        let (queue, receiver) = mpsc::sync_channel(QUEUE);
        (
            Self {
                queue,
                active: Arc::new(AtomicBool::new(true)),
                budget,
            },
            receiver,
        )
    }
    fn abort(&self) {
        self.active.store(false, Ordering::Release);
    }
    fn send(&self, message: Message) -> bool {
        if !self.active.load(Ordering::Acquire) {
            return false;
        }
        let bytes = message.len();
        if self
            .budget
            .try_update(Ordering::AcqRel, Ordering::Acquire, |used| {
                used.checked_add(bytes)
                    .filter(|total| *total <= BUFFER_BUDGET)
            })
            .is_err()
        {
            self.abort();
            return false;
        }
        if self
            .queue
            .try_send(Packet {
                message,
                budget: self.budget.clone(),
                bytes,
            })
            .is_err()
        {
            self.abort();
            return false;
        }
        true
    }
    fn frame(&self, kind: Kind, client: u32, text: &str) -> bool {
        self.send(Message::Binary(Frame::encode(kind, client, text)))
    }
    fn finish(&self) {
        // Deliver a preceding rejection/response before the close, even when
        // the virtual target has already removed this connection's identity.
        let _ = self.send(Message::Close(None));
    }
}

struct Page {
    generation: u64,
    endpoint: Endpoint,
    _registration: DiscoveryRegistration,
}
#[derive(Default)]
struct State {
    page: Option<Page>,
    peers: HashMap<u32, Endpoint>,
    next_id: u32,
    next_generation: u64,
}
#[derive(Clone, Copy)]
enum Role {
    Page,
    Native,
}
#[derive(Clone, Copy)]
enum Connection {
    Page(u64),
    Native(u32),
}

impl State {
    fn disconnect_page(&mut self) {
        if let Some(page) = self.page.take() {
            page.endpoint.abort();
        }
        for (_, peer) in self.peers.drain() {
            peer.abort();
        }
    }
    fn connect(
        &mut self,
        role: Role,
        endpoint: Endpoint,
        info: &BootstrapAccess,
    ) -> Option<Connection> {
        if info.stopped.load(Ordering::Acquire) {
            return None;
        }
        match role {
            Role::Page => {
                // A reload may complete the new upgrade before the previous
                // page's close event. End every old connection/lease first.
                self.disconnect_page();
                self.next_generation = self.next_generation.checked_add(1)?;
                let registration = match register_session(DiscoveryFileEntry {
                    pid: info.info.pid,
                    app_name: info.info.app_name.clone(),
                    port: info.info.port,
                    auth_token: info.info.auth_token.clone(),
                    started_unix_ms: SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map_or(0, |d| d.as_millis() as u64),
                    protocol_version: PROTOCOL_VERSION,
                }) {
                    Ok(registration) => registration,
                    Err(_) => {
                        eprintln!(
                            "Incular DevTools: could not register the local browser session."
                        );
                        return None;
                    }
                };
                self.page = Some(Page {
                    generation: self.next_generation,
                    endpoint,
                    _registration: registration,
                });
                Some(Connection::Page(self.next_generation))
            }
            Role::Native => {
                if self.peers.len() >= relay::MAX_CLIENTS {
                    return None;
                }
                let page = self.page.as_ref()?;
                self.next_id = self.next_id.checked_add(1)?;
                if !page.endpoint.frame(Kind::Open, self.next_id, "") {
                    return None;
                }
                self.peers.insert(self.next_id, endpoint);
                Some(Connection::Native(self.next_id))
            }
        }
    }
    fn disconnect(&mut self, connection: Connection) {
        match connection {
            Connection::Page(generation) => {
                if self
                    .page
                    .as_ref()
                    .is_some_and(|page| page.generation == generation)
                {
                    self.disconnect_page();
                }
            }
            Connection::Native(id) => {
                if let Some(peer) = self.peers.remove(&id) {
                    peer.abort();
                    if let Some(page) = &self.page {
                        let _ = page.endpoint.frame(Kind::Close, id, "");
                    }
                }
            }
        }
    }
    fn route(&mut self, connection: Connection, message: Message) -> bool {
        match (connection, message) {
            (Connection::Native(id), Message::Text(text)) => {
                self.peers.contains_key(&id)
                    && self
                        .page
                        .as_ref()
                        .is_some_and(|page| page.endpoint.frame(Kind::Text, id, &text))
            }
            (Connection::Page(generation), Message::Binary(bytes)) => {
                if !self
                    .page
                    .as_ref()
                    .is_some_and(|page| page.generation == generation)
                {
                    return false;
                }
                let Some(frame) = Frame::decode(&bytes, relay::MAX_RESPONSE_BYTES) else {
                    return false;
                };
                match frame.kind {
                    Kind::Open => return false,
                    Kind::Text => {
                        if self
                            .peers
                            .get(&frame.client)
                            .is_some_and(|peer| !peer.send(Message::Text(frame.text.to_owned())))
                        {
                            self.disconnect(Connection::Native(frame.client));
                        }
                    }
                    Kind::Close => {
                        if let Some(peer) = self.peers.remove(&frame.client) {
                            peer.finish();
                        }
                    }
                }
                true
            }
            (_, Message::Ping(_) | Message::Pong(_)) => true,
            _ => false,
        }
    }
}

fn token_equal(actual: &str, expected: &str) -> bool {
    actual.len() == expected.len()
        && actual
            .bytes()
            .zip(expected.bytes())
            .fold(0, |difference, (a, b)| difference | (a ^ b))
            == 0
}

fn choose_role(request: &Request, access: &BootstrapAccess) -> Option<Role> {
    if request.uri().query().is_some() {
        return None;
    }
    let host = request.headers().get("host")?.to_str().ok()?;
    let numeric = format!("127.0.0.1:{}", access.info.port);
    let named = format!("localhost:{}", access.info.port);
    if host != numeric && host != named {
        return None;
    }
    match request.uri().path() {
        "/" if !request.headers().contains_key("origin") => Some(Role::Native),
        relay::PAGE_PATH => {
            let origin = request.headers().get("origin")?.to_str().ok()?;
            let protocols = request
                .headers()
                .get("sec-websocket-protocol")?
                .to_str()
                .ok()?;
            let mut protocols = protocols.split(',').map(str::trim);
            let first = protocols.next()?;
            let second = protocols.next()?;
            if origin == access.origin
                && protocols.next().is_none()
                && ((first == relay::SUBPROTOCOL && token_equal(second, &access.info.relay_token))
                    || (second == relay::SUBPROTOCOL
                        && token_equal(first, &access.info.relay_token)))
            {
                Some(Role::Page)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn websocket_config(max: usize) -> WebSocketConfig {
    WebSocketConfig {
        max_message_size: Some(max),
        max_frame_size: Some(max),
        max_write_buffer_size: relay::MAX_RESPONSE_BYTES + 256 * 1024,
        ..Default::default()
    }
}

// A per-read timeout alone lets a slow peer retain a handshake slot
// indefinitely. Limit total header bytes and use one absolute deadline.
struct HandshakeStream {
    inner: TcpStream,
    deadline: Option<Instant>,
    remaining: usize,
}
impl HandshakeStream {
    fn remaining_time(&self) -> io::Result<Option<Duration>> {
        self.deadline
            .map(|end| {
                end.checked_duration_since(Instant::now())
                    .filter(|duration| !duration.is_zero())
                    .ok_or_else(|| {
                        io::Error::new(io::ErrorKind::TimedOut, "relay handshake expired")
                    })
            })
            .transpose()
    }
}
impl Read for HandshakeStream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if let Some(duration) = self.remaining_time()? {
            if self.remaining == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "relay handshake too large",
                ));
            }
            self.inner.set_read_timeout(Some(duration))?;
            let limit = buffer.len().min(self.remaining);
            let read = self.inner.read(&mut buffer[..limit])?;
            self.remaining -= read;
            Ok(read)
        } else {
            self.inner.read(buffer)
        }
    }
}
impl Write for HandshakeStream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if let Some(duration) = self.remaining_time()? {
            self.inner.set_write_timeout(Some(duration))?;
        }
        self.inner.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[expect(
    clippy::result_large_err,
    reason = "Tungstenite requires an unboxed HTTP handshake rejection"
)]
fn connection(
    stream: TcpStream,
    access: &BootstrapAccess,
    state: &Mutex<State>,
    budget: Arc<AtomicUsize>,
) {
    let stream = HandshakeStream {
        inner: stream,
        deadline: Some(Instant::now() + HANDSHAKE_TIMEOUT),
        remaining: 32 * 1024,
    };
    let mut role = None;
    let mut ws = match tungstenite::accept_hdr_with_config(
        stream,
        |request: &Request, mut response: Response| {
            role = choose_role(request, access);
            match role {
                Some(Role::Page) => {
                    response.headers_mut().insert(
                        "sec-websocket-protocol",
                        HeaderValue::from_static(relay::SUBPROTOCOL),
                    );
                    Ok(response)
                }
                Some(Role::Native) => Ok(response),
                None => {
                    let mut rejection = ErrorResponse::new(None);
                    *rejection.status_mut() = StatusCode::FORBIDDEN;
                    Err(rejection)
                }
            }
        },
        Some(websocket_config(
            relay::HEADER_BYTES + relay::MAX_RESPONSE_BYTES,
        )),
    ) {
        Ok(ws) => ws,
        Err(_) => return,
    };
    let Some(role) = role else { return };
    if matches!(role, Role::Native) {
        ws.set_config(|config| {
            config.max_message_size = Some(relay::MAX_REQUEST_BYTES);
            config.max_frame_size = Some(relay::MAX_REQUEST_BYTES);
        });
    }
    ws.get_mut().deadline = None;
    if ws
        .get_ref()
        .inner
        .set_read_timeout(Some(READ_TICK))
        .is_err()
        || ws
            .get_ref()
            .inner
            .set_write_timeout(Some(SEND_TIMEOUT))
            .is_err()
    {
        return;
    }
    let (endpoint, receiver) = Endpoint::new(budget);
    let active = endpoint.active.clone();
    let Some(connection) = state
        .lock()
        .ok()
        .and_then(|mut state| state.connect(role, endpoint, access))
    else {
        return;
    };
    pump(&mut ws, &receiver, &active, &access.stopped, |message| {
        state
            .lock()
            .is_ok_and(|mut state| state.route(connection, message))
    });
    if let Ok(mut state) = state.lock() {
        state.disconnect(connection);
    }
}

fn pump(
    ws: &mut WebSocket<HandshakeStream>,
    receiver: &Receiver<Packet>,
    active: &AtomicBool,
    stopped: &AtomicBool,
    mut route: impl FnMut(Message) -> bool,
) {
    while active.load(Ordering::Acquire) && !stopped.load(Ordering::Acquire) {
        // Bounded bursts retain fairness under a flooding local peer.
        for _ in 0..QUEUE {
            let Ok(mut packet) = receiver.try_recv() else {
                break;
            };
            let message = std::mem::replace(&mut packet.message, Message::Close(None));
            let close = message.is_close();
            if ws.send(message).is_err() || close {
                return;
            }
            // Keep packet's byte permit until the socket write finishes.
        }
        match ws.read() {
            Ok(message) => {
                if !route(message) {
                    break;
                }
            }
            Err(tungstenite::Error::Io(error))
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            Err(_) => break,
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/web_devtools.rs"]
mod tests;
