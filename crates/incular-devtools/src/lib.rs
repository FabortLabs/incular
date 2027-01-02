//! Target-side DevTools agent.
//!
//! Owns the localhost WebSocket server, discovery registration, session
//! authentication, and the bounded queues that move telemetry between the
//! application's UI thread and connected DevTools clients. The UI thread
//! never blocks on network IO: it uses `try_send` and counts drops.

#![warn(missing_docs)]

#[cfg(all(target_arch = "wasm32", not(debug_assertions)))]
compile_error!("Browser DevTools requires a debug build");

pub mod app_diagnostics;
#[cfg(any(target_os = "macos", target_os = "ios"))]
mod apple_memory;
mod automation_errors;
pub mod commands;
#[cfg(not(target_arch = "wasm32"))]
pub mod discovery;
#[cfg(not(target_arch = "wasm32"))]
pub mod mobile;
#[cfg(all(feature = "preview-discovery", not(target_arch = "wasm32")))]
pub mod preview_browser;
#[cfg(not(target_arch = "wasm32"))]
pub mod preview_changes;
#[cfg(not(target_arch = "wasm32"))]
pub mod preview_codegen;
#[cfg(not(target_arch = "wasm32"))]
pub mod preview_connection_info;
#[cfg(not(target_arch = "wasm32"))]
pub mod preview_dependencies;
#[cfg(all(feature = "preview-discovery", not(target_arch = "wasm32")))]
pub mod preview_discovery;
#[cfg(not(target_arch = "wasm32"))]
pub mod preview_execution;
#[cfg(not(target_arch = "wasm32"))]
pub mod preview_gitignore;
#[cfg(not(target_arch = "wasm32"))]
pub mod preview_host_control;
#[cfg(not(target_arch = "wasm32"))]
pub mod preview_ide;
#[cfg(not(target_arch = "wasm32"))]
pub mod preview_manifest;
#[cfg(not(target_arch = "wasm32"))]
pub mod preview_preferences;
#[cfg(not(target_arch = "wasm32"))]
pub mod preview_preferences_service;
#[cfg(not(target_arch = "wasm32"))]
pub mod preview_project;
#[cfg(not(target_arch = "wasm32"))]
pub mod preview_reload;
#[cfg(all(feature = "preview-discovery", not(target_arch = "wasm32")))]
pub mod preview_source_scaffold;
#[cfg(all(feature = "preview-watch", not(target_arch = "wasm32")))]
pub mod preview_watcher;
#[cfg(not(target_arch = "wasm32"))]
pub mod preview_web_build;
#[cfg(not(target_arch = "wasm32"))]
pub mod preview_web_bundle;
#[cfg(all(feature = "preview-discovery", not(target_arch = "wasm32")))]
pub mod preview_web_host;
#[cfg(not(target_arch = "wasm32"))]
pub mod preview_web_server;
#[cfg(all(feature = "preview-watch", not(target_arch = "wasm32")))]
pub mod preview_workspace_topology;
#[cfg(target_arch = "wasm32")]
pub mod relay;
pub mod session;

#[cfg(not(target_arch = "wasm32"))]
pub use preview_preferences::PreviewPreferences;

use incular_devtools_protocol::{
    ErrorCode, Hello, Message, PROTOCOL_VERSION, ResponsePayload, TargetEvent, TargetInfo,
};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const COMMAND_QUEUE_CAPACITY: usize = 256;
const TELEMETRY_QUEUE_CAPACITY: usize = 1024;
const COMMAND_PAYLOAD_BUDGET: usize = 4 * 1024 * 1024;
const RESPONSE_PAYLOAD_BUDGET: usize = 32 * 1024 * 1024;
const TELEMETRY_PAYLOAD_BUDGET: usize = 16 * 1024 * 1024;

#[derive(Debug)]
pub(crate) struct BytePermit {
    used: Arc<AtomicUsize>,
    bytes: usize,
}

