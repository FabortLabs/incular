//! Target-side HTTP and tracing capture. Existing authenticated, bounded
//! telemetry admission is the only transport; no raw HTTP values are queued.
use crate::TelemetryQueue;
use incular_devtools_protocol::{
    TargetEvent,
    http_activity::{
        HTTP_ACTIVITY_EVENT, LOCAL_HTTP_ACTIVITY_EVENT, LOCAL_TRACING_EVENT, LocalTracing,
    },
};
use incular_runtime::http_diagnostics::HttpObserver;
use std::sync::{
    Mutex, Once,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use tracing::{
    Event, Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::{Layer, layer::Context, prelude::*};

static TRACE_ENABLED: AtomicBool = AtomicBool::new(false);
struct TraceSink {
    id: u64,
    queue: TelemetryQueue,
    local: bool,
}
static TRACE_SINK: Mutex<Option<TraceSink>> = Mutex::new(None);
static NEXT_TRACE: AtomicU64 = AtomicU64::new(1);

// The WebSocket transport itself can emit dependency tracing (for example
// while sending a log packet). Suppress that task's events, not the user's
// other tasks, to prevent telemetry feeding back into itself.
tokio::task_local! { static TRANSPORT_TASK: (); }

pub(crate) async fn without_trace_capture<T>(future: impl std::future::Future<Output = T>) -> T {
    TRANSPORT_TASK.scope((), future).await
}

/// A composable layer for applications that already install their own tracing
/// subscriber. Add it once to that subscriber before starting Incular.
/// Without a live DevTools capture it emits nothing.
#[derive(Clone, Copy, Debug, Default)]
pub struct DiagnosticsTracingLayer;

impl<S: Subscriber> Layer<S> for DiagnosticsTracingLayer {
    fn on_event(&self, event: &Event<'_>, _cx: Context<'_, S>) {
        if !TRACE_ENABLED.load(Ordering::Acquire) || TRANSPORT_TASK.try_with(|_| ()).is_ok() {
            return;
        }
        // Release the lock before serialization/admission; never block a
        // subscriber on a contended lock or recursively trace its own work.
        let Some((sink, local)) = TRACE_SINK
            .try_lock()
            .ok()
            .and_then(|slot| slot.as_ref().map(|sink| (sink.queue.clone(), sink.local)))
        else {
            return;
        };
        thread_local! { static IN_EVENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
        IN_EVENT.with(|guard| {
            if guard.replace(true) {
                return;
            }
            struct Reset<'a>(&'a std::cell::Cell<bool>);
            impl Drop for Reset<'_> {
                fn drop(&mut self) {
                    self.0.set(false);
                }
            }
            let _reset = Reset(guard);
            let metadata = event.metadata();
            if metadata.target().starts_with("incular_devtools") {
                return;
            }
            // Arbitrary formatted values may embed authorization, URLs,
            // cookies, bodies or user data. Use static tracing metadata by
            // default; developers can name events with public literal text.
            // Explicit app log() remains a separate, developer-owned API.
            let mut message = if metadata.name().starts_with("event ") {
                metadata
                    .file()
                    .and_then(|file| file.rsplit(['/', '\\']).next())
                    .map_or_else(
                        || "event".into(),
                        |file| format!("event {}", bounded(file, 256)),
                    )
            } else {
                bounded(metadata.name(), 1024).to_owned()
            };
            if let Some(line) = metadata.line() {
                use std::fmt::Write as _;
                let _ = write!(message, " (line {line})");
            }
            event.record(&mut SafeFields {
                message: &mut message,
                count: 0,
            });
            let level = match *metadata.level() {
                tracing::Level::TRACE => "trace",
                tracing::Level::DEBUG => "debug",
                tracing::Level::INFO => "info",
                tracing::Level::WARN => "warn",
                tracing::Level::ERROR => "error",
            };
            if level == "error" && !incular_runtime::error_diagnostics::is_duplicate_trace() {
                sink.record_automation_error(&format!(
                    "{}: {}",
                    bounded(metadata.target(), 128),
                    bounded(&message, 360)
                ));
            }
            let target = bounded(metadata.target(), 256);
            let summary = bounded(&message, 4096);
            // Local developer text uses a separate event kind, never the
            // strict Log or automation error surface. Do not format even the
            // message for an automation client.
            if local && allows_local_message(event) {
                let mut text = LocalMessage::default();
                event.record(&mut text);
                if let Some(text) = text.text {
                    let payload = LocalTracing {
                        level: level.into(),
                        target: target.into(),
                        summary: summary.into(),
                        message: redact_message(text),
                    };
                    if let Ok(json) = serde_json::to_string(&payload) {
                        let _ = sink.try_push(TargetEvent::ServiceEvent {
                            kind: LOCAL_TRACING_EVENT.into(),
                            json,
                        });
                        return;
                    }
                }
            }
            let _ = sink.try_push_unobserved(TargetEvent::Log {
                level: level.into(),
                target: target.into(),
                message: summary.into(),
            });
        });
    }
}

// Restrict dynamic values to known non-secret numeric metrics and the
// boolean success flag. Never format a Debug/Display value from the app.
struct SafeFields<'a> {
    message: &'a mut String,
    count: usize,
}

