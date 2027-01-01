//! Target-side HTTP and tracing capture. Existing authenticated, bounded
//! telemetry admission is the only transport; no raw HTTP values are queued.
use crate::TelemetryQueue;
use incular_devtools_protocol::{TargetEvent, http_activity::HTTP_ACTIVITY_EVENT};
use incular_runtime::http_diagnostics::HttpObserver;
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use tracing::{
    Event, Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::{Layer, layer::Context, prelude::*};

static TRACE_ENABLED: AtomicBool = AtomicBool::new(false);
static TRACE_SINK: Mutex<Option<(u64, TelemetryQueue)>> = Mutex::new(None);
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
        let Some(sink) = TRACE_SINK
            .try_lock()
            .ok()
            .and_then(|slot| slot.as_ref().map(|(_, sink)| sink.clone()))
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
            let _ = sink.try_push_unobserved(TargetEvent::Log {
                level: level.into(),
                target: bounded(metadata.target(), 256).into(),
                message: bounded(&message, 4096).into(),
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

/// Try installing the default privacy-filtered tracing subscriber; returns whether
/// it was installed by
/// DevTools. Existing application subscribers are never replaced: compose
/// `DiagnosticsTracingLayer` into them instead.
#[must_use]
pub fn automatic_tracing_installed() -> bool {
    static INSTALLED: OnceLock<bool> = OnceLock::new();
    *INSTALLED.get_or_init(|| {
        tracing::subscriber::set_global_default(tracing_subscriber::registry().with(
            DiagnosticsTracingLayer.with_filter(tracing_subscriber::filter::dynamic_filter_fn(
                |_, _| TRACE_ENABLED.load(Ordering::Acquire),
            )),
        ))
        .is_ok()
    })
}

pub(crate) struct Capture {
    http: Option<HttpObserver>,
    trace_id: u64,
}

impl Capture {
    pub(crate) fn start(telemetry: &TelemetryQueue) -> Self {
        let http_sink = telemetry.clone();
        let http = HttpObserver::install(move |observation| {
            if let Ok(json) = serde_json::to_string(&observation) {
                let _ = http_sink.try_push(TargetEvent::ServiceEvent {
                    kind: HTTP_ACTIVITY_EVENT.into(),
                    json,
                });
            }
        });
        let trace_id = NEXT_TRACE.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut slot) = TRACE_SINK.lock() {
            *slot = Some((trace_id, telemetry.clone()));
            TRACE_ENABLED.store(true, Ordering::Release);
        }
        let _ = automatic_tracing_installed();
        Self { http, trace_id }
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        if let Some(http) = self.http.take() {
            http.stop();
        }
        if let Ok(mut slot) = TRACE_SINK.lock()
            && slot.as_ref().is_some_and(|(id, _)| *id == self.trace_id)
        {
            TRACE_ENABLED.store(false, Ordering::Release);
            *slot = None;
        }
    }
}

/// Capture lifecycle shared by the agent handle and authenticated server.
pub(crate) struct CaptureControl {
    current: Mutex<Option<Capture>>,
    stopped: AtomicBool,
    telemetry: TelemetryQueue,
}

impl CaptureControl {
    pub(crate) fn new(telemetry: &TelemetryQueue) -> Self {
        Self {
            current: Mutex::new(Some(Capture::start(telemetry))),
            stopped: AtomicBool::new(false),
            telemetry: telemetry.clone(),
        }
    }
    pub(crate) fn set_enabled(&self, enabled: bool) -> bool {
        let Ok(mut current) = self.current.lock() else {
            return false;
        };
        if enabled && !self.stopped.load(Ordering::Acquire) {
            if current.is_none() {
                *current = Some(Capture::start(&self.telemetry));
            }
        } else {
            *current = None;
        }
        current.is_some()
    }
    pub(crate) fn enabled(&self) -> bool {
        self.current.lock().is_ok_and(|current| current.is_some())
    }
    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        self.set_enabled(false);
    }
}

#[cfg(test)]
#[path = "../tests/unit/app_diagnostics.rs"]
mod tests;
