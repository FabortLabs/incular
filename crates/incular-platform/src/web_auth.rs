//! Browser-based authorization, not an embedded web view.
//!
//! Use an OAuth/OIDC library to generate the request, PKCE challenge and state,
//! verify the returned state independently, and exchange the code. This module
//! only opens the browser and securely routes its callback.
use crate::{
    device::{DeviceError, DeviceFuture, DeviceHost, DeviceReply, FakeHost},
    links::Url,
};
use std::{
    fmt,
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};
use subtle::ConstantTimeEq;

/// Maximum authorization session lifetime.
pub const TIMEOUT: Duration = Duration::from_secs(300);
/// Maximum URL size, in bytes (also limits transport buffering).
pub const MAX_ADDRESS: usize = 8192;
const MAX_STATE: usize = 1024;

/// The browser's answer. Debug formatting deliberately omits credentials.
#[derive(Clone, PartialEq, Eq)]
pub enum Outcome {
    Redirect(Url),
    Cancelled,
}
impl fmt::Debug for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Redirect(_) => "Redirect(<redacted>)",
            Self::Cancelled => "Cancelled",
        })
    }
}

/// A validated authorization request. OAuth state is required and is matched
/// before a callback can complete the session. The app must still validate it.
#[derive(Clone)]
pub struct Request {
    url: Url,
    redirect: Url,
    state: String,
}
impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WebAuthRequest(<redacted>)")
    }
}

fn invalid() -> DeviceError {
    DeviceError::Platform {
        code: 0,
        message: "invalid browser authorization address or state".into(),
    }
}

fn parse(address: &str) -> Result<Url, DeviceError> {
    if address.len() > MAX_ADDRESS || address.chars().any(char::is_control) {
        return Err(invalid());
    }
    let url = Url::parse(address).map_err(|_| invalid())?;
    if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        return Err(invalid());
    }
    Ok(url)
}
fn one_param(url: &Url, key: &str) -> Option<String> {
    let mut pairs = url.query_pairs().filter(|(name, _)| name == key);
    let value = pairs.next()?.1.into_owned();
    (pairs.next().is_none() && !value.is_empty()).then_some(value)
}
fn valid_state(state: &str) -> bool {
    // OAuth 2.0 state is opaque printable ASCII. In particular, don't let
    // lossy URL decoding make different invalid UTF-8 byte sequences equal.
    !state.is_empty()
        && state.len() <= MAX_STATE
        && state.bytes().all(|byte| (b' '..=b'~').contains(&byte))
}

fn valid_redirect(url: &Url) -> bool {
    crate::links::is_link(url)
        && url.as_str().len() <= MAX_ADDRESS
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && !url.cannot_be_a_base()
        && url.query().is_none()
        && match url.scheme() {
            "https" => url.host_str().is_some(),
            "http" => {
                matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
                    && url.port_or_known_default().is_some_and(|port| port != 0)
            }
            "mailto" | "tel" | "sms" | "ftp" | "ws" | "wss" => false,
            _ => url.host_str().is_some() || !url.path().is_empty(),
        }
}

fn exact_path(address: &str, url: &Url) -> bool {
    let route = address.split_once('?').map_or(address, |(route, _)| route);
    if route.contains('\\') {
        return false;
    }
    let Some((_, after_scheme)) = route.split_once(':') else {
        return false;
    };
    let path = if let Some(authority) = after_scheme.strip_prefix("//") {
        authority.find('/').map_or("", |index| &authority[index..])
    } else {
        after_scheme
    };
    path == url.path()
        || (path.is_empty() && url.path() == "/" && matches!(url.scheme(), "http" | "https"))
}

