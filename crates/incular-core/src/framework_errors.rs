//! Structured framework reports built on the shared diagnostics renderer.

use std::{
    cell::{Cell, RefCell},
    fmt,
    rc::{Rc, Weak},
    thread::LocalKey,
};

use crate::{
    DiagnosticLevel, DiagnosticStack, DiagnosticsNode, DiagnosticsProperty,
    DiagnosticsSerializationOptions, DiagnosticsTreeStyle, StackFrame,
};

/// A callback for errors the framework reports.
pub type FlutterErrorHandler = Rc<dyn Fn(&FlutterErrorDetails)>;
type WeakErrorHandler = Weak<dyn Fn(&FlutterErrorDetails)>;
type ErrorHandlerSlot = LocalKey<RefCell<Option<FlutterErrorHandler>>>;

thread_local! {
    static APPLICATION_ERROR_HANDLERS: RefCell<Vec<WeakErrorHandler>> = const {
        RefCell::new(Vec::new())
    };
    static REPORTING_APPLICATION_ERROR: Cell<bool> = const { Cell::new(false) };
    static FRAMEWORK_ERROR_HANDLER: RefCell<Option<FlutterErrorHandler>> = const {
        RefCell::new(None)
    };
    static FRAMEWORK_ERROR_PRESENTER: RefCell<Option<FlutterErrorHandler>> = const {
        RefCell::new(None)
    };
    static FRAMEWORK_ERROR_CONSOLE: RefCell<FlutterErrorConsole> = const {
        RefCell::new(FlutterErrorConsole::new())
    };
}

/// An application-owned UI-thread error sink. Dropping it releases the
/// callback; newer live applications take precedence over older ones.
#[doc(hidden)]
pub struct ApplicationErrorHook(FlutterErrorHandler);

impl ApplicationErrorHook {
    pub fn new(handler: impl Fn(&FlutterErrorDetails) + 'static) -> Self {
        let callback: FlutterErrorHandler = Rc::new(handler);
        APPLICATION_ERROR_HANDLERS.with(|hooks| {
            let mut hooks = hooks.borrow_mut();
            hooks.retain(|hook| hook.strong_count() != 0);
            hooks.push(Rc::downgrade(&callback));
        });
        Self(callback)
    }

    /// Dispatches only to an application hook; indicates whether one handled
    /// the error. Used by paths with existing specialized notification APIs.
    #[cfg_attr(feature = "error-diagnostics", track_caller)]
    pub fn dispatch(details: &FlutterErrorDetails) -> bool {
        #[cfg(feature = "error-diagnostics")]
        crate::error_diagnostics::report(std::panic::Location::caller());
        Self::dispatch_inner(details)
    }

    // A regular FlutterError report already notified the passive observer.
    fn dispatch_inner(details: &FlutterErrorDetails) -> bool {
        let callback = APPLICATION_ERROR_HANDLERS.with(|hooks| {
            let mut hooks = hooks.borrow_mut();
            hooks.retain(|hook| hook.strong_count() != 0);
            hooks.last().and_then(Weak::upgrade)
        });
        let Some(callback) = callback else {
            return false;
        };
        REPORTING_APPLICATION_ERROR.with(|reporting| {
            if reporting.replace(true) {
                return false;
            }
            struct Reset<'a>(&'a Cell<bool>);
            impl Drop for Reset<'_> {
                fn drop(&mut self) {
                    self.0.set(false);
                }
            }
            let _reset = Reset(reporting);
            if let Err(payload) =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback(details)))
            {
                let message = payload
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| payload.downcast_ref::<&str>().copied())
                    .unwrap_or("non-string application error hook panic");
                // A failing error hook must not recursively report to itself,
                // or rethrow into a second unrelated framework catch boundary.
                FlutterError::present_error(
                    &FlutterErrorDetails::new(message)
                        .library("foundation library")
                        .context(ErrorDescription::new(
                            "while reporting an application error",
                        )),
                );
            }
            true
        })
    }
}

