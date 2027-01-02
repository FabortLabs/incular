use super::{HttpObservation, HttpPhase, HttpScope, LocalHttpRoute};
use crate::time::Instant;
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

static ACTIVE: AtomicBool = AtomicBool::new(false);
static OBSERVER: Mutex<Option<Weak<Observer>>> = Mutex::new(None);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

type Deliver = dyn Fn(HttpObservation, Option<&LocalHttpRoute>) + Send + Sync;

pub(super) struct Observer {
    active: AtomicBool,
    local: bool,
    deliver: Box<Deliver>,
}

impl Observer {
    pub(super) fn stop(&self) {
        self.active.store(false, Ordering::Release);
        if let Ok(mut slot) = OBSERVER.lock()
            && slot
                .as_ref()
                .is_some_and(|weak| std::ptr::eq(weak.as_ptr(), self))
        {
            *slot = None;
            ACTIVE.store(false, Ordering::Release);
        }
    }

    fn emit(&self, event: HttpObservation, route: Option<&LocalHttpRoute>) {
        if self.active.load(Ordering::Acquire) && !std::thread::panicking() {
            (self.deliver)(event, route);
        }
    }
}

pub(super) fn install(
    local: bool,
    deliver: impl Fn(HttpObservation, Option<&LocalHttpRoute>) + Send + Sync + 'static,
) -> Arc<Observer> {
    let observer = Arc::new(Observer {
        active: AtomicBool::new(true),
        local,
        deliver: Box::new(deliver),
    });
    let mut slot = OBSERVER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(prior) = slot.take().and_then(|weak| weak.upgrade()) {
        prior.active.store(false, Ordering::Release);
    }
    *slot = Some(Arc::downgrade(&observer));
    ACTIVE.store(true, Ordering::Release);
    observer
}

fn safe_method(method: &str) -> &'static str {
    match method {
        "GET" => "GET",
        "HEAD" => "HEAD",
        "POST" => "POST",
        "PUT" => "PUT",
        "PATCH" => "PATCH",
        "DELETE" => "DELETE",
        "OPTIONS" => "OPTIONS",
        "CONNECT" => "CONNECT",
        "TRACE" => "TRACE",
        _ => "OTHER",
    }
}

// Deliberately omit the entire path as it may contain secrets, not just query
// parameters. Reject ambiguous or non-HTTP input rather than copying it.
fn safe_origin(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return "<relative or invalid URL>".into();
    };
    let scheme = if scheme.eq_ignore_ascii_case("https") {
        "https"
    } else if scheme.eq_ignore_ascii_case("http") {
        "http"
    } else {
        return "<non-HTTP URL>".into();
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('\\') {
        return "<invalid HTTP origin>".into();
    }
    let host = authority.rsplit('@').next().unwrap_or_default();
    if host.is_empty()
        || host.len() > 253
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']'))
    {
        return "<invalid HTTP origin>".into();
    }
    let valid = if host.starts_with('[') {
        host.split_once(']').is_some_and(|(address, tail)| {
            address[1..].parse::<std::net::Ipv6Addr>().is_ok()
                && (tail.is_empty()
                    || tail
                        .strip_prefix(':')
                        .is_some_and(|port| port.parse::<u16>().is_ok()))
        })
    } else {
        let (name, port) = host
            .split_once(':')
            .map_or((host, None), |(name, port)| (name, Some(port)));
        !name.is_empty()
            && !name.contains(['[', ']'])
            && port.is_none_or(|port| port.parse::<u16>().is_ok())
    };
    if !valid {
        return "<invalid HTTP origin>".into();
    }
    format!("{scheme}://{}", host.to_ascii_lowercase())
}

