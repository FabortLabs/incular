//! Controlled BUILD → LAYOUT → PAINT coordination and local reactive state.

// #349's specialized callback paths dispatch the application error before
// their fallback trace. Keep the normal log, but don't count that same
// framework report a second time in the DevTools error history.
macro_rules! framework_fallback_error {
    ($($tokens:tt)*) => {{
        #[cfg(feature = "devtools")]
        let _guard = incular_core::error_diagnostics::suppress_duplicate_trace();
        tracing::error!($($tokens)*);
    }};
}

mod app_log;
mod application;
mod application_activations;
mod application_shell;
mod application_types;
mod auxiliary_view_host;
mod context;
mod debug_view_paint;
mod device_work;
#[cfg(feature = "devtools")]
mod devtools_inspection;
mod environment;
mod picture_capture;
pub use debug_view_paint::DebugViewPaintSubscription;
mod executor;
pub use executor::sleep;
mod file_dialogs;
mod flutter_accessibility_evaluation;
mod flutter_accessibility_inspector;
mod flutter_app_exit;
mod flutter_inspector_selection;
mod flutter_key_transit;
mod flutter_navigation;
mod flutter_sensitive_content;
pub use flutter_navigation::{
    FlutterNavigationTask, FlutterRouteMessageError, FlutterRouteObservers,
    FlutterRouteSubscription,
};
#[cfg(debug_assertions)]
mod build_warnings;
mod first_frame;
mod flutter_restoration_binding;
mod flutter_text_input;
mod focus_keys;
mod frame;
mod global_shortcuts;
mod image_playback;
mod latest_tasks;
mod preferences;
mod profile_overlay;
mod profiling;
mod query;
mod raw_keyboard;
mod reactive;
mod render_debug;
mod request_admission;
mod request_channel;
mod request_registry;
mod restoration;
mod route_accessibility;
mod route_focus;
mod route_outlet;
mod route_outlet_observers;
mod route_tasks;
mod semantics_activation;
mod semantics_inspection;
mod semantics_publication;
mod service_extensions;
mod signal_widgets;
mod simulation;
mod store;
mod system_assets;
mod typed_form;
mod ui_cache;
#[doc(hidden)]
pub use incular_animation::frame_request_count;
pub use store::{Store, StoreState};
pub use system_assets::SystemEventSubscription;
pub use translations::{TranslationContext, Translations};
#[doc(hidden)]
pub use typed_form::{ErrorSource, FormControl, FormLink};
pub use typed_form::{Field, ShowErrors, TextValue, TypedForm, TypedFormState};
pub use ui_cache::UiCacheUsage;
mod tasks;
mod text_shortcuts;
mod timing_callbacks;
mod transient_presentation;
mod translations;
mod undo;
mod window_commands;
mod window_environment_observers;
pub use window_environment_observers::{
    WindowEnvironmentChange, WindowEnvironmentChangeKind, WindowEnvironmentObservers,
    WindowEnvironmentSubscription,
};
mod window_relations;
mod window_state;

