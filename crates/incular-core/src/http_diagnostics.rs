//! Opt-in, body-free HTTP diagnostics shared by HTTP adapters on every host.
//!
//! Instrument only actual requests, not cache hits or unrelated OS traffic.
//! The default observer receives a safe origin, known HTTP methods and
//! sensitive header presence; no raw values. A separate explicitly local
//! developer observer can request bounded path and query names.
use serde::{Deserialize, Serialize};

/// Lifecycle of one instrumented HTTP request.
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

/// Redacted metadata about an HTTP attempt. Header values and body data are
/// deliberately absent from the representation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpObservation {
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

/// Optional local developer route information. Paths and query *names* may
/// themselves contain private data; do not feed this to automated diagnostics,
/// a model or a shared report. Values, credentials and fragments are omitted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalHttpRoute {
    pub path: String,
    pub query_names: Vec<String>,
}

/// Support for observing diagnostics through the desktop DevTools transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteHttpDiagnostics {
    Supported,
    /// The current host has no target-side DevTools transport (or the
    /// `devtools` feature was not selected). Local observers are independent.
    Unsupported,
}

/// Whether the built-in desktop transport can be used on this target.
#[must_use]
pub const fn remote_http_diagnostics() -> RemoteHttpDiagnostics {
    if cfg!(all(
        feature = "http-diagnostics",
        any(
            target_os = "windows",
            target_os = "linux",
            target_os = "macos"
        )
    )) {
        RemoteHttpDiagnostics::Supported
    } else {
        RemoteHttpDiagnostics::Unsupported
    }
}

/// Ownership of the current observer. Dropping it disables further events,
/// including completion of requests that started while it was installed.
#[must_use]
pub struct HttpObserver {
    #[cfg(feature = "http-diagnostics")]
    inner: std::sync::Arc<enabled::Observer>,
}

impl HttpObserver {
    /// Install a process-wide observer; replaces and disables its predecessor.
    /// Calls run on the requesting thread and must return promptly, without
    /// panicking or reentering the same HTTP adapter.
    /// Returns None when compiled without the optional diagnostics feature.
    pub fn install(observer: impl Fn(HttpObservation) + Send + Sync + 'static) -> Option<Self> {
        #[cfg(feature = "http-diagnostics")]
        {
            Some(Self {
                inner: enabled::install(false, move |event, _| observer(event)),
            })
        }
        #[cfg(not(feature = "http-diagnostics"))]
        {
            let _ = observer;
            None
        }
    }
    /// Install an explicitly local developer observer. Only use this for
    /// authenticated local debugging. Like `install`, replaces the previous
    /// observer; the regular observation remains origin-only.
    pub fn install_local(
        observer: impl Fn(HttpObservation, Option<&LocalHttpRoute>) + Send + Sync + 'static,
    ) -> Option<Self> {
        #[cfg(feature = "http-diagnostics")]
        {
            Some(Self {
                inner: enabled::install(true, observer),
            })
        }
        #[cfg(not(feature = "http-diagnostics"))]
        {
            let _ = observer;
            None
        }
    }

    /// Immediately disable this observer (safe to call more than once).
    pub fn stop(&self) {
        #[cfg(feature = "http-diagnostics")]
        self.inner.stop();
    }
}

impl Drop for HttpObserver {
    fn drop(&mut self) {
        self.stop();
    }
}

/// A request observation, with completion exactly once. Dropping an
/// incomplete request reports cancellation without retaining an error string.
#[must_use]
#[derive(Default)]
pub struct HttpTrace {
    #[cfg(feature = "http-diagnostics")]
    inner: Option<enabled::Trace>,
}

impl HttpTrace {
    /// Whether adapters have any observer to consult. Use before extracting
    /// transport metadata or negotiating an injected adapter's trace policy.
    /// Feature-off builds fold this to false.
    #[inline]
    #[must_use]
    pub fn is_observing() -> bool {
        #[cfg(feature = "http-diagnostics")]
        {
            enabled::is_active()
        }
        #[cfg(not(feature = "http-diagnostics"))]
        {
            false
        }
    }

    /// Start an HTTP attempt. Only header *names* can enter diagnostics.
    /// No observer means no timestamp, allocation, parsing or iteration.
    #[inline]
    pub fn begin<'a>(method: &str, url: &str, headers: impl IntoIterator<Item = &'a str>) -> Self {
        Self::begin_scoped(HttpScope::NetworkAttempt, method, url, headers)
    }

    /// Observe a logical request to an injected adapter that may satisfy it
    /// from a cache or follow redirects. Do not call it a network attempt.
    #[inline]
    pub fn begin_adapter<'a>(
        method: &str,
        url: &str,
        headers: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        Self::begin_scoped(HttpScope::AdapterRequest, method, url, headers)
    }

    #[inline]
    fn begin_scoped<'a>(
        scope: HttpScope,
        method: &str,
        url: &str,
        headers: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        #[cfg(feature = "http-diagnostics")]
        {
            Self {
                inner: enabled::begin(scope, method, url, headers),
            }
        }
        #[cfg(not(feature = "http-diagnostics"))]
        {
            let _ = (scope, method, url, headers);
            Self {}
        }
    }
    /// Whether this request has an observer; adapters can avoid creating an
    /// instrumented response-body wrapper on the normal production path.
    #[inline]
    #[must_use]
    pub fn is_recording(&self) -> bool {
        #[cfg(feature = "http-diagnostics")]
        {
            self.inner.is_some()
        }
        #[cfg(not(feature = "http-diagnostics"))]
        {
            false
        }
    }
    /// Record response metadata as soon as it is known. This also supports
    /// response-only sensitive headers such as Set-Cookie.
    #[inline]
    pub fn response<'a>(&mut self, status: u16, headers: impl IntoIterator<Item = &'a str>) {
        #[cfg(feature = "http-diagnostics")]
        if let Some(trace) = &mut self.inner {
            trace.response(status, headers);
        }
        #[cfg(not(feature = "http-diagnostics"))]
        let _ = (status, headers);
    }
    /// Add the number of body bytes actually read; the body itself is never
    /// retained. Can be called repeatedly for streaming responses.
    #[inline]
    pub fn received(&mut self, bytes: u64) {
        #[cfg(feature = "http-diagnostics")]
        if let Some(trace) = &mut self.inner {
            trace.received(bytes);
        }
        #[cfg(not(feature = "http-diagnostics"))]
        let _ = bytes;
    }
    /// Finish the HTTP attempt; an HTTP error status is still a completed
    /// response. Use false for transport failure, not a non-2xx status alone.
    #[inline]
    pub fn finish(self, completed: bool) {
        #[cfg(feature = "http-diagnostics")]
        if let Some(trace) = self.inner {
            trace.finish(completed);
        }
        #[cfg(not(feature = "http-diagnostics"))]
        let _ = completed;
    }
}

#[cfg(feature = "http-diagnostics")]
mod enabled;