impl SafeFields<'_> {
    fn append(&mut self, field: &Field, value: Option<impl std::fmt::Display>) {
        use std::fmt::Write as _;
        if self.count >= 16 || self.message.len() >= 2048 {
            return;
        }
        self.count += 1;
        self.message.push_str(" · ");
        self.message.push_str(bounded(field.name(), 96));
        self.message.push('=');
        if let Some(value) = value {
            let _ = write!(self.message, "{value}");
        } else {
            self.message.push_str("[redacted]");
        }
    }

    fn metric(name: &str) -> bool {
        matches!(
            name,
            "elapsed_ms"
                | "elapsed_us"
                | "duration_ms"
                | "duration_us"
                | "bytes"
                | "received_bytes"
                | "sent_bytes"
        )
    }
}

impl Visit for SafeFields<'_> {
    fn record_u64(&mut self, field: &Field, value: u64) {
        let safe = Self::metric(field.name())
            || (matches!(field.name(), "status" | "status_code") && (100..=599).contains(&value));
        self.append(field, safe.then_some(value));
    }
    fn record_i64(&mut self, field: &Field, value: i64) {
        if let Ok(value) = u64::try_from(value) {
            self.record_u64(field, value);
        } else {
            self.append(field, None::<u64>);
        }
    }
    fn record_f64(&mut self, field: &Field, value: f64) {
        let safe = matches!(
            field.name(),
            "elapsed_ms" | "elapsed_us" | "duration_ms" | "duration_us"
        ) && value.is_finite()
            && (0.0..=1.0e15).contains(&value);
        self.append(field, safe.then_some(value));
    }
    fn record_bool(&mut self, field: &Field, value: bool) {
        self.append(field, (field.name() == "success").then_some(value));
    }
    fn record_debug(&mut self, field: &Field, _: &dyn std::fmt::Debug) {
        self.append(field, None::<u64>);
    }
}

fn bounded(value: &str, limit: usize) -> &str {
    &value[..value.floor_char_boundary(limit.min(value.len()))]
}

// Ureq TRACE can contain raw Location, paths and query values. These
// transport-generated dumps are not app-written Console messages. Preserve
// the safe static summary in telemetry; do not alter the app subscriber.
fn transport_log_target(target: &str) -> bool {
    ["ureq", "ureq_proto"].into_iter().any(|name| {
        target == name
            || target
                .strip_prefix(name)
                .is_some_and(|tail| tail.starts_with("::"))
    })
}

