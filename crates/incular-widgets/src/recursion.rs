use std::{
    backtrace::Backtrace,
    cell::{Cell, RefCell},
    fmt, fs,
    path::{Path, PathBuf},
    rc::Rc,
    time::{SystemTime, UNIX_EPOCH},
};

use incular_config::Constraints;
use incular_core::{
    Offset, Size,
    input::{
        Code, ImeEvent, InputEvent, KeyState, PointerDeviceKind, PointerPanZoomPhase, PointerPhase,
        TrackpadGesture,
    },
};

use crate::tree::{ElementId, RenderObjectId};

// Same-node re-entry is the precise recursion/cycle detector in debug and
// devtools builds. This numeric limit is only an emergency runaway ceiling for
// release builds where retaining the full active path would be too expensive;
// it must not reject a finite, valid deep widget tree.
const DEFAULT_RECURSION_LIMIT: usize = 16_384;
const MIN_RECURSION_LIMIT: usize = 16;
const MAX_RECURSION_LIMIT: usize = 1_048_576;

/// A retained frame-pipeline phase protected by Incular's recursion guard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FramePhase {
    Build,
    Layout,
    Paint,
    Semantics,
    Compositor,
}

impl fmt::Display for FramePhase {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Build => "Build",
            Self::Layout => "Layout",
            Self::Paint => "Paint",
            Self::Semantics => "Semantics",
            Self::Compositor => "Compositor",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum DiagnosticNodeId {
    Element(ElementId),
    Render(RenderObjectId),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct DiagnosticNode {
    pub phase: FramePhase,
    pub id: Option<DiagnosticNodeId>,
    pub kind: &'static str,
    pub constraints: Option<Constraints>,
}

impl DiagnosticNode {
    pub(crate) const fn phase_root(phase: FramePhase) -> Self {
        Self {
            phase,
            id: None,
            kind: "WidgetTree",
            constraints: None,
        }
    }
}

/// Structured snapshot persisted when Incular catches render recursion before
/// the process exhausts its native stack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecursionReport {
    pub phase: FramePhase,
    pub reason: String,
    pub reentered: bool,
    pub trigger: Option<String>,
    pub repeated_node: String,
    pub constraints: Option<String>,
    pub widget_path: Vec<String>,
    pub last_external_call: Option<String>,
    pub backtrace: String,
    pub log_path: Option<PathBuf>,
}

impl RecursionReport {
    fn render(&self, include_log_path: bool) -> String {
        let mut output = format!(
            "Incular detected unsafe {} nesting\n\nTrigger: {}\nFrame phase: {}\nReason: {}\n{}: {}",
            self.phase.to_string().to_lowercase(),
            self.trigger.as_deref().unwrap_or("unknown"),
            self.phase,
            self.reason,
            if self.reentered {
                "Repeated node"
            } else {
                "Deepest node"
            },
            self.repeated_node,
        );
        if let Some(constraints) = &self.constraints {
            output.push_str("\nConstraints: ");
            output.push_str(constraints);
        }
        output.push_str("\n\nWidget path:\n");
        for (depth, node) in self.widget_path.iter().enumerate() {
            output.push_str(&"  ".repeat(depth));
            output.push_str(if depth == 0 { "" } else { "└─ " });
            output.push_str(node);
            if self.reentered && depth + 1 == self.widget_path.len() {
                output.push_str("  <-- entered twice");
            }
            output.push('\n');
        }
        output.push_str("\nLast external call: ");
        output.push_str(self.last_external_call.as_deref().unwrap_or("none"));
        if include_log_path && let Some(path) = &self.log_path {
            output.push_str("\nCrash report: ");
            output.push_str(&path.display().to_string());
        }
        output.push_str("\n\nBacktrace:\n");
        output.push_str(&self.backtrace);
        output
    }
}

impl fmt::Display for RecursionReport {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.render(true))
    }
}

