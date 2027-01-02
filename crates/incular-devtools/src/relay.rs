//! The browser target dials the local development relay. The relay carries
//! virtual connections, but each connection still authenticates and uses the
//! same bounded target session as a native application.

use crate::{AgentHandle, app_diagnostics, session};
use futures_util::{
    Sink, SinkExt, Stream, StreamExt, future::LocalBoxFuture, stream::FuturesUnordered,
};
use incular_devtools_protocol::{
    ErrorCode, Message,
    relay::{self, Bootstrap, Frame, Kind},
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    pin::Pin,
    rc::Rc,
    sync::Arc,
    task::{Context, Poll},
};
use tokio::sync::{Notify, mpsc};
use wasm_bindgen::{JsCast, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{BinaryType, Event, MessageEvent, Request, RequestInit, Response, WebSocket};

const BOOTSTRAP_LIMIT: usize = 4096;
const PAGE_QUEUE: usize = 64;
const PEER_QUEUE: usize = 16;
const BUFFER_LIMIT: usize = relay::MAX_RESPONSE_BYTES + 2 * 1024 * 1024;

thread_local! {
    // Discovery identifies the CLI process, not an invented browser PID.
    static IDENTITY: RefCell<Option<(u32, String)>> = const { RefCell::new(None) };
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn target_identity() -> (u32, String, String) {
    let (pid, name) = IDENTITY.with(|identity| identity.borrow().clone().unwrap_or_default());
    (pid, name, "web wasm32".into())
}

/// Starts the agent only on a top-level, debug app page explicitly marked by
/// the local CLI. Packaged pages never make a discovery request.
#[must_use]
pub fn spawn_browser(wake: Arc<dyn Fn() + Send + Sync>) -> Option<AgentHandle> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let window = web_sys::window()?;
    if window.location().protocol().ok()?.as_str() != "http:"
        || window.location().hostname().ok()?.as_str() != "localhost"
        || !window
            .top()
            .ok()
            .flatten()
            .is_some_and(|top| js_sys::Object::is(top.as_ref(), window.as_ref()))
        || window
            .document()?
            .get_element_by_id("incular-devtools")
            .is_none()
    {
        return None;
    }
    // There is one shared target/identity/error observer per page, not one
    // socket per window or a second Application's overlapping bootstrap.
    if ACTIVE.with(|active| active.replace(true)) {
        return None;
    }
    let (agent, state, completion) = crate::prepare_agent(wake);
    let diagnostics = state.diagnostics.clone();
    spawn_local(app_diagnostics::without_trace_capture(async move {
        let _completion = completion;
        // The page must be able to stop even if the bootstrap HTTP request
        // hangs; dropping it abandons the result and no socket is opened.
        let bootstrap = tokio::select! {
            _ = state.shutdown_notify.notified() => None,
            _ = incular_runtime::sleep(session::SEND_TIMEOUT) => None,
            bootstrap = bootstrap() => bootstrap,
        };
        if let Some(bootstrap) = bootstrap {
            IDENTITY.with(|identity| {
                *identity.borrow_mut() = Some((bootstrap.pid, bootstrap.app_name.clone()))
            });
            if let Some(page) = PageSocket::open(&bootstrap) {
                serve(page, bootstrap.auth_token, state).await;
            }
        }
        diagnostics.stop();
        IDENTITY.with(|identity| *identity.borrow_mut() = None);
        ACTIVE.with(|active| active.set(false));
    }));
    Some(agent)
}

async fn bootstrap() -> Option<Bootstrap> {
    let window = web_sys::window()?;
    let init = RequestInit::new();
    init.set_method("POST");
    let request = Request::new_with_str_and_init(relay::BOOTSTRAP_PATH, &init).ok()?;
    let response: Response = JsFuture::from(window.fetch_with_request(&request))
        .await
        .ok()?
        .dyn_into()
        .ok()?;
    if !response.ok() {
        return None;
    }
    let text = JsFuture::from(response.text().ok()?)
        .await
        .ok()?
        .as_string()?;
    if text.len() > BOOTSTRAP_LIMIT {
        return None;
    }
    let bootstrap: Bootstrap = serde_json::from_str(&text).ok()?;
    let token = |text: &str| text.len() == 32 && text.bytes().all(|byte| byte.is_ascii_hexdigit());
    (bootstrap.pid != 0
        && bootstrap.port != 0
        && token(&bootstrap.auth_token)
        && token(&bootstrap.relay_token)
        && bootstrap.app_name.len() <= 512)
        .then_some(bootstrap)
}

struct Socket {
    ws: WebSocket,
    closed: Cell<bool>,
    changed: Notify,
}
impl Socket {
    fn close(&self) {
        if !self.closed.replace(true) {
            let _ = self.ws.close();
            self.changed.notify_one();
        }
    }

    fn send(&self, kind: Kind, client: u32, text: &str) -> Result<(), ()> {
        let fits = text.len() <= relay::MAX_RESPONSE_BYTES
            && (self.ws.buffered_amount() as usize)
                .checked_add(relay::HEADER_BYTES + text.len())
                .is_some_and(|bytes| bytes <= BUFFER_LIMIT);
        if self.closed.get() || self.ws.ready_state() != WebSocket::OPEN || !fits {
            self.close();
            return Err(());
        }
        if self
            .ws
            .send_with_u8_array(&Frame::encode(kind, client, text))
            .is_err()
        {
            self.close();
            return Err(());
        }
        Ok(())
    }
}

struct PageSocket {
    socket: Rc<Socket>,
    frames: mpsc::Receiver<Vec<u8>>,
    _message: Closure<dyn FnMut(MessageEvent)>,
    _open: Closure<dyn FnMut(Event)>,
    _close: Closure<dyn FnMut(Event)>,
    _error: Closure<dyn FnMut(Event)>,
}
impl PageSocket {
    fn open(info: &Bootstrap) -> Option<Self> {
        // The endpoint is numeric loopback, never an arbitrary bootstrap URL.
        let protocols = js_sys::Array::new();
        protocols.push(&relay::SUBPROTOCOL.into());
        protocols.push(&info.relay_token.as_str().into());
        let ws = WebSocket::new_with_str_sequence(
            &format!("ws://127.0.0.1:{}{}", info.port, relay::PAGE_PATH),
            &protocols,
        )
        .ok()?;
        ws.set_binary_type(BinaryType::Arraybuffer);
        let socket = Rc::new(Socket {
            ws,
            closed: Cell::new(false),
            changed: Notify::new(),
        });
        let (sender, frames) = mpsc::channel(PAGE_QUEUE);
        let message = Closure::<dyn FnMut(MessageEvent)>::new({
            let socket = socket.clone();
            move |event: MessageEvent| {
                let Ok(buffer) = event.data().dyn_into::<js_sys::ArrayBuffer>() else {
                    socket.close();
                    return;
                };
                if buffer.byte_length() as usize
                    > relay::HEADER_BYTES + session::INCOMING_REQUEST_LIMIT
                    || sender
                        .try_send(js_sys::Uint8Array::new(&buffer).to_vec())
                        .is_err()
                {
                    socket.close();
                }
            }
        });
        let open = Closure::<dyn FnMut(Event)>::new({
            let socket = socket.clone();
            move |_| socket.changed.notify_one()
        });
        let close = Closure::<dyn FnMut(Event)>::new({
            let socket = socket.clone();
            move |_| socket.close()
        });
        let error = Closure::<dyn FnMut(Event)>::new({
            let socket = socket.clone();
            move |_| socket.close()
        });
        socket
            .ws
            .set_onmessage(Some(message.as_ref().unchecked_ref()));
        socket.ws.set_onopen(Some(open.as_ref().unchecked_ref()));
        socket.ws.set_onclose(Some(close.as_ref().unchecked_ref()));
        socket.ws.set_onerror(Some(error.as_ref().unchecked_ref()));
        Some(Self {
            socket,
            frames,
            _message: message,
            _open: open,
            _close: close,
            _error: error,
        })
    }
}
impl Drop for PageSocket {
    fn drop(&mut self) {
        self.socket.ws.set_onmessage(None);
        self.socket.ws.set_onopen(None);
        self.socket.ws.set_onclose(None);
        self.socket.ws.set_onerror(None);
        self.socket.close();
    }
}

struct Peer {
    sender: mpsc::Sender<String>,
    closed: Rc<Cell<bool>>,
}
impl Drop for Peer {
    fn drop(&mut self) {
        self.closed.set(true);
    }
}

struct Source {
    receiver: mpsc::Receiver<String>,
    closed: Rc<Cell<bool>>,
}
impl Stream for Source {
    type Item = Result<Option<String>, ()>;
    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if self.closed.get() {
            return Poll::Ready(None);
        }
        self.receiver
            .poll_recv(cx)
            .map(|text| text.map(|text| Ok(Some(text))))
    }
}