// Parse only bounded, unambiguous absolute HTTP URLs. Keep the raw escaped
// spelling (never percent-decode), split before copying, and omit details for
// malformed input. A query component without '=' is still a name per URL
// query conventions. Do not reconstruct a URL containing values.
fn local_route(url: &str, origin: &str) -> Option<LocalHttpRoute> {
    if origin.starts_with('<')
        || url.len() > 16 * 1024
        || url
            .bytes()
            .any(|b| b.is_ascii_control() || b == b' ' || b == b'\\')
    {
        return None;
    }
    let (_, rest) = url.split_once("://")?;
    let suffix = &rest[rest.find(['/', '?', '#']).unwrap_or(rest.len())..];
    let (before_fragment, _) = suffix.split_once('#').unwrap_or((suffix, ""));
    let (path, query) = before_fragment
        .split_once('?')
        .unwrap_or((before_fragment, ""));
    let path = if path.is_empty() { "/" } else { path };
    // ASCII URL characters only. Reject ambiguous delimiters and control
    // sequences rather than normalizing them into display strings.
    if !path.starts_with('/') || !path.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    let path = path.chars().take(512).collect();
    let query_names = query
        .split('&')
        .filter_map(|component| {
            let name = component
                .split_once('=')
                .map_or(component, |(name, _)| name);
            (!name.is_empty()
                && name.len() <= 32
                && name.bytes().all(|b| {
                    b.is_ascii_alphanumeric()
                        || matches!(b, b'-' | b'_' | b'.' | b'~' | b'%' | b'+' | b'[' | b']')
                }))
            .then(|| name.to_owned())
        })
        .take(16)
        .collect();
    Some(LocalHttpRoute { path, query_names })
}

fn headers<'a>(event: &mut HttpObservation, names: impl IntoIterator<Item = &'a str>) {
    for name in names {
        if name.eq_ignore_ascii_case("authorization") {
            event.authorization = true;
        } else if name.eq_ignore_ascii_case("proxy-authorization") {
            event.proxy_authorization = true;
        } else if name.eq_ignore_ascii_case("cookie") {
            event.cookie = true;
        } else if name.eq_ignore_ascii_case("set-cookie") {
            event.set_cookie = true;
        } else {
            event.other_headers = event.other_headers.saturating_add(1);
        }
    }
}

pub(super) struct Trace {
    observer: Arc<Observer>,
    event: Option<HttpObservation>,
    route: Option<LocalHttpRoute>,
    start: Instant,
}

pub(super) fn is_active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

pub(super) fn begin<'a>(
    scope: HttpScope,
    method: &str,
    url: &str,
    names: impl IntoIterator<Item = &'a str>,
) -> Option<Trace> {
    if !is_active() {
        return None;
    }
    // Snapshot the current observer, then release the tiny lock before
    // parsing, allocating or calling it. A concurrent request must not
    // disappear merely because another thread was taking its snapshot.
    let observer = OBSERVER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()?
        .upgrade()?;
    if !observer.active.load(Ordering::Acquire) {
        return None;
    }
    let mut event = HttpObservation {
        id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
        scope,
        method: safe_method(method).into(),
        origin: safe_origin(url),
        authorization: false,
        proxy_authorization: false,
        cookie: false,
        set_cookie: false,
        other_headers: 0,
        phase: HttpPhase::Pending,
        status: None,
        received_bytes: None,
        elapsed_us: None,
    };
    let route = observer
        .local
        .then(|| local_route(url, &event.origin))
        .flatten();
    headers(&mut event, names);
    let start = Instant::now();
    observer.emit(event.clone(), route.as_ref());
    Some(Trace {
        observer,
        event: Some(event),
        route,
        start,
    })
}

impl Trace {
    pub(super) fn response<'a>(&mut self, status: u16, names: impl IntoIterator<Item = &'a str>) {
        if let Some(event) = &mut self.event {
            // Only valid HTTP status numbers are recorded.
            event.status = (100..=599).contains(&status).then_some(status);
            headers(event, names);
        }
    }
    pub(super) fn received(&mut self, bytes: u64) {
        if let Some(event) = &mut self.event {
            event.received_bytes = Some(event.received_bytes.unwrap_or(0).saturating_add(bytes));
        }
    }
    fn emit_terminal(&mut self, phase: HttpPhase) {
        if let Some(mut event) = self.event.take() {
            event.phase = phase;
            event.elapsed_us = Some(
                self.start
                    .elapsed()
                    .as_micros()
                    .try_into()
                    .unwrap_or(u64::MAX),
            );
            self.observer.emit(event, self.route.as_ref());
        }
    }
    pub(super) fn finish(mut self, completed: bool) {
        self.emit_terminal(if completed {
            HttpPhase::Completed
        } else {
            HttpPhase::Failed
        });
    }
}

impl Drop for Trace {
    fn drop(&mut self) {
        self.emit_terminal(HttpPhase::Cancelled);
    }
}