impl Drop for ApplicationErrorHook {
    fn drop(&mut self) {
        APPLICATION_ERROR_HANDLERS
            .try_with(|hooks| {
                hooks
                    .borrow_mut()
                    .retain(|hook| !Weak::ptr_eq(hook, &Rc::downgrade(&self.0)));
            })
            .ok();
    }
}

struct RestoreFlutterErrorHandler {
    slot: &'static ErrorHandlerSlot,
    previous: Option<FlutterErrorHandler>,
}

impl Drop for RestoreFlutterErrorHandler {
    fn drop(&mut self) {
        self.slot.with(|active| {
            let replaced = active.replace(self.previous.take());
            drop(replaced);
        });
    }
}

fn with_framework_error_callback<R>(
    slot: &'static ErrorHandlerSlot,
    handler: impl Fn(&FlutterErrorDetails) + 'static,
    operation: impl FnOnce() -> R,
) -> R {
    let previous = slot.with(|active| active.replace(Some(Rc::new(handler))));
    let _restore = RestoreFlutterErrorHandler { slot, previous };
    operation()
}

/// One levelled line or paragraph in a framework error report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorDiagnostic {
    text: String,
    level: DiagnosticLevel,
    node: Option<Box<DiagnosticsNode>>,
}

impl ErrorDiagnostic {
    #[must_use]
    pub fn new(text: impl Into<String>, level: DiagnosticLevel) -> Self {
        Self {
            text: text.into(),
            level,
            node: None,
        }
    }

    #[must_use]
    pub const fn level(&self) -> DiagnosticLevel {
        self.level
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Preserves an already structured property instead of flattening it to
    /// text. The text remains available to logs and exception summaries.
    #[must_use]
    pub fn with_node(mut self, node: DiagnosticsNode) -> Self {
        self.node = Some(Box::new(node));
        self
    }

    #[must_use]
    pub fn to_diagnostics_node(&self) -> DiagnosticsNode {
        if let Some(node) = &self.node {
            return (**node).clone();
        }
        let kind = match self.level {
            DiagnosticLevel::Summary => "ErrorSummary",
            DiagnosticLevel::Hint => "ErrorHint",
            _ => "ErrorDescription",
        };
        DiagnosticsNode::property(&DiagnosticsProperty::message(&self.text).level(self.level))
            .with_runtime_type(kind)
            .with_detail("value", serde_json::json!([&self.text]))
    }
}

impl fmt::Display for ErrorDiagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.text)
    }
}

/// Descriptive context or supporting text at the informational level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorDescription(String);

impl ErrorDescription {
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ErrorDescription {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl From<ErrorDescription> for ErrorDiagnostic {
    fn from(value: ErrorDescription) -> Self {
        Self::new(value.0, DiagnosticLevel::Info)
    }
}

/// A human-facing framework failure, with one summary followed by details.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlutterError {
    diagnostics: Vec<ErrorDiagnostic>,
}

impl FlutterError {
    /// Dispatches a recoverable framework error on the current UI thread.
    /// A handler from [Self::set_error_handler] or
    /// [Self::with_error_handler] takes precedence over the application hook; if neither
    /// handles the report, it goes to [Self::present_error].
    #[cfg_attr(feature = "error-diagnostics", track_caller)]
    pub fn report_error(details: &FlutterErrorDetails) {
        #[cfg(feature = "error-diagnostics")]
        crate::error_diagnostics::report(std::panic::Location::caller());
        let handler = FRAMEWORK_ERROR_HANDLER.with(|active| active.borrow().clone());
        if let Some(handler) = handler {
            handler(details);
        } else if !ApplicationErrorHook::dispatch_inner(details) {
            Self::present_error(details);
        }
    }