struct Destination {
    socket: Rc<Socket>,
    client: u32,
    closed: bool,
}
impl Destination {
    fn end_connection(&mut self) {
        if !std::mem::replace(&mut self.closed, true) {
            let _ = self.socket.send(Kind::Close, self.client, "");
        }
    }
}
impl Drop for Destination {
    fn drop(&mut self) {
        self.end_connection();
    }
}
impl Sink<String> for Destination {
    type Error = ();
    fn poll_ready(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), ()>> {
        Poll::Ready(
            (!self.closed && !self.socket.closed.get())
                .then_some(())
                .ok_or(()),
        )
    }
    fn start_send(self: Pin<&mut Self>, text: String) -> Result<(), ()> {
        self.socket.send(Kind::Text, self.client, &text)
    }
    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), ()>> {
        Poll::Ready(Ok(()))
    }
    fn poll_close(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), ()>> {
        self.end_connection();
        Poll::Ready(Ok(()))
    }
}

async fn authenticate(
    mut destination: Destination,
    mut source: Source,
    token: String,
) -> Option<(Destination, Source, bool)> {
    let text = tokio::select! {
        first = source.next() => first?.ok()??,
        _ = incular_runtime::sleep(session::SEND_TIMEOUT) => return None,
    };
    match session::authenticate_hello(&text, &token) {
        Ok(take_over) => Some((destination, source, take_over)),
        Err(message) => {
            let _ = session::send_message(&mut destination, &message).await;
            None
        }
    }
}