pub use app_log::{
    LOG_MESSAGE_LIMIT, LOG_QUEUE_CAPACITY, LogBatch, LogLevel, LogQueue, LogRecord, log,
};
#[cfg(feature = "devtools")]
pub use app_log::{drain_logs, logs_pending, set_log_wake};
pub use application::{
    Application, ApplicationViewRoot, SemanticViewLookupError, WindowFocusObservers,
    WindowFocusSubscription,
};
pub use application_activations::{
    ActivationRouteBridge, ApplicationActivationListener, ApplicationActivationService,
    ApplicationActivationSubscription,
};
pub use application_shell::{
    ApplicationShellRequestId, ApplicationShellService, MemoryApplicationShellAdapter,
    NativeApplicationShellCompletion, NativeApplicationShellEvent, NativeApplicationShellOperation,
    NativeApplicationShellRequest, TrayItemHandle,
};
pub use application_types::{
    ApplicationLifecycle, LastWindowPolicy, LifecycleTransition, RestorableWindowFactory,
    RuntimeErrorReport, WindowError, WindowRestorationId,
};
pub use context::BuildContext;
#[cfg(feature = "devtools")]
pub use environment::devtools_registry;
pub use environment::{EditableSignalKind, Signal, SignalRegistration};
pub use file_dialogs::{
    FileDialogCompletionStatus, FileDialogRequest, FileDialogService, MemoryFileDialogAdapter,
    NativeFileDialogCompletion, NativeFileDialogRequest,
};
pub use first_frame::FirstFrameController;
pub use flutter_accessibility_evaluation::{
    FlutterAccessibilityEvaluationError, FlutterAccessibilityEvaluationResult,
    FlutterAccessibilityFinding,
};
pub use flutter_accessibility_inspector::FlutterAccessibilityInspector;
pub use flutter_inspector_selection::{
    FlutterInspectorSelection, FlutterInspectorTarget, InspectorSelectionByIdError,
    InspectorSelectionRuntimeMismatch,
};
pub use flutter_restoration_binding::FlutterRestorationBinding;
pub use flutter_text_input::{
    FlutterDeltaTextInputConnection, FlutterDeltaTextInputError, FlutterKeyboardContentError,
    FlutterTextInputBinding, FlutterTextInputEditingError, FlutterTextInputFloatingCursorError,
    FlutterTextInputLifecycleError, FlutterTextInputPrivateCommandError,
    FlutterTextInputSelectorError,
};
pub use focus_keys::FocusKeySubscription;
pub use render_debug::{RenderDebugFlags, RenderDebugFlagsEnabled};
pub use semantics_activation::{
    GlobalSemanticsHandle, SemanticsEnabledSubscription, SemanticsHandle,
};
pub use semantics_publication::{SemanticsPublicationError, SemanticsUpdate};
mod widget_debug;
#[cfg(feature = "devtools")]
mod widget_inspector_service;
pub use flutter_key_transit::{
    FlutterEngineKeyData, FlutterEngineKeyEvent, FlutterKeyTransit, FlutterKeyTransitMode,
};
pub use frame::{
    EditingDiagnostics, EditorClipboardError, EditorClipboardOperation, EventTarget,
    FocusDiagnostics, FrameStats, HardwareKeyHandlerError, KeyMessage, KeyMessageHandlerError,
    MouseCursorUpdate, PointerPacketCancellation, PointerPacketDispatchError, Runtime,
    ViewFrameGeometry,
};
pub use global_shortcuts::{
    GlobalShortcutCompletionStatus, GlobalShortcutRegistration, GlobalShortcutRegistrationRequest,
    GlobalShortcutRequestId, GlobalShortcutService, GlobalShortcutUnregistrationRequest,
    MemoryGlobalShortcutAdapter, NativeGlobalShortcutCompletion, NativeGlobalShortcutOperation,
    NativeGlobalShortcutRequest,
};
pub use incular_accessibility::AccessibilityDiagnostics;
#[cfg(feature = "hot-reload")]
pub use incular_core::hot_reload::{HotPatch, HotPatchError, aslr_reference};
pub use incular_widgets::MouseCursor;
pub use incular_widgets::RawKeyboardListenerError;
pub use incular_widgets::internal::PointerHitTest;
pub use incular_widgets::{TextEditingCallback, TextEditingCallbackError};
pub use latest_tasks::{LatestTasks, LatestTasksError};
pub use preferences::{Preferences, PreferencesError};
pub use profiling::{
    AccessibilitySnapshot, BudgetStatistics, FrameHistory, FrameRecord, FrameStatistics,
    FrameTimings, FrameWork, GpuResourceSummary, GpuSample, PerformanceHub, PerformanceProfiler,
    PerformanceSnapshot, ProfilerMode, RenderFrameMetrics, SchedulerCounters, TextCacheSnapshot,
    WidgetWorkSnapshot, WindowPerformance,
};
pub use query::{Query, QueryCache, QueryError, QueryHandle, QueryPages, QueryState};
pub use raw_keyboard::{LegacyRawKeyboardError, LegacyRawKeyboardState, RawKeyboardSubscription};
pub use reactive::{
    Action, ActionDispatchError, ActionError, ActionState, Effect, Memo, MemoCycleError,
};
#[cfg(target_arch = "wasm32")]
pub use restoration::BrowserRestorationStore;
pub use restoration::{
    ClaimedRestorationScope, DEFAULT_RESTORATION_DEBOUNCE, DEFAULT_RESTORATION_SNAPSHOT_LIMIT,
    FRAMEWORK_RESTORATION_FORMAT_VERSION, FileRestorationStore, InMemoryRestorationStore,
    MAX_RESTORATION_SAVE_RETRIES, PendingRestorationScope, RESTORATION_RETRY_BACKOFF, Restorable,
    RestorableBool, RestorableBoolN, RestorableDateTime, RestorableDateTimeN, RestorableDouble,
    RestorableDoubleN, RestorableEnum, RestorableEnumError, RestorableEnumN, RestorableInt,
    RestorableIntN, RestorablePropertyDisposed, RestorableString, RestorableStringN,
    RestorableTextEditingController, RestorableValueAccessError, RestorationConfig,
    RestorationDateOutOfRange, RestorationDateTime, RestorationDiagnostics, RestorationHandle,
    RestorationHandoffError, RestorationMigration, RestorationOwnershipConflict,
    RestorationPropertyRegistry, RestorationRegistrationError, RestorationRelocationError,
    RestorationStore, RestorationStoreError,
};
pub use route_focus::{RouteFocusOwner, RouteFocusState};
pub use route_outlet::{OutletAttachError, OutletError, OutletId, OutletPlacement, RouteOutlet};
pub use route_outlet_observers::RouteOutletObservers;
pub use route_tasks::RouteTaskBinding;
pub use semantics_inspection::{flutter_semantics_data_json, flutter_semantics_node_json};
pub use service_extensions::{
    AccessibilityServiceExtensions, FoundationServiceExtensions, RenderingServiceExtensions,
    SERVICE_EXTENSION_PREFIX, SERVICE_EXTENSION_STATE_CHANGED, SERVICE_EXTENSIONS_ENABLED,
    SchedulerServiceExtensions, ServiceEvent, ServiceEventStream, ServiceEventSubscription,
    ServiceExtensionError, ServiceExtensionParameters, ServiceExtensionReply,
    ServiceExtensionResult, ServicesServiceExtensions, WidgetsServiceExtensions,
};
pub use simulation::{
    AsyncSimulation, AsyncSimulationKeyboard, AsyncSimulationMouse, PointSpace, Screenshot,
    Simulation, SimulationError, simulated_key,
};
#[cfg(not(target_arch = "wasm32"))]
pub use tasks::TokioHandle;
pub use tasks::{
    AsyncState, AsyncValue, MaybeSend, MaybeSync, RuntimeDiagnostics, RuntimeSpawner, RuntimeWake,
    Task, TaskFailure, TaskHandle, TaskScope, UiDispatcher,
};
pub use text_shortcuts::TextShortcutPlatform;
pub use timing_callbacks::{
    FrameTimelineEvent, FrameTimingCallbackError, FrameTimingCallbacks, FrameTimingSubscription,
    NativeFrameTiming,
};
pub use transient_presentation::{
    ResolvedTransientPresentation, TransientFallbackReason, TransientPresentationResolution,
};
pub use undo::{UndoHistoryController, UndoHistoryState};
pub use widget_debug::{WidgetDebugFlags, WidgetDebugFlagsEnabled};
#[cfg(feature = "devtools")]
pub use widget_inspector_service::{
    InspectorObject, WidgetInspectorService, WidgetInspectorServiceExtensions,
};
pub use window_commands::{
    NativeOperationCompletionStatus, NativeOperationRequest, NativeWindowCommand,
    WindowCommandEnqueueError, WindowHandle, WindowOpener, WindowPlacementError,
};
pub use window_state::{ApplicationDiagnostics, WindowDiagnostics};