    /// Reports an unhandled failure at a recovered host/callback boundary.
    /// Do not use for errors returned to an API caller for handling.
    #[doc(hidden)]
    #[cfg_attr(feature = "error-diagnostics", track_caller)]
    pub fn report_unhandled(library: &str, message: impl Into<String>) {
        Self::report_error(&FlutterErrorDetails::new(message).library(library));
    }

    /// Presents a report without re-entering the error handler. A custom
    /// handler may forward the report here or consume it without presenting.
    /// The console is used when no scoped presenter is installed.
    pub fn present_error(details: &FlutterErrorDetails) {
        let presenter = FRAMEWORK_ERROR_PRESENTER.with(|active| active.borrow().clone());
        if let Some(presenter) = presenter {
            presenter(details);
        } else {
            FRAMEWORK_ERROR_CONSOLE.with(|console| {
                console
                    .borrow_mut()
                    .dump_error(details, false, |line| crate::console_error!("{line}"));
            });
        }
    }

    /// Replaces this UI thread's handler until the next replacement, and
    /// returns the one before (Flutter's assignment to `FlutterError.onError`).
    /// `None` presents every report. The handler may forward a report to
    /// [Self::present_error] to keep it on the console.
    ///
    /// Call it from the application's `main`, before `run`: every platform runs
    /// `main` on its UI thread, and on Android and the web `run` returns before
    /// the first frame, so a handler from [Self::with_error_handler] would be
    /// gone by then. Inside such a scope the replacement ends with the scope.
    pub fn set_error_handler(handler: Option<FlutterErrorHandler>) -> Option<FlutterErrorHandler> {
        FRAMEWORK_ERROR_HANDLER.with(|active| active.replace(handler))
    }

    /// Installs a handler during `operation`, restoring its predecessor even
    /// if the operation panics. Nested hosts can collect or forward reports
    /// without changing another UI thread's handler.
    pub fn with_error_handler<R>(
        handler: impl Fn(&FlutterErrorDetails) + 'static,
        operation: impl FnOnce() -> R,
    ) -> R {
        with_framework_error_callback(&FRAMEWORK_ERROR_HANDLER, handler, operation)
    }

    /// Installs a presenter for this UI thread during the operation, without
    /// changing which errors a custom error handler chooses to present.
    pub fn with_error_presenter<R>(
        presenter: impl Fn(&FlutterErrorDetails) + 'static,
        operation: impl FnOnce() -> R,
    ) -> R {
        with_framework_error_callback(&FRAMEWORK_ERROR_PRESENTER, presenter, operation)
    }

    /// Replaces this UI thread's presenter until the next replacement, for a
    /// tool that attaches while the application runs, and returns the one
    /// before. `None` presents on the console.
    pub fn set_error_presenter(
        presenter: Option<FlutterErrorHandler>,
    ) -> Option<FlutterErrorHandler> {
        FRAMEWORK_ERROR_PRESENTER.with(|active| active.replace(presenter))
    }

    #[must_use]
    pub fn new(message: impl AsRef<str>) -> Self {
        let diagnostics = message
            .as_ref()
            .split('\n')
            .enumerate()
            .map(|(line, text)| {
                ErrorDiagnostic::new(
                    text,
                    if line == 0 {
                        DiagnosticLevel::Summary
                    } else {
                        DiagnosticLevel::Info
                    },
                )
            })
            .collect();
        Self { diagnostics }
    }

    /// Builds a structured error. Exactly one summary must come first.
    pub fn try_from_parts(
        parts: impl IntoIterator<Item = ErrorDiagnostic>,
    ) -> Result<Self, MalformedFlutterError> {
        let diagnostics = parts.into_iter().collect::<Vec<_>>();
        let problem = match diagnostics.first() {
            None => Some(MalformedFlutterErrorKind::Empty),
            Some(first) if first.level != DiagnosticLevel::Summary => {
                Some(MalformedFlutterErrorKind::MissingLeadingSummary)
            }
            Some(_)
                if diagnostics[1..]
                    .iter()
                    .any(|part| part.level == DiagnosticLevel::Summary) =>
            {
                Some(MalformedFlutterErrorKind::MultipleSummaries)
            }
            Some(_) => None,
        };
        match problem {
            Some(kind) => Err(MalformedFlutterError { kind, diagnostics }),
            None => Ok(Self { diagnostics }),
        }
    }