/// The last trigger survives dispatch: a later build or layout can be the
/// first place a problem surfaces. Keep the fields the report uses, never
/// the user's text, composing buffer, or logical character key.
#[derive(Clone, Copy)]
enum InputSummary {
    Pointer {
        pointer: Option<u64>,
        phase: PointerPhase,
        position: Offset,
    },
    PointerWithMetadata {
        pointer: u64,
        device: u64,
        kind: PointerDeviceKind,
        buttons: u32,
        button: Option<u32>,
        phase: PointerPhase,
        position: Offset,
    },
    PanZoom {
        pointer: u64,
        device: u64,
        phase: PointerPanZoomPhase,
        position: Offset,
    },
    Trackpad(TrackpadGesture),
    Scroll(Offset),
    PointerScroll(incular_core::PointerScrollEvent),
    Key(KeyState, Code),
    Text(&'static str, usize),
    Label(&'static str),
    Resize(Size, f64),
}

impl From<&InputEvent> for InputSummary {
    fn from(event: &InputEvent) -> Self {
        match *event {
            InputEvent::Pointer { phase, position } => Self::Pointer {
                pointer: None,
                phase,
                position,
            },
            InputEvent::PointerWithId {
                pointer,
                phase,
                position,
            } => Self::Pointer {
                pointer: Some(pointer),
                phase,
                position,
            },
            InputEvent::PointerWithMetadata {
                pointer,
                device,
                kind,
                buttons,
                button,
                phase,
                position,
                ..
            } => Self::PointerWithMetadata {
                pointer,
                device,
                kind,
                buttons,
                button,
                phase,
                position,
            },
            InputEvent::PointerPanZoom(event) => Self::PanZoom {
                pointer: event.pointer,
                device: event.device,
                phase: event.phase,
                position: event.position,
            },
            InputEvent::TrackpadGesture(event) => Self::Trackpad(event),
            InputEvent::Scroll { delta } | InputEvent::ScrollAt { delta, .. } => {
                Self::Scroll(delta)
            }
            InputEvent::PointerScroll(scroll) => Self::PointerScroll(scroll),
            InputEvent::Key(ref key) => Self::Key(key.state, key.code),
            InputEvent::Text(ref text) => Self::Text("text_input", text.chars().count()),
            InputEvent::Ime(ImeEvent::Preedit { ref text, .. }) => {
                Self::Text("ime_preedit", text.chars().count())
            }
            InputEvent::Ime(ImeEvent::Commit(ref text)) => {
                Self::Text("ime_commit", text.chars().count())
            }
            InputEvent::Ime(ImeEvent::End) => Self::Label("ime_end"),
            InputEvent::Ime(ImeEvent::ReadOnlySelection { .. }) => {
                Self::Label("ime_read_only_selection")
            }
            InputEvent::WindowResized { size, scale_factor } => Self::Resize(size, scale_factor),
        }
    }
}

impl fmt::Display for InputSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pointer {
                pointer,
                phase,
                position,
            } => {
                f.write_str("pointer(")?;
                if let Some(id) = pointer {
                    write!(f, "{id}, ")?;
                }
                write!(f, "{phase:?}, {:.1}, {:.1})", position.x, position.y)
            }
            Self::PointerWithMetadata {
                pointer,
                device,
                kind,
                buttons,
                button,
                phase,
                position,
            } => write!(
                f,
                "pointer({pointer}, device={device}, {kind:?}, buttons={buttons:#x}, changed={button:?}, {phase:?}, {:.1}, {:.1})",
                position.x, position.y
            ),
            Self::PanZoom {
                pointer,
                device,
                phase,
                position,
            } => write!(
                f,
                "pointer_pan_zoom({pointer}, device={device}, {phase:?}, {:.1}, {:.1})",
                position.x, position.y
            ),
            Self::Trackpad(event) => write!(
                f,
                "trackpad(device={}, kind={:?}, phase={:?})",
                event.device(),
                event.kind(),
                event.phase()
            ),
            Self::Scroll(delta) => write!(f, "scroll({:.1}, {:.1})", delta.x, delta.y),
            Self::PointerScroll(scroll) => write!(
                f,
                "pointer_scroll({:?}, device={}, {:.1}, {:.1}, scale={:?})",
                scroll.kind, scroll.device, scroll.delta.x, scroll.delta.y, scroll.scale
            ),
            Self::Key(state, code) => write!(f, "key({state:?}, {code:?})"),
            Self::Text(name, chars) => write!(f, "{name}(chars={chars})"),
            Self::Label(label) => f.write_str(label),
            Self::Resize(size, scale_factor) => write!(
                f,
                "window_resize({:.1}x{:.1}, scale={scale_factor:.2})",
                size.width, size.height
            ),
        }
    }
}

enum DiagnosticTrigger {
    Label(String),
    Input {
        prefix: Option<&'static str>,
        summary: InputSummary,
    },
}

impl DiagnosticTrigger {
    fn render(&self) -> String {
        match self {
            Self::Label(label) => label.clone(),
            Self::Input { prefix, summary } => format!("{}{summary}", prefix.unwrap_or_default()),
        }
    }
}

struct RecursionState {
    active: Vec<DiagnosticNode>,
    trigger: Option<DiagnosticTrigger>,
    /// The external calls in progress, innermost last. Entries past
    /// `external_depth` are spare buffers kept for reuse, so a text layout
    /// per render object does not allocate each time.
    external_calls: Vec<ExternalCall>,
    external_depth: usize,
    last_report: Option<RecursionReport>,
    report_directory: PathBuf,
    limit: usize,
}