impl BytePermit {
    pub(crate) fn try_acquire(used: &Arc<AtomicUsize>, bytes: usize, limit: usize) -> Option<Self> {
        used.try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
            current.checked_add(bytes).filter(|next| *next <= limit)
        })
        .ok()?;
        Some(Self {
            used: Arc::clone(used),
            bytes,
        })
    }
}

impl Drop for BytePermit {
    fn drop(&mut self) {
        self.used.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}

/// Counts serialized bytes without allocating the payload.
struct ByteCounter(usize);

impl std::io::Write for ByteCounter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 += buf.len();
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub(crate) struct BudgetedTelemetry {
    event: TargetEvent,
    _permit: BytePermit,
}

/// Events queued by the UI thread for delivery to DevTools. Bounded: a slow
/// client causes drops (reported via `DroppedTelemetry`), never blocking.
#[derive(Clone)]
pub struct TelemetryQueue {
    inner: tokio::sync::mpsc::Sender<BudgetedTelemetry>,
    dropped: Arc<AtomicU64>,
    payload_bytes: Arc<AtomicUsize>,
    automation_errors: Arc<automation_errors::ErrorRing>,
}
impl TelemetryQueue {
    /// Moves up to `budget` queued application log records (see
    /// `incular_runtime::log`) into telemetry as `Log` events, preceded by a
    /// warning when records were dropped. Returns the records forwarded.
    pub fn forward_app_logs(&self, budget: usize) -> usize {
        let batch = incular_runtime::drain_logs(budget);
        if batch.dropped > 0 {
            let _ = self.try_push(TargetEvent::Log {
                level: "warn".into(),
                target: "incular::devtools".into(),
                message: format!("{} application log records dropped", batch.dropped),
            });
        }
        let forwarded = batch.records.len();
        for record in batch.records {
            let _ = self.try_push(TargetEvent::Log {
                level: record.level.as_str().into(),
                target: record.target,
                message: record.message,
            });
        }
        forwarded
    }

    /// Drains the bounded redacted error history since its last read.
    #[must_use]
    pub fn take_automation_errors(
        &self,
    ) -> incular_devtools_protocol::automation::AutomationErrors {
        self.automation_errors.drain()
    }

    pub(crate) fn record_automation_error(&self, summary: &str) {
        self.automation_errors.record(summary);
    }

    /// Non-blocking push used by the UI thread. A full bounded queue counts
    /// a drop; DevTools receives periodic `DroppedTelemetry` accounting.
    #[must_use]
    pub fn try_push(&self, event: TargetEvent) -> bool {
        if matches!(&event, TargetEvent::Log { level, .. } if level.eq_ignore_ascii_case("error")) {
            self.record_automation_error("Application logged an error (raw message withheld).");
        }
        self.try_push_unobserved(event)
    }

    // Tracing records its safe callsite/metadata explicitly before transport
    // admission, so do not also count it as an opaque Log error.
    fn try_push_unobserved(&self, event: TargetEvent) -> bool {
        let mut counter = ByteCounter(0);
        let Some(bytes) = serde_json::to_writer(&mut counter, &event)
            .ok()
            .map(|()| counter.0)
        else {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return false;
        };
        let Some(permit) =
            BytePermit::try_acquire(&self.payload_bytes, bytes, TELEMETRY_PAYLOAD_BUDGET)
        else {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return false;
        };
        if self
            .inner
            .try_send(BudgetedTelemetry {
                event,
                _permit: permit,
            })
            .is_err()
        {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            false
        } else {
            true
        }
    }
    /// Returns the cumulative number of telemetry events rejected by the
    /// bounded queue or aggregate byte budget.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

/// Commands waiting for the UI thread. The runner drains this every frame;
/// it must never block.
pub struct CommandPump {
    state: Mutex<CommandPumpState>,
    wake_pending: Arc<std::sync::atomic::AtomicBool>,
    session_cleanup_pending: Arc<std::sync::atomic::AtomicBool>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

struct CommandPumpState {
    receiver: std::sync::mpsc::Receiver<commands::UiCommand>,
    prefetched: Option<commands::UiCommand>,
}
impl CommandPump {
    /// Removes the next admitted UI command without blocking the UI thread.
    pub fn try_next(&self) -> Option<commands::UiCommand> {
        let mut state = self.state.lock().ok()?;
        state
            .prefetched
            .take()
            .or_else(|| state.receiver.try_recv().ok())
    }