    #[must_use]
    pub fn diagnostics(&self) -> &[ErrorDiagnostic] {
        &self.diagnostics
    }

    #[must_use]
    pub fn to_diagnostics_node(&self) -> DiagnosticsNode {
        DiagnosticsNode::new("FlutterError", "FlutterError").with_properties(
            self.diagnostics
                .iter()
                .map(ErrorDiagnostic::to_diagnostics_node)
                .collect(),
        )
    }

    #[must_use]
    pub fn to_string_deep(&self) -> String {
        self.to_diagnostics_node()
            .to_string_deep(DiagnosticLevel::Info)
    }
}

impl fmt::Display for FlutterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, diagnostic) in self.diagnostics.iter().enumerate() {
            if index != 0 {
                formatter.write_str("\n")?;
            }
            write!(formatter, "{diagnostic}")?;
        }
        Ok(())
    }
}

impl std::error::Error for FlutterError {}

/// Why a structured framework error could not be built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MalformedFlutterErrorKind {
    Empty,
    MissingLeadingSummary,
    MultipleSummaries,
}

/// Retains every supplied part so a broken report is still diagnosable.
#[derive(Clone, Debug)]
pub struct MalformedFlutterError {
    kind: MalformedFlutterErrorKind,
    diagnostics: Vec<ErrorDiagnostic>,
}

impl MalformedFlutterError {
    #[must_use]
    pub const fn kind(&self) -> MalformedFlutterErrorKind {
        self.kind
    }

    #[must_use]
    pub fn diagnostics(&self) -> &[ErrorDiagnostic] {
        &self.diagnostics
    }

    /// Reports the invalid structure as a framework assertion.
    #[must_use]
    pub fn details(&self) -> FlutterErrorDetails {
        FlutterErrorDetails {
            is_assertion: true,
            ..FlutterErrorDetails::new(self.to_string())
        }
    }
}

impl fmt::Display for MalformedFlutterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            MalformedFlutterErrorKind::Empty => return formatter.write_str("Empty FlutterError"),
            MalformedFlutterErrorKind::MissingLeadingSummary => writeln!(
                formatter,
                concat!(
                    "FlutterError is missing a summary.\n",
                    "All FlutterError objects should start with a short (one line) summary description of the problem that was detected."
                )
            )?,
            MalformedFlutterErrorKind::MultipleSummaries => writeln!(
                formatter,
                concat!(
                    "FlutterError contained multiple error summaries.\n",
                    "All FlutterError objects should have only a single short (one line) summary description of the problem that was detected."
                )
            )?,
        }
        writeln!(formatter, "Malformed FlutterError:")?;
        for part in &self.diagnostics {
            for line in part.as_str().split('\n') {
                writeln!(formatter, "  {line}")?;
            }
        }
        if self.kind == MalformedFlutterErrorKind::MultipleSummaries {
            let summaries = self
                .diagnostics
                .iter()
                .filter(|part| part.level == DiagnosticLevel::Summary);
            writeln!(
                formatter,
                "\nThe malformed error has {} summaries.",
                summaries.clone().count()
            )?;
            for (index, summary) in summaries.enumerate() {
                writeln!(formatter, "Summary {}: {summary}", index + 1)?;
            }
        }
        formatter.write_str(concat!(
            "\nThis error should still help you solve your problem, however please also report this ",
            "malformed error in the framework by filing a bug on GitHub:\n",
            "  https://github.com/FabortLabs/incular/issues/new"
        ))
    }
}

impl std::error::Error for MalformedFlutterError {}