impl RecursionState {
    fn new() -> Self {
        Self {
            active: Vec::with_capacity(64),
            trigger: None,
            external_calls: Vec::with_capacity(4),
            external_depth: 0,
            last_report: None,
            report_directory: default_report_directory(),
            limit: configured_recursion_limit(),
        }
    }
}

#[derive(Clone)]
pub(crate) struct RecursionDiagnostics {
    inner: Rc<RecursionDiagnosticsInner>,
}

struct RecursionDiagnosticsInner {
    depth: Cell<usize>,
    state: RefCell<RecursionState>,
}

impl RecursionDiagnostics {
    pub(crate) fn new() -> Self {
        Self {
            inner: Rc::new(RecursionDiagnosticsInner {
                depth: Cell::new(0),
                state: RefCell::new(RecursionState::new()),
            }),
        }
    }

    /// Whether the next [`Self::enter`] records or reports its node. Release
    /// builds only describe a node that exceeds the depth limit, so callers
    /// skip looking up its descriptive fields otherwise.
    pub(crate) fn describes_next_node(&self) -> bool {
        cfg!(debug_assertions)
            || cfg!(feature = "devtools")
            || self.inner.depth.get() >= self.inner.state.borrow().limit
    }

    pub(crate) fn enter(&self, node: DiagnosticNode) -> ActivePhaseGuard {
        let next_depth = self.inner.depth.get().saturating_add(1);
        let full_tracking = cfg!(debug_assertions) || cfg!(feature = "devtools");
        let failure = {
            let state = self.inner.state.borrow();
            let repeated_at = full_tracking.then(|| {
                node.id.and_then(|id| {
                    state
                        .active
                        .iter()
                        .position(|active| active.phase == node.phase && active.id == Some(id))
                })
            });
            if let Some(position) = repeated_at.flatten() {
                Some((
                    format!(
                        "the same retained node re-entered {} before its previous invocation completed",
                        node.phase
                    ),
                    Some(position),
                ))
            } else if next_depth > state.limit {
                Some((
                    format!(
                        "active frame-pipeline depth {next_depth} exceeded the configured limit {}",
                        state.limit
                    ),
                    None,
                ))
            } else {
                None
            }
        };

        if let Some((reason, repeated_at)) = failure {
            self.fail(node, reason, repeated_at);
        }

        self.inner.depth.set(next_depth);
        if full_tracking {
            self.inner.state.borrow_mut().active.push(node);
        }
        ActivePhaseGuard {
            diagnostics: self.clone(),
            full_tracking,
        }
    }

    /// Failure-only snapshot used by retained invariant diagnostics. The
    /// success path of invariant accessors does not call this or allocate.
    pub(crate) fn invariant_context(&self) -> (Option<FramePhase>, Vec<String>) {
        let state = self.inner.state.borrow();
        (
            state.active.last().map(|node| node.phase),
            state
                .active
                .iter()
                .filter(|node| node.id.is_some())
                .map(format_node)
                .collect(),
        )
    }

    fn fail(&self, node: DiagnosticNode, reason: String, repeated_at: Option<usize>) -> ! {
        let mut report = {
            let state = self.inner.state.borrow();
            let path_start = repeated_at.unwrap_or(0).min(state.active.len());
            let mut widget_path = state.active[path_start..]
                .iter()
                .filter(|entry| entry.id.is_some())
                .map(format_node)
                .collect::<Vec<_>>();
            widget_path.push(format_node(&node));
            RecursionReport {
                phase: node.phase,
                reason,
                reentered: repeated_at.is_some(),
                trigger: state.trigger.as_ref().map(DiagnosticTrigger::render),
                repeated_node: format_node(&node),
                constraints: node.constraints.map(|value| format!("{value:?}")),
                widget_path,
                last_external_call: state
                    .external_depth
                    .checked_sub(1)
                    .map(|index| state.external_calls[index].label()),
                backtrace: Backtrace::force_capture().to_string(),
                log_path: None,
            }
        };
        report.log_path = persist_report(&self.inner.state.borrow().report_directory, &report);
        self.inner.state.borrow_mut().last_report = Some(report.clone());
        panic!("{report}");
    }

    /// Records a call into the text engine, reported as `method("text")`
    /// with the text elided after 80 characters, until the guard drops.
    ///
    /// Every text layout passes through here, and the label is only read
    /// when a recursion report is written, so this keeps the method and a
    /// copy of the elided text and formats them in [`ExternalCall::label`].
    pub(crate) fn external_text_call(&self, method: &'static str, text: &str) -> ExternalCallGuard {
        let mut state = self.inner.state.borrow_mut();
        let depth = state.external_depth;
        if state.external_calls.len() == depth {
            state.external_calls.push(ExternalCall::default());
        }
        state.external_calls[depth].record(method, text);
        state.external_depth = depth + 1;
        ExternalCallGuard {
            diagnostics: self.clone(),
        }
    }