impl Request {
    /// Builds only a browser HTTPS authorization request (loopback HTTP is
    /// allowed for local development). Redirect must not contain query/fragment.
    pub fn new(url: &str, redirect: &str) -> Result<Self, DeviceError> {
        let url = parse(url)?;
        let address = redirect;
        let redirect = parse(address)?;
        if !exact_path(address, &redirect) {
            return Err(invalid());
        }
        if !(url.scheme() == "https"
            || (url.scheme() == "http"
                && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))))
            || url.host_str().is_none()
            || !valid_redirect(&redirect)
        {
            return Err(invalid());
        }
        // A different redirect_uri in the authorization request must not be
        // silently accepted; some providers omit this parameter deliberately.
        if url.query_pairs().any(|(key, _)| key == "redirect_uri")
            && !one_param(&url, "redirect_uri").is_some_and(|address| {
                parse(&address).is_ok_and(|candidate| {
                    exact_path(&address, &candidate) && candidate == redirect
                })
            })
        {
            return Err(invalid());
        }
        let state = one_param(&url, "state")
            .filter(|state| valid_state(state))
            .ok_or_else(invalid)?;
        Ok(Self {
            url,
            redirect,
            state,
        })
    }
    #[must_use]
    pub fn url(&self) -> &Url {
        &self.url
    }
    #[must_use]
    pub fn redirect(&self) -> &Url {
        &self.redirect
    }
    #[must_use]
    pub fn state(&self) -> &str {
        &self.state
    }
    /// Validates an incoming callback using the same exact redirect and state
    /// checks, including after a process restart.
    #[must_use]
    pub fn accepts(&self, address: &str) -> Option<Url> {
        match_callback(&self.redirect, &self.state, address)
    }
}

/// Matches scheme, host, effective port, path and exactly one state parameter.
/// No credentials, fragments, or oversized input. Does not exchange a code.
#[must_use]
pub fn match_callback(redirect: &Url, state: &str, address: &str) -> Option<Url> {
    let callback = parse(address).ok()?;
    // A callback is a concrete URL, not a relative or normalization alias.
    // Reject raw paths with dot segments, backslashes, encoded dot aliases.
    if !exact_path(address, &callback) {
        return None;
    }
    (valid_redirect(redirect)
        && valid_state(state)
        && callback.scheme() == redirect.scheme()
        && callback.host_str() == redirect.host_str()
        && callback.port_or_known_default() == redirect.port_or_known_default()
        && callback.path() == redirect.path()
        && one_param(&callback, "state").is_some_and(|value| same_state(&value, state)))
    .then_some(callback)
}

/// State is opaque and its length is not secret; compare equal-length values
/// without exposing a matching-prefix timing signal.
fn same_state(left: &str, right: &str) -> bool {
    bool::from(left.as_bytes().ct_eq(right.as_bytes()))
}

struct Shared {
    request: Request,
    reply: Mutex<Option<DeviceReply<Outcome>>>,
    finished: AtomicBool,
}

/// Single-shot authorization transaction for hosts. Late callbacks cannot
/// complete another session, even when its redirect is the same.
#[derive(Clone)]
pub struct Session(Arc<Shared>);
impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WebAuthSession(<redacted>)")
    }
}
impl Session {
    #[must_use]
    pub fn request(&self) -> &Request {
        &self.0.request
    }
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.0.finished.load(Ordering::Acquire)
    }
    #[must_use]
    pub fn same_session(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
    /// Returns whether this callback was accepted by this still-active session.
    pub fn redirect(&self, address: &str) -> bool {
        self.request()
            .accepts(address)
            .is_some_and(|url| self.complete(Ok(Outcome::Redirect(url))))
    }
    /// Completes once. Hosts use fixed, credential-free errors.
    pub fn finish(&self, result: Result<Outcome, DeviceError>) -> bool {
        if let Ok(Outcome::Redirect(url)) = &result
            && self.request().accepts(url.as_str()).is_none()
        {
            return false;
        }
        self.complete(result)
    }

    fn complete(&self, result: Result<Outcome, DeviceError>) -> bool {
        if self.0.finished.swap(true, Ordering::AcqRel) {
            return false;
        }
        let reply = self
            .0
            .reply
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(reply) = reply {
            reply.send(result);
        }
        true
    }
}