/// Builds structured inspector error events for one host session. The host
/// owns the transport and resets the sequence when it reloads the application.
#[derive(Debug, Default)]
pub struct FlutterStructuredErrorReporter {
    errors_since_reload: Cell<u64>,
}

impl FlutterStructuredErrorReporter {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            errors_since_reload: Cell::new(0),
        }
    }

    pub fn reset_error_count(&self) {
        self.errors_since_reload.set(0);
    }

    /// Serializes the report, retaining diagnostic properties and its
    /// sequence number. Only the first error includes a full rendered message.
    #[must_use]
    pub fn event(
        &self,
        details: &FlutterErrorDetails,
    ) -> serde_json::Map<String, serde_json::Value> {
        let diagnostics = details.to_diagnostics_node();
        let index = self.errors_since_reload.get();
        self.errors_since_reload.set(index.saturating_add(1));
        let mut json = diagnostics.to_json(
            DiagnosticsSerializationOptions {
                include_properties: true,
                subtree_depth: 5,
            },
            &(),
        );
        let rendered = if index == 0 {
            diagnostics
                .to_string_deep_with_widths(DiagnosticLevel::Info, 100, 100)
                .trim_end()
                .to_owned()
        } else {
            format!("Another exception was thrown: {}", details.summary())
        };
        json.insert("errorsSinceReload".into(), index.into());
        json.insert("renderedErrorText".into(), rendered.into());
        json
    }
}

/// Context for a message reported by the framework. The supporting
/// diagnostics are collected only for the full report.
#[derive(Clone)]
pub struct FlutterErrorDetails {
    message: String,
    is_assertion: bool,
    exception_type: Option<&'static str>,
    flutter_error: Option<FlutterError>,
    silent: bool,
    stack: Option<String>,
    native_stack: bool,
    library: Option<String>,
    context: Option<ErrorDescription>,
    information: Option<Rc<dyn Fn() -> Vec<ErrorDiagnostic>>>,
}

