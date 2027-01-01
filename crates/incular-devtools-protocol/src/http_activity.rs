//! Body-free app HTTP diagnostics carried by the protocol 6 ServiceEvent.
//! Older clients ignore the unknown kind instead of disconnecting.
use serde::{Deserialize, Serialize};

/// Kind of the service event whose JSON is an `HttpActivity`.
pub const HTTP_ACTIVITY_EVENT: &str = "incular.http.activity";
/// Authenticated service extension: optional `enabled=true|false`, returning
/// a JSON object containing the current `enabled` Boolean.
pub const APP_DIAGNOSTICS_CAPTURE: &str = "incular.appDiagnostics.capture";
/// Maximum encoded event size accepted by the UI (the target produces much less).
pub const MAX_HTTP_ACTIVITY_JSON: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HttpPhase {
    Pending,
    Completed,
    Failed,
    Cancelled,
}

/// Distinguishes a real transport attempt from a logical request handed
/// to an injected adapter, which may have its own cache or redirects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HttpScope {
    #[default]
    NetworkAttempt,
    AdapterRequest,
}

/// Full snapshot for one request, so a dropped start event cannot make
/// the corresponding completion unrecognizable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpActivity {
    pub id: u64,
    #[serde(default)]
    pub scope: HttpScope,
    pub method: String,
    pub origin: String,
    pub authorization: bool,
    pub proxy_authorization: bool,
    pub cookie: bool,
    pub set_cookie: bool,
    pub other_headers: u32,
    pub phase: HttpPhase,
    pub status: Option<u16>,
    pub received_bytes: Option<u64>,
    pub elapsed_us: Option<u64>,
}

impl HttpActivity {
    /// Defense in depth: accept only the body-free, origin-only wire schema.
    #[must_use]
    pub fn valid(&self) -> bool {
        matches!(
            self.method.as_str(),
            "GET"
                | "HEAD"
                | "POST"
                | "PUT"
                | "PATCH"
                | "DELETE"
                | "OPTIONS"
                | "CONNECT"
                | "TRACE"
                | "OTHER"
        ) && valid_origin(&self.origin)
            && self
                .status
                .is_none_or(|status| (100..=599).contains(&status))
            && (self.phase == HttpPhase::Pending) == self.elapsed_us.is_none()
    }

    /// Whether the row represents failure, cancellation or an HTTP error status.
    #[must_use]
    pub fn failed(&self) -> bool {
        matches!(self.phase, HttpPhase::Failed | HttpPhase::Cancelled)
            || self.status.is_some_and(|status| status >= 400)
    }
}

fn valid_origin(origin: &str) -> bool {
    if matches!(
        origin,
        "<relative or invalid URL>" | "<non-HTTP URL>" | "<invalid HTTP origin>"
    ) {
        return true;
    }
    let Some(host) = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))
    else {
        return false;
    };
    if host.is_empty()
        || host.len() > 253
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']'))
    {
        return false;
    }
    if host.starts_with('[') {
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
    }
}