    /// Acknowledges the current coalesced wake and reports whether work remains.
    #[must_use]
    pub fn acknowledge_wake(&self) -> bool {
        self.wake_pending.store(false, Ordering::Release);
        let mut state = match self.state.lock() {
            Ok(state) => state,
            Err(_) => return false,
        };
        if state.prefetched.is_none() {
            state.prefetched = state.receiver.try_recv().ok();
        }
        let pending = state.prefetched.is_some();
        drop(state);
        if pending {
            self.request_wake();
        }
        pending
    }

    /// Consumes a pending session-cleanup request before normal commands run.
    #[must_use]
    pub fn take_session_cleanup(&self) -> bool {
        self.session_cleanup_pending.swap(false, Ordering::AcqRel)
    }

    fn request_wake(&self) {
        if !self.wake_pending.swap(true, Ordering::AcqRel) {
            (self.wake)();
        }
    }
}

/// Handle held by the platform adapter while the target is running.
pub struct AgentHandle {
    /// Bounded telemetry admission handle owned by the desktop integration.
    pub telemetry: TelemetryQueue,
    /// Bounded UI-command pump serviced from the native event loop.
    pub commands: Arc<CommandPump>,
    shutdown: Arc<std::sync::atomic::AtomicBool>,
    shutdown_notify: Arc<tokio::sync::Notify>,
    stopped: Arc<std::sync::atomic::AtomicBool>,
    stopped_notify: Arc<tokio::sync::Notify>,
    diagnostics: Arc<app_diagnostics::CaptureControl>,
    #[cfg(not(target_arch = "wasm32"))]
    _registration: Option<discovery::DiscoveryRegistration>,
    _framework_error_observer: incular_runtime::error_diagnostics::FrameworkErrorObserver,
}
impl AgentHandle {
    /// Enable or disable app HTTP and tracing capture without restarting the
    /// transport. The default is on when DevTools is launched. In-flight
    /// observations from a disabled capture are no longer forwarded (an
    /// event already queued before the switch may still drain).
    pub fn set_diagnostics_enabled(&self, enabled: bool) {
        self.diagnostics.set_enabled(enabled);
    }

    /// Signals the agent to stop. Discovery ownership is released on drop.
    pub fn stop(&self) {
        if !self.shutdown.swap(true, Ordering::AcqRel) {
            // Exactly one accept/session task waits on this notification.
            // Retain a permit if stop races the transition into its next await.
            self.diagnostics.stop();
            self.shutdown_notify.notify_one();
        }
    }