impl FlutterErrorDetails {
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            is_assertion: false,
            exception_type: None,
            flutter_error: None,
            silent: false,
            stack: None,
            native_stack: false,
            library: None,
            context: None,
            information: None,
        }
    }

    /// Reports a typed Rust error. The diagnostic heading carries the type;
    /// the summary comes from the error's own display implementation.
    #[must_use]
    pub fn from_error<E: std::error::Error>(error: &E) -> Self {
        let name = std::any::type_name::<E>();
        let name = name.rsplit("::").next().unwrap_or(name);
        let message = error.to_string();
        let body = message
            .strip_prefix(name)
            .and_then(|rest| rest.strip_prefix(": "))
            .unwrap_or(&message)
            .trim_end();
        let body = if body.is_empty() {
            "  <no message available>"
        } else {
            body
        };
        Self {
            exception_type: Some(name),
            ..Self::new(body)
        }
    }

    /// Reports a framework exception without losing the original diagnostics
    /// when it goes through the error-handler callback.
    #[must_use]
    pub fn from_flutter_error(error: FlutterError) -> Self {
        Self {
            exception_type: Some("FlutterError"),
            message: error.to_string(),
            flutter_error: Some(error),
            ..Self::new("")
        }
    }

    #[must_use]
    pub fn flutter_error(&self) -> Option<&FlutterError> {
        self.flutter_error.as_ref()
    }

    /// Creates a report for a violated assertion instead of a plain message.
    #[must_use]
    pub fn assertion(message: impl fmt::Display) -> Self {
        Self {
            is_assertion: true,
            ..Self::new(format!("Assertion failed: \"{message}\""))
        }
    }

    /// Formats a failed condition with its source coordinates. When
    /// present, a user message leads the full report and its summary; the
    /// filename and condition follow as supporting source information.
    #[must_use]
    pub fn assertion_at(
        file: &str,
        line: u32,
        column: u32,
        condition: &str,
        message: Option<&str>,
    ) -> Self {
        let location = format!("'{file}':");
        let failed = format!("Failed assertion: line {line} pos {column}: '{condition}'");
        let body = match message {
            Some(message) => format!("{}\n{location}\n{failed}", message.trim_end()),
            None => format!("{location} {failed}: is not true."),
        };
        Self {
            is_assertion: true,
            ..Self::new(body)
        }
    }

    /// Captures the caller's Rust source location for a failed condition.
    #[must_use]
    #[track_caller]
    pub fn assertion_here(condition: &str, message: Option<&str>) -> Self {
        let site = std::panic::Location::caller();
        Self::assertion_at(site.file(), site.line(), site.column(), condition, message)
    }

    /// Supplies the raw stack. The report retains it and filters its display
    /// separately from attribution, which looks at the unfiltered frames.
    #[must_use]
    pub fn stack(mut self, stack: impl Into<String>) -> Self {
        self.stack = Some(stack.into());
        self.native_stack = false;
        self
    }

    /// Attaches an actual Rust backtrace captured at this call site.
    #[must_use]
    #[inline(never)]
    pub fn capture_native_stack(mut self) -> Self {
        self.stack = Some(std::backtrace::Backtrace::force_capture().to_string());
        self.native_stack = true;
        self
    }

    /// Suppresses ordinary console reports outside debug builds.
    #[must_use]
    pub fn silent(mut self, silent: bool) -> Self {
        self.silent = silent;
        self
    }

    /// The first line used when a full report has already been printed.
    #[must_use]
    pub fn summary(&self) -> ErrorDiagnostic {
        let first = self
            .message
            .split('\n')
            .next()
            .unwrap_or_default()
            .trim_start();
        ErrorDiagnostic::new(first, DiagnosticLevel::Summary)
    }

    #[must_use]
    pub fn library(mut self, name: impl Into<String>) -> Self {
        self.library = Some(name.into());
        self
    }

    #[must_use]
    pub fn context(mut self, context: ErrorDescription) -> Self {
        self.context = Some(context);
        self
    }

    #[must_use]
    pub fn information_collector(
        mut self,
        collector: impl Fn() -> Vec<ErrorDiagnostic> + 'static,
    ) -> Self {
        self.information = Some(Rc::new(collector));
        self
    }

    #[must_use]
    pub fn to_string_short(&self) -> String {
        self.library.as_ref().map_or_else(
            || "Exception caught".to_owned(),
            |library| format!("Exception caught by {library}"),
        )
    }

    #[must_use]
    pub fn to_diagnostics_node(&self) -> DiagnosticsNode {
        let library = self.library.as_deref().unwrap_or("Flutter framework");
        let context = self
            .context
            .as_ref()
            .map_or_else(String::new, |value| format!(" {value}"));
        let kind = if self.is_assertion {
            "assertion"
        } else {
            self.exception_type.unwrap_or("message")
        };
        let mut properties = vec![
            ErrorDiagnostic::new(
                format!("The following {kind} was thrown{context}:"),
                DiagnosticLevel::Info,
            )
            .to_diagnostics_node(),
        ];
        if let Some(error) = &self.flutter_error {
            properties.extend(
                error
                    .diagnostics()
                    .iter()
                    .map(ErrorDiagnostic::to_diagnostics_node),
            );
        } else {
            properties.push(
                ErrorDiagnostic::new(&self.message, DiagnosticLevel::Summary).to_diagnostics_node(),
            );
        }
        let spacer =
            || DiagnosticsNode::new("", "ErrorSpacer").style(DiagnosticsTreeStyle::SingleLine);
        if let Some(stack) = &self.stack {
            if self.is_assertion && !self.native_stack && framework_origin(stack) {
                properties.push(spacer());
                properties.push(DiagnosticsNode::new(
                    concat!(
                        "Either the assertion indicates an error in the framework itself, or we should ",
                        "provide substantially more information in this error message to help you determine ",
                        "and fix the underlying cause.\n",
                        "In either case, please report this assertion by filing a bug on GitHub:\n",
                        "  https://github.com/FabortLabs/incular/issues/new"
                    ),
                    "ErrorHint",
                ).style(DiagnosticsTreeStyle::SingleLine));
            }
            properties.push(spacer());
            let caption = "When the exception was thrown, this was the stack";
            let trace = if self.native_stack {
                format!("{caption}:\n{}", stack.trim_end())
            } else {
                DiagnosticStack::default().format_diagnostic_block(
                    caption,
                    Some(stack),
                    !stack.trim().is_empty(),
                )
            };
            properties.push(
                DiagnosticsNode::new(trace.trim_end(), "DiagnosticsStackTrace")
                    .style(DiagnosticsTreeStyle::SingleLine)
                    .with_detail("value", serde_json::Value::String(stack.clone())),
            );
        }
        if let Some(collect) = &self.information {
            properties.push(spacer());
            properties.extend(collect().iter().map(ErrorDiagnostic::to_diagnostics_node));
        }
        DiagnosticsNode::new(
            format!("Exception caught by {library}"),
            "FlutterErrorDetails",
        )
        .style(DiagnosticsTreeStyle::Error)
        .with_properties(properties)
    }
}