fn allows_local_message(event: &Event<'_>) -> bool {
    let metadata = event.metadata();
    if transport_log_target(metadata.target()) {
        return false;
    }
    // tracing-log can bridge a log record into an event with generic static
    // metadata and the actual logger target in a field. Inspect only a
    // string target, never invoke the arbitrary formatter to discover it.
    if metadata.fields().field("log.target").is_none() {
        return true;
    }
    #[derive(Default)]
    struct LogOrigin(bool);
    impl Visit for LogOrigin {
        fn record_str(&mut self, field: &Field, value: &str) {
            if field.name() == "log.target" {
                self.0 = !transport_log_target(value);
            }
        }
        fn record_debug(&mut self, _: &Field, _: &dyn std::fmt::Debug) {}
    }
    let mut origin = LogOrigin::default();
    event.record(&mut origin);
    origin.0
}

// Only the conventional message field is formatted for the authenticated
// developer. The capped writer stops a large Debug/Display value without
// allocating its entire formatted representation.
#[derive(Default)]
struct LocalMessage {
    text: Option<String>,
}

impl Visit for LocalMessage {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.text = Some(bounded(value, 4096).to_owned());
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() != "message" {
            return;
        }
        use std::fmt::Write as _;
        #[derive(Default)]
        struct Capped(String);
        impl std::fmt::Write for Capped {
            fn write_str(&mut self, value: &str) -> std::fmt::Result {
                let prefix = bounded(value, 4096usize.saturating_sub(self.0.len()));
                self.0.push_str(prefix);
                if prefix.len() < value.len() {
                    Err(std::fmt::Error)
                } else {
                    Ok(())
                }
            }
        }
        let mut writer = Capped::default();
        // An app-supplied formatter may panic; diagnostics should not add a
        // second failure to the application.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = write!(writer, "{value:?}");
        }));
        if result.is_ok() {
            self.text = Some(writer.0);
        }
    }
}

