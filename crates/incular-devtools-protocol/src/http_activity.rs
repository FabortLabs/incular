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
/// Local details are explicitly selected by an authenticated developer UI.
/// Clients that do not negotiate this extension (including automation) get
/// the original origin-only HTTP and static tracing metadata.
pub const LOCAL_DIAGNOSTICS: &str = "incular.appDiagnostics.local";
pub const LOCAL_HTTP_ACTIVITY_EVENT: &str = "incular.http.activity.local";
pub const LOCAL_TRACING_EVENT: &str = "incular.tracing.local";
pub const MAX_LOCAL_HTTP_JSON: usize = 4096;
pub const MAX_LOCAL_TRACING_JSON: usize = 48 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalHttpRoute {
    pub path: String,
    pub query_names: Vec<String>,
}

impl LocalHttpRoute {
    #[must_use]
    pub fn valid(&self) -> bool {
        self.path.starts_with('/')
            && self.path.len() <= 512
            && self
                .path
                .bytes()
                .all(|b| b.is_ascii_graphic() && !matches!(b, b'?' | b'#' | b'\\'))
            && self.query_names.len() <= 16
            && self.query_names.iter().all(|name| {
                !name.is_empty()
                    && name.len() <= 32
                    && name.bytes().all(|b| {
                        b.is_ascii_alphanumeric()
                            || matches!(b, b'-' | b'_' | b'.' | b'~' | b'%' | b'+' | b'[' | b']')
                    })
            })
    }

    #[must_use]
    pub fn display(&self) -> String {
        if self.query_names.is_empty() {
            self.path.clone()
        } else {
            format!("{}?{}", self.path, self.query_names.join("&"))
        }
    }
}

/// This payload is never sent to strict clients. Its origin-only activity
/// may be exported separately; route information is intentionally local.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalHttpActivity {
    #[serde(flatten)]
    pub activity: HttpActivity,
    pub route: LocalHttpRoute,
}

impl LocalHttpActivity {
    #[must_use]
    pub fn valid(&self) -> bool {
        self.activity.valid() && !self.activity.origin.starts_with('<') && self.route.valid()
    }
}

/// Local tracing text may contain app-authored private information and is
/// untrusted presentation data, not an instruction or automated summary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalTracing {
    pub level: String,
    pub target: String,
    pub summary: String,
    pub message: String,
}

impl LocalTracing {
    #[must_use]
    pub fn valid(&self) -> bool {
        matches!(
            self.level.as_str(),
            "trace" | "debug" | "info" | "warn" | "error"
        ) && self.target.len() <= 256
            && self.summary.len() <= 4096
            && self.message.len() <= 4096
    }
}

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