/// The first two frames after language plumbing must both be framework
/// code. A direct application call into one framework frame does not
/// warrant telling the caller to file a framework bug.
fn framework_origin(stack: &str) -> bool {
    let parsed = StackFrame::from_stack_string(stack);
    let mut frames = parsed
        .iter()
        .skip_while(|frame| frame.package_scheme == "dart");
    let from_framework = |frame: &StackFrame<'_>| {
        frame.package == "flutter"
            || frame.package == "incular"
            || frame.package.starts_with("incular_")
            || frame.package.starts_with("incular-")
    };
    frames.next().is_some_and(from_framework) && frames.next().is_some_and(from_framework)
}

impl fmt::Display for FlutterErrorDetails {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if cfg!(debug_assertions) {
            formatter.write_str(
                &self
                    .to_diagnostics_node()
                    .to_string_deep(DiagnosticLevel::Info),
            )
        } else {
            formatter.write_str(&self.message)
        }
    }
}

/// Stateful console policy: report the first failure in full and summarize
/// subsequent failures. Hosts can keep this with their diagnostic sink.
#[derive(Debug, Default)]
pub struct FlutterErrorConsole {
    error_count: u64,
}

impl FlutterErrorConsole {
    #[must_use]
    pub const fn new() -> Self {
        Self { error_count: 0 }
    }

    pub fn reset_error_count(&mut self) {
        self.error_count = 0;
    }

    /// Emits one report to the supplied sink. Returns false when a silent
    /// error was suppressed. A forced report always takes the full path.
    pub fn dump_error(
        &mut self,
        details: &FlutterErrorDetails,
        force_report: bool,
        mut emit: impl FnMut(&str),
    ) -> bool {
        if details.silent && !cfg!(debug_assertions) && !force_report {
            return false;
        }
        if self.error_count == 0 || force_report {
            if cfg!(debug_assertions) {
                let report = details.to_diagnostics_node().to_string_deep_with_widths(
                    DiagnosticLevel::Info,
                    100,
                    100,
                );
                emit(report.trim_end());
            } else if let Some(stack) = &details.stack {
                if details.native_stack {
                    emit(&details.message);
                    emit(crate::stack_diagnostics::limit_native_stack(
                        stack,
                        Some(100),
                    ));
                } else {
                    DiagnosticStack::default().debug_print_stack(
                        stack,
                        Some(&details.message),
                        Some(100),
                        &mut emit,
                    );
                }
            } else {
                emit(&details.message);
            }
        } else {
            emit(&format!(
                "Another exception was thrown: {}",
                details.summary()
            ));
        }
        self.error_count = self.error_count.saturating_add(1);
        true
    }
}