/// An active authorization. Dropping it cancels the transaction; hosts observe
/// the cancellation and release the slot/listener/popup. Call `cancel` to
/// receive an explicit Cancelled result while keeping the future.
#[must_use = "keep this future alive until authorization completes"]
pub struct Authorization {
    answer: DeviceFuture<Outcome>,
    session: Option<Session>,
}
impl Authorization {
    pub fn cancel(&self) {
        if let Some(session) = &self.session {
            session.finish(Ok(Outcome::Cancelled));
        }
    }
    fn ready(result: Result<Outcome, DeviceError>) -> Self {
        Self {
            answer: DeviceFuture::ready(result),
            session: None,
        }
    }
}
impl Future for Authorization {
    type Output = Result<Outcome, DeviceError>;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.answer).poll(cx)
    }
}
impl Drop for Authorization {
    fn drop(&mut self) {
        self.cancel();
    }
}
impl fmt::Debug for Authorization {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Authorization")
    }
}

static HOST: DeviceHost<Session> = DeviceHost::new();
static ACTIVE: Mutex<Weak<Shared>> = Mutex::new(Weak::new());

/// Starts authorization immediately. On web call directly in a click handler.
/// Use a fresh random state for every request. Desktop loopback supports only
/// `http://127.0.0.1:<port>/path`; Apple/Android use registered app redirects;
/// web requires a same-origin HTTP(S) callback. A timeout returns Cancelled.
/// A second active authorization returns Busy.
pub fn open(url: impl AsRef<str>, redirect: impl AsRef<str>) -> Authorization {
    let request = match Request::new(url.as_ref(), redirect.as_ref()) {
        Ok(request) => request,
        Err(error) => return Authorization::ready(Err(error)),
    };
    let (reply, answer) = DeviceFuture::channel();
    let session = Session(Arc::new(Shared {
        request,
        reply: Mutex::new(Some(reply)),
        finished: AtomicBool::new(false),
    }));
    {
        let mut active = ACTIVE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if active
            .upgrade()
            .is_some_and(|active| !active.finished.load(Ordering::Acquire))
        {
            return Authorization::ready(Err(DeviceError::Busy));
        }
        *active = Arc::downgrade(&session.0);
    }
    HOST.send(session.clone());
    Authorization {
        answer,
        session: Some(session),
    }
}

/// Installs the host's authorization implementation.
pub fn install_host(open: impl Fn(Session) + Send + Sync + 'static) {
    HOST.install(open);
}

/// Replaces the host for tests.
pub fn fake(open: impl Fn(Session) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(open)
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
#[doc(hidden)]
pub mod loopback;

#[cfg(any(target_os = "ios", target_os = "macos"))]
#[doc(hidden)]
pub mod apple;

struct Resumed {
    redirect: Url,
    state: String,
    callback: Url,
    received: incular_core::time::Instant,
}
static RESUMED: Mutex<Option<Resumed>> = Mutex::new(None);

/// Takes a callback delivered to an app restarted by Android. Pass the exact
/// redirect and the original state from application-owned durable OAuth
/// transaction storage. Nothing is returned if the state/redirect is wrong,
/// expired or already consumed; persist the PKCE verifier separately too.
/// On other platforms this returns None. Never stores authorization codes on disk.
pub fn take_resumed(redirect: impl AsRef<str>, state: &str) -> Option<Url> {
    let redirect = parse(redirect.as_ref()).ok()?;
    let mut resumed = RESUMED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if resumed
        .as_ref()
        .is_some_and(|item| item.received.elapsed() >= TIMEOUT)
    {
        *resumed = None;
    }
    if resumed
        .as_ref()
        .is_some_and(|item| item.redirect == redirect && same_state(&item.state, state))
    {
        resumed.take().map(|item| item.callback)
    } else {
        None
    }
}

/// Android host: records a callback validated against a private pending
/// transaction descriptor after the original process was terminated.
#[doc(hidden)]
pub fn receive_resumed(redirect: &str, state: &str, address: &str) -> bool {
    let Ok(redirect) = parse(redirect) else {
        return false;
    };
    let Some(callback) = match_callback(&redirect, state, address) else {
        return false;
    };
    let mut resumed = RESUMED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if resumed
        .as_ref()
        .is_some_and(|item| item.received.elapsed() >= TIMEOUT)
    {
        *resumed = None;
    }
    if resumed.is_some() {
        return false;
    }
    *resumed = Some(Resumed {
        redirect,
        state: state.to_owned(),
        callback,
        received: incular_core::time::Instant::now(),
    });
    true
}