// Compatibility imports for the existing implementation submodules. These
// remain private to the facade while preserving their original super:: paths.
pub(crate) use environment::{
    BUILD_SCOPE, BuildScope, Dependency, NEXT_REACTIVE_NODE, OwnerElements, ReactiveNode,
    ReactiveNodeId, ReactiveQueue, ReactiveRootId, TrackedDependency,
};

/// Process-wide scheduler/reactivity counters. Relaxed atomics on the UI
/// thread cost a single increment per event and never allocate.
mod scheduler_counters {
    use std::sync::atomic::{AtomicU64, Ordering};
    pub static SIGNAL_READS: AtomicU64 = AtomicU64::new(0);
    pub static SIGNAL_WRITES: AtomicU64 = AtomicU64::new(0);
    pub static DEPENDENTS_ENQUEUED: AtomicU64 = AtomicU64::new(0);
    pub static RUNTIME_WAKES: AtomicU64 = AtomicU64::new(0);
    pub static REDRAW_REQUESTS: AtomicU64 = AtomicU64::new(0);
    pub static FRAMES_STARTED: AtomicU64 = AtomicU64::new(0);
    pub static FRAMES_PRESENTED: AtomicU64 = AtomicU64::new(0);
    pub static FRAMES_SKIPPED: AtomicU64 = AtomicU64::new(0);
    #[must_use]
    pub fn load(counter: &AtomicU64) -> u64 {
        counter.load(Ordering::Relaxed)
    }
}

#[must_use]
pub fn scheduler_counters() -> SchedulerCounters {
    SchedulerCounters {
        signal_reads: scheduler_counters::load(&scheduler_counters::SIGNAL_READS),
        signal_writes: scheduler_counters::load(&scheduler_counters::SIGNAL_WRITES),
        dependents_enqueued: scheduler_counters::load(&scheduler_counters::DEPENDENTS_ENQUEUED),
        runtime_wakes: scheduler_counters::load(&scheduler_counters::RUNTIME_WAKES),
        redraw_requests: scheduler_counters::load(&scheduler_counters::REDRAW_REQUESTS),
        frames_started: scheduler_counters::load(&scheduler_counters::FRAMES_STARTED),
        frames_presented: scheduler_counters::load(&scheduler_counters::FRAMES_PRESENTED),
        frames_skipped: scheduler_counters::load(&scheduler_counters::FRAMES_SKIPPED),
    }
}

#[cfg(feature = "devtools")]
pub use incular_core::error_diagnostics;
/// HTTP observation support shared with app transport adapters.
pub use incular_core::http_diagnostics;