async fn serve(mut page: PageSocket, token: String, state: session::SessionState) {
    let socket = page.socket.clone();
    let shutdown = state.shutdown.clone();
    let shutdown_notify = state.shutdown_notify.clone();
    // Opening the WebSocket is asynchronous; reject a delayed or wrong
    // protocol rather than leaving an idle target with no valid connection.
    if socket.ws.ready_state() != WebSocket::OPEN {
        tokio::select! {
            _ = socket.changed.notified() => (),
            _ = shutdown_notify.notified() => return,
            _ = incular_runtime::sleep(session::SEND_TIMEOUT) => return,
        }
    }
    if socket.closed.get()
        || socket.ws.ready_state() != WebSocket::OPEN
        || socket.ws.protocol() != relay::SUBPROTOCOL
    {
        return;
    }
    let mut peers: HashMap<u32, Peer> = HashMap::new();
    let mut handshakes = FuturesUnordered::new();
    let mut active: Option<LocalBoxFuture<'static, (u32, session::SessionState)>> = None;
    let mut idle = Some(state);
    let mut takeover = Arc::new(Notify::new());
    loop {
        if shutdown.load(std::sync::atomic::Ordering::Acquire) || socket.closed.get() {
            break;
        }
        let done = async {
            match active.as_mut() {
                Some(session) => session.await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = shutdown_notify.notified() => break,
            _ = socket.changed.notified() => if socket.closed.get() { break; },
            bytes = page.frames.recv() => {
                let Some(bytes) = bytes else { break };
                let Some(frame) = Frame::decode(&bytes, relay::MAX_REQUEST_BYTES) else { break };
                match frame.kind {
                    Kind::Open => {
                        // Reusing a live identifier is not an overload: it
                        // violates the relay's identity contract. Abort rather
                        // than leave the original session orphaned/busy.
                        if peers.contains_key(&frame.client) { break; }
                        if peers.len() >= relay::MAX_CLIENTS || handshakes.len() >= session::MAX_PENDING_HANDSHAKES {
                            let _ = socket.send(Kind::Close, frame.client, "");
                            continue;
                        }
                        let (sender, receiver) = mpsc::channel(PEER_QUEUE);
                        let closed = Rc::new(Cell::new(false));
                        peers.insert(frame.client, Peer { sender, closed: closed.clone() });
                        let destination = Destination { socket: socket.clone(), client: frame.client, closed: false };
                        let source = Source { receiver, closed };
                        let token = token.clone();
                        let id = frame.client;
                        handshakes.push(async move { (id, authenticate(destination, source, token).await) });
                    }
                    Kind::Text => {
                        if peers.get(&frame.client).is_some_and(|peer| peer.sender.try_send(frame.text.to_owned()).is_err()) {
                            peers.remove(&frame.client);
                            let _ = socket.send(Kind::Close, frame.client, "");
                        }
                    }
                    Kind::Close => { peers.remove(&frame.client); }
                }
            }
            (id, state) = done => {
                active = None;
                peers.remove(&id);
                idle = Some(session::finish_session(state));
            }
            ready = handshakes.next(), if !handshakes.is_empty() => {
                let Some((id, client)) = ready else { continue };
                let Some((mut destination, source, take_over)) = client else {
                    peers.remove(&id);
                    continue;
                };
                if !peers.contains_key(&id) { continue; }
                if active.is_some() {
                    if !take_over {
                        let _ = session::send_message(&mut destination, &Message::Rejection {
                            code: ErrorCode::SessionBusy, message: session::BUSY_MESSAGE.into(),
                        }).await;
                        let _ = SinkExt::close(&mut destination).await;
                        peers.remove(&id);
                        continue;
                    }
                    takeover.notify_one();
                    if let Some(old) = active.take() {
                        let (old_id, state) = old.await;
                        peers.remove(&old_id);
                        idle = Some(session::finish_session(state));
                    }
                }
                if let Some(mut state) = idle.take() {
                    takeover = Arc::new(Notify::new());
                    let takeover = takeover.clone();
                    active = Some(Box::pin(async move {
                        let _ = session::run_session(destination, source, &mut state, &takeover).await;
                        (id, state)
                    }));
                }
            }
        }
    }
    // Dropping active futures abandons their per-command response channels,
    // so late UI work cannot be delivered to a new session.
    if let Some(mut state) = idle {
        state.diagnostics.stop();
        state = session::finish_session(state);
        drop(state);
    } else {
        takeover.notify_one();
        if let Some(old) = active.take() {
            let (_, state) = old.await;
            state.diagnostics.stop();
            drop(session::finish_session(state));
        }
    }
}