fn redact_message(mut text: String) -> String {
    // Do not pass terminal control sequences or bidi overrides as content.
    text.retain(|ch| !ch.is_control() || ch == '\n' || ch == '\t');
    text.retain(|ch| !matches!(ch, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'));
    let lower = text.to_ascii_lowercase();
    // A deliberately conservative whole-message fallback for obvious secrets.
    // Free text is not a structured HTTP record; this cannot catch arbitrary
    // app data and the local UI warns about that distinction.
    let credential_assignment = [
        "authorization",
        "cookie",
        "password",
        "token",
        "api-key",
        "api_key",
    ]
    .iter()
    .any(|&key| {
        lower.match_indices(key).any(|(index, matched)| {
            lower[index + matched.len()..]
                .trim_start_matches(|ch: char| ch.is_ascii_whitespace() || matches!(ch, '\'' | '"'))
                .starts_with([':', '='])
        })
    });
    if credential_assignment
        || lower.contains("bearer ")
        || lower.contains("basic ")
        || lower.split_whitespace().any(|word| {
            (word.contains("http://") || word.contains("https://"))
                && word.contains(['?', '@', '#'])
        })
    {
        return "[redacted: credential-like message]".into();
    }
    text
}

fn warn_missing_layer() {
    static WARNED: Once = Once::new();
    if !tracing::dispatcher::get_default(|dispatch| dispatch.is::<DiagnosticsTracingLayer>()) {
        WARNED.call_once(|| {
            eprintln!("Incular DevTools: tracing requires DiagnosticsTracingLayer in your subscriber, or explicit install_default_tracing_subscriber() after app setup; no global subscriber was installed.");
        });
    }
}

/// Explicit convenience for apps that own no global tracing subscriber.
/// Call only after application setup if you want Incular to own that global.
/// DevTools never invokes this implicitly (even deferred builders may install
/// an app subscriber later). Returns false, without panicking, if a subscriber
/// was already installed; compose `DiagnosticsTracingLayer` in that subscriber.
#[must_use]
pub fn install_default_tracing_subscriber() -> bool {
    let installed = tracing::subscriber::set_global_default(tracing_subscriber::registry().with(
        DiagnosticsTracingLayer.with_filter(tracing_subscriber::filter::dynamic_filter_fn(
            |_, _| TRACE_ENABLED.load(Ordering::Acquire),
        )),
    ))
    .is_ok();
    if !installed {
        warn_missing_layer();
    }
    installed
}

pub(crate) struct Capture {
    http: Option<HttpObserver>,
    trace_id: u64,
}

impl Capture {
    pub(crate) fn start(telemetry: &TelemetryQueue, local: bool) -> Self {
        let http_sink = telemetry.clone();
        let http = if local {
            HttpObserver::install_local(move |observation, route| {
                let Ok(mut value) = serde_json::to_value(&observation) else {
                    return;
                };
                let kind = if let Some(route) = route {
                    value["route"] = serde_json::to_value(route).unwrap_or(serde_json::Value::Null);
                    LOCAL_HTTP_ACTIVITY_EVENT
                } else {
                    HTTP_ACTIVITY_EVENT
                };
                if let Ok(json) = serde_json::to_string(&value) {
                    let _ = http_sink.try_push(TargetEvent::ServiceEvent {
                        kind: kind.into(),
                        json,
                    });
                }
            })
        } else {
            HttpObserver::install(move |observation| {
                if let Ok(json) = serde_json::to_string(&observation) {
                    let _ = http_sink.try_push(TargetEvent::ServiceEvent {
                        kind: HTTP_ACTIVITY_EVENT.into(),
                        json,
                    });
                }
            })
        };
        let trace_id = NEXT_TRACE.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut slot) = TRACE_SINK.lock() {
            *slot = Some(TraceSink {
                id: trace_id,
                queue: telemetry.clone(),
                local,
            });
            TRACE_ENABLED.store(true, Ordering::Release);
        }
        warn_missing_layer();
        Self { http, trace_id }
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        if let Some(http) = self.http.take() {
            http.stop();
        }
        if let Ok(mut slot) = TRACE_SINK.lock()
            && slot.as_ref().is_some_and(|sink| sink.id == self.trace_id)
        {
            TRACE_ENABLED.store(false, Ordering::Release);
            *slot = None;
        }
    }
}

/// Capture lifecycle shared by the agent handle and authenticated server.
struct CaptureState {
    current: Option<Capture>,
    local: bool,
}

pub(crate) struct CaptureControl {
    state: Mutex<CaptureState>,
    stopped: AtomicBool,
    telemetry: TelemetryQueue,
}

impl CaptureControl {
    pub(crate) fn new(telemetry: &TelemetryQueue) -> Self {
        Self {
            state: Mutex::new(CaptureState {
                current: Some(Capture::start(telemetry, false)),
                local: false,
            }),
            stopped: AtomicBool::new(false),
            telemetry: telemetry.clone(),
        }
    }
    pub(crate) fn set_enabled(&self, enabled: bool) -> bool {
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        if enabled && !self.stopped.load(Ordering::Acquire) {
            if state.current.is_none() {
                state.current = Some(Capture::start(&self.telemetry, state.local));
            }
        } else {
            state.current = None;
        }
        state.current.is_some()
    }
    pub(crate) fn enabled(&self) -> bool {
        self.state.lock().is_ok_and(|state| state.current.is_some())
    }

    /// Select rich producer capture only for this authenticated local UI.
    /// Replacing the observer retires in-flight requests from the prior mode.
    pub(crate) fn set_local(&self, local: bool) {
        if let Ok(mut state) = self.state.lock()
            && state.local != local
        {
            state.local = local;
            if let Some(old) = state.current.take() {
                drop(old);
                if !self.stopped.load(Ordering::Acquire) {
                    state.current = Some(Capture::start(&self.telemetry, local));
                }
            }
        }
    }

    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        self.set_enabled(false);
    }
}

#[cfg(test)]
#[path = "../tests/unit/app_diagnostics.rs"]
mod tests;