    pub(crate) fn set_trigger(&self, trigger: impl Into<String>) {
        self.inner.state.borrow_mut().trigger = Some(DiagnosticTrigger::Label(trigger.into()));
    }

    pub(crate) fn set_input_trigger(&self, prefix: Option<&'static str>, event: &InputEvent) {
        self.inner.state.borrow_mut().trigger = Some(DiagnosticTrigger::Input {
            prefix,
            summary: event.into(),
        });
    }

    pub(crate) fn last_report(&self) -> Option<RecursionReport> {
        self.inner.state.borrow().last_report.clone()
    }

    pub(crate) fn set_report_directory(&self, path: impl Into<PathBuf>) {
        self.inner.state.borrow_mut().report_directory = path.into();
    }

    pub(crate) fn set_limit(&self, limit: usize) {
        self.inner.state.borrow_mut().limit = limit.clamp(MIN_RECURSION_LIMIT, MAX_RECURSION_LIMIT);
    }
}

pub(crate) struct ActivePhaseGuard {
    diagnostics: RecursionDiagnostics,
    full_tracking: bool,
}

impl Drop for ActivePhaseGuard {
    fn drop(&mut self) {
        if self.full_tracking {
            self.diagnostics.inner.state.borrow_mut().active.pop();
        }
        self.diagnostics
            .inner
            .depth
            .set(self.diagnostics.inner.depth.get().saturating_sub(1));
    }
}

/// A call into an external engine, kept unformatted until a report needs it.
#[derive(Default)]
struct ExternalCall {
    method: &'static str,
    /// The call's text, elided after [`Self::PREVIEW_CHARS`] characters.
    preview: String,
}

impl ExternalCall {
    const PREVIEW_CHARS: usize = 80;

    fn record(&mut self, method: &'static str, text: &str) {
        self.method = method;
        self.preview.clear();
        // A text of at most 80 bytes has at most 80 characters; only a
        // longer one needs the character scan.
        let end = if text.len() <= Self::PREVIEW_CHARS {
            None
        } else {
            text.char_indices()
                .nth(Self::PREVIEW_CHARS)
                .map(|(end, _)| end)
        };
        match end {
            Some(end) => {
                self.preview.push_str(&text[..end]);
                self.preview.push('…');
            }
            None => self.preview.push_str(text),
        }
    }

    fn label(&self) -> String {
        format!("{}({:?})", self.method, self.preview)
    }
}

pub(crate) struct ExternalCallGuard {
    diagnostics: RecursionDiagnostics,
}

impl Drop for ExternalCallGuard {
    fn drop(&mut self) {
        self.diagnostics.inner.state.borrow_mut().external_depth -= 1;
    }
}

fn format_node(node: &DiagnosticNode) -> String {
    match node.id {
        Some(DiagnosticNodeId::Element(id)) => format!("ElementId({:?}) {}", id.0, node.kind),
        Some(DiagnosticNodeId::Render(id)) => format!("RenderObjectId({:?}) {}", id.0, node.kind),
        None => node.kind.to_owned(),
    }
}

fn configured_recursion_limit() -> usize {
    std::env::var("INCULAR_RECURSION_LIMIT")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(DEFAULT_RECURSION_LIMIT)
        .clamp(MIN_RECURSION_LIMIT, MAX_RECURSION_LIMIT)
}

fn default_report_directory() -> PathBuf {
    if let Some(path) = std::env::var_os("INCULAR_CRASH_REPORT_DIR") {
        return PathBuf::from(path);
    }
    #[cfg(target_os = "windows")]
    if let Some(path) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(path).join("Incular").join("CrashReports");
    }
    #[cfg(target_os = "macos")]
    if let Some(path) = std::env::var_os("HOME") {
        return PathBuf::from(path).join("Library/Logs/Incular");
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Some(path) = std::env::var_os("XDG_STATE_HOME") {
            return PathBuf::from(path).join("incular/crashes");
        }
        if let Some(path) = std::env::var_os("HOME") {
            return PathBuf::from(path).join(".local/state/incular/crashes");
        }
    }
    // `temp_dir` panics on wasm, where there is no filesystem to persist to.
    if cfg!(target_arch = "wasm32") {
        return PathBuf::from("incular-crashes");
    }
    std::env::temp_dir().join("incular-crashes")
}

fn persist_report(directory: &Path, report: &RecursionReport) -> Option<PathBuf> {
    // Browsers have no filesystem, and `std::process::id` panics there; the
    // report is still returned to the caller and logged.
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    fs::create_dir_all(directory).ok()?;
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let path = directory.join(format!("recursion-{}-{timestamp}.log", std::process::id()));
    fs::write(&path, report.render(false)).ok()?;
    Some(path)
}