    /// Whether the transport has finished stopping.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    /// Waits until the async accept/session task has fully stopped.
    pub async fn stopped(&self) {
        loop {
            if self.stopped.load(Ordering::Acquire) {
                return;
            }
            let notified = self.stopped_notify.notified();
            if self.stopped.load(Ordering::Acquire) {
                return;
            }
            notified.await;
        }
    }
}
impl Drop for AgentHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Failures that can occur before a DevTools target agent becomes discoverable.
#[derive(Debug, thiserror::Error)]
pub enum SpawnError {
    /// The loopback listener could not be bound.
    #[error("loopback bind failed: {0}")]
    Bind(std::io::Error),
    /// The bound listener's local address could not be queried.
    #[error("listener address failed: {0}")]
    ListenerAddress(std::io::Error),
    /// The listener could not be configured for nonblocking Tokio adoption.
    #[error("listener setup failed: {0}")]
    NonBlocking(std::io::Error),
    /// The operating system could not provide secure random bytes for authentication.
    #[error("secure session token generation failed")]
    Entropy,
    /// The per-user discovery record could not be registered.
    #[error("session discovery registration failed: {0}")]
    Discovery(std::io::Error),
}

/// Launches the DevTools transport on the application's established Tokio
/// runtime. The server remains isolated from retained UI state by its bounded
/// command/telemetry channels; it does not need (or create) a second runtime.
#[cfg(not(target_arch = "wasm32"))]
pub fn spawn(
    config: crate::session::SessionConfig,
    runtime: incular_runtime::TokioHandle,
    wake: Arc<dyn Fn() + Send + Sync>,
) -> Result<AgentHandle, SpawnError> {
    let std_listener = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(SpawnError::Bind)?;
    let port = std_listener
        .local_addr()
        .map_err(SpawnError::ListenerAddress)?
        .port();
    // Non-blocking so the agent thread's Tokio reactor can adopt it cleanly.
    std_listener
        .set_nonblocking(true)
        .map_err(SpawnError::NonBlocking)?;
    let token = session::generate_token().ok_or(SpawnError::Entropy)?;
    let app_name = config.app_name;

    let registration = discovery::register_session(discovery::DiscoveryFileEntry {
        pid: std::process::id(),
        app_name,
        port,
        auth_token: token.clone(),
        started_unix_ms: now_unix_ms(),
        protocol_version: PROTOCOL_VERSION,
    })
    .map_err(SpawnError::Discovery)?;

    let (mut agent, state, completion) = prepare_agent(wake);
    agent._registration = Some(registration);
    runtime.spawn(app_diagnostics::without_trace_capture(async move {
        let _completion = completion;
        session::serve(std_listener, token, state, false).await;
    }));
    Ok(agent)
}

/// Shared bounded UI bridge, independent of the network transport.
fn prepare_agent(
    wake: Arc<dyn Fn() + Send + Sync>,
) -> (AgentHandle, session::SessionState, session::StopCompletion) {
    let (command_sender, command_receiver) =
        std::sync::mpsc::sync_channel::<commands::UiCommand>(COMMAND_QUEUE_CAPACITY);
    let (telemetry_sender, telemetry_receiver) =
        tokio::sync::mpsc::channel::<BudgetedTelemetry>(TELEMETRY_QUEUE_CAPACITY);
    let dropped = Arc::new(AtomicU64::new(0));
    let command_payload_bytes = Arc::new(AtomicUsize::new(0));
    let response_payload_bytes = Arc::new(AtomicUsize::new(0));
    let telemetry_payload_bytes = Arc::new(AtomicUsize::new(0));
    let shutdown = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let shutdown_notify = Arc::new(tokio::sync::Notify::new());
    let stopped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stopped_notify = Arc::new(tokio::sync::Notify::new());
    let wake_pending = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let session_cleanup_pending = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let command_pump = Arc::new(CommandPump {
        state: Mutex::new(CommandPumpState {
            receiver: command_receiver,
            prefetched: None,
        }),
        wake_pending: wake_pending.clone(),
        session_cleanup_pending: session_cleanup_pending.clone(),
        wake: wake.clone(),
    });
    let telemetry = TelemetryQueue {
        inner: telemetry_sender,
        dropped: dropped.clone(),
        payload_bytes: telemetry_payload_bytes,
        automation_errors: Arc::default(),
    };
    let diagnostics = Arc::new(app_diagnostics::CaptureControl::new(&telemetry));
    let framework_error_observer =
        incular_runtime::error_diagnostics::FrameworkErrorObserver::install({
            let telemetry = telemetry.clone();
            move |site| {
                telemetry.record_automation_error(&format!(
                    "Framework error at {}:{} (details withheld)",
                    site.file, site.line
                ))
            }
        });
    let state = session::SessionState {
        command_sender,
        command_payload_bytes,
        response_payload_bytes,
        command_wake: wake,
        wake_pending,
        telemetry_receiver,
        dropped,
        shutdown: shutdown.clone(),
        shutdown_notify: shutdown_notify.clone(),
        session_cleanup_pending,
        diagnostics: diagnostics.clone(),
    };
    let completion = session::StopCompletion {
        stopped: stopped.clone(),
        notify: stopped_notify.clone(),
    };
    let agent = AgentHandle {
        telemetry,
        diagnostics,
        commands: command_pump,
        shutdown,
        shutdown_notify,
        stopped,
        stopped_notify,
        #[cfg(not(target_arch = "wasm32"))]
        _registration: None,
        _framework_error_observer: framework_error_observer,
    };
    (agent, state, completion)
}

#[cfg(not(target_arch = "wasm32"))]
fn now_unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

/// Builds the post-handshake [`TargetInfo`] payload.
pub fn target_info(
    framework_version: &str,
    windows: Vec<incular_devtools_protocol::WindowSummary>,
) -> TargetInfo {
    #[cfg(not(target_arch = "wasm32"))]
    let mobile_pid = mobile::host_pid();
    #[cfg(not(target_arch = "wasm32"))]
    let (pid, executable, platform) = (
        mobile_pid.unwrap_or_else(std::process::id),
        std::env::current_exe()
            .ok()
            .and_then(|path| path.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_default(),
        format!(
            "{} {}{}",
            std::env::consts::OS,
            std::env::consts::ARCH,
            if mobile_pid.is_some() {
                " (CLI session PID)"
            } else {
                ""
            }
        ),
    );
    #[cfg(target_arch = "wasm32")]
    let (pid, executable, platform) = relay::target_identity();
    TargetInfo {
        protocol_version: PROTOCOL_VERSION,
        framework_version: framework_version.to_owned(),
        pid,
        executable,
        platform,
        windows,
    }
}

/// Wraps a payload as a successful response frame.
pub fn ok_response(request_id: u64, payload: ResponsePayload) -> Message {
    Message::Response {
        request_id,
        payload: Ok(payload),
    }
}

/// Wraps an error code as a rejection response frame.
pub fn error_response(request_id: u64, code: ErrorCode) -> Message {
    Message::Response {
        request_id,
        payload: Err(code),
    }
}

/// Validates a DevTools hello against this target's token.
pub fn validate_hello(hello: &Hello, expected_token: &str) -> Result<(), ErrorCode> {
    crate::session::validate(hello, expected_token)
}

/// Current process RSS in MiB, obtained without retaining a `sysinfo`
/// snapshot or sampling unrelated processes. Zero where
/// [`process_memory`] cannot measure it.
#[must_use]
pub fn process_rss_mb() -> usize {
    (process_memory().resident_bytes / (1024 * 1024)) as usize
}

/// Private, resident and peak resident bytes of this process, read from the
/// operating system without sampling other processes. Heap and GPU fields
/// stay unset: the caller fills them from its allocator and renderer.
/// Platforms without an implementation here (the BSDs) report zeros.
#[must_use]
pub fn process_memory() -> incular_devtools_protocol::ProcessMemory {
    #[allow(unused_mut)]
    let mut memory = incular_devtools_protocol::ProcessMemory::default();
    #[cfg(any(target_os = "linux", target_os = "android"))]
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        let field = |name: &str| {
            status
                .lines()
                .find_map(|line| line.strip_prefix(name))
                .and_then(|value| value.split_whitespace().next())
                .and_then(|kilobytes| kilobytes.parse::<u64>().ok())
                .map_or(0, |kilobytes| kilobytes * 1024)
        };
        memory.resident_bytes = field("VmRSS:");
        memory.peak_resident_bytes = field("VmHWM:");
        memory.private_bytes = field("RssAnon:") + field("VmSwap:");
    }
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    if let Some(measured) = apple_memory::process_memory() {
        memory = measured;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        };
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        // SAFETY: the counters structure is plain data, zero is a valid
        // initial value, and the call writes at most `cb` bytes into it for
        // the pseudo-handle of this process.
        unsafe {
            let mut counters: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
            let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            counters.cb = size;
            let counters_pointer: *mut PROCESS_MEMORY_COUNTERS_EX = &mut counters;
            if K32GetProcessMemoryInfo(
                GetCurrentProcess(),
                counters_pointer.cast::<PROCESS_MEMORY_COUNTERS>(),
                size,
            ) != 0
            {
                memory.private_bytes = counters.PrivateUsage as u64;
                memory.resident_bytes = counters.WorkingSetSize as u64;
                memory.peak_resident_bytes = counters.PeakWorkingSetSize as u64;
            }
        }
    }
    memory
}
