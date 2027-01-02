use crate::application_activations::{ActivationRouteBridge, ApplicationActivationService};
use crate::application_shell::{
    ApplicationShellService, NativeApplicationShellCompletion, NativeApplicationShellEvent,
    NativeApplicationShellRequest,
};
use crate::application_types::{
    ApplicationSchedulerCounters, LastWindowPolicy, RestorableWindowFactory,
    RestorableWindowMetadata, WindowError, WindowRestorationId,
};
use crate::context::BuildContext;
use crate::file_dialogs::{
    FileDialogBridge, FileDialogCompletionStatus, NativeFileDialogCompletion,
    NativeFileDialogRequest, QueuedFileDialogRequest, explicitly_unsupported_request,
    result_matches_request,
};
use crate::frame::{FrameStats, Runtime};
use crate::global_shortcuts::{
    GlobalShortcutBridge, GlobalShortcutCompletionStatus, GlobalShortcutService,
    NativeGlobalShortcutCompletion, NativeGlobalShortcutOperation, NativeGlobalShortcutRequest,
    PendingGlobalShortcutRequest, QueuedGlobalShortcutRequest, drain_queued,
};
use crate::profiling::{
    AccessibilitySnapshot, BudgetStatistics, FrameHistory, FrameRecord, FrameWork, GpuSample,
    PerformanceHub, PerformanceProfiler, PerformanceSnapshot, ProfilerMode, RenderFrameMetrics,
    TextCacheSnapshot, WidgetWorkSnapshot, WindowPerformance,
};
use crate::request_registry::{CompletionRejection, RequestPhase, RequestRegistry};
use crate::restoration::{self, RestorationConfig, RestorationDiagnostics};
use crate::scheduler_counters;
use crate::simulation::{self, Simulation};
use crate::system_assets::SystemEventObservers;
use crate::tasks::MaybeSend;
#[cfg(not(target_arch = "wasm32"))]
use crate::tasks::TokioHandle;
use crate::tasks::{self, RuntimeWake, Task, TaskFailure, TaskHandle, UiDispatcher};
use crate::transient_presentation::{
    ResolvedTransientPresentation, TransientPresentationResolution,
};
use crate::window_commands::{
    DisplayCatalog, NativeOperationCompletionStatus, NativeWindowCommand, QueuedNativeRequest,
    QueuedWindowCommand, WindowCommandBridge, WindowHandle,
};
use crate::window_state::{
    ApplicationDiagnostics, PendingContentSensitivity, WindowDiagnostics, WindowManager,
    WindowRecord, WindowRegistry,
};
use incular_accessibility::{
    AccessKitProjection, AccessibilityDiagnostics, MobileAccessibilityProjection,
    MobileAccessibilityUpdate, NativeAccessibilityUpdate, SemanticActionRequest,
};
use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::time::Instant;
use incular_core::{
    ErrorDescription, FlutterError, FlutterErrorDetails, InputEvent, KeyboardEvent, Offset,
    RestorationKey,
};
use incular_platform::icon_shortcuts;
use incular_platform::links::{self, DeclaredLinks};
use incular_platform::notifications::DeclaredApp;
use incular_platform::{
    AppLifecycleState, ApplicationActivation, Clipboard, DisplayId, DisplaySnapshot,
    ExternalDragEvent, ExternalDragResponse, FileDialogError, FileDialogOutcome, FileDialogRequest,
    FileDialogRequestId, LaunchActivation, NativeOperationCompletion, NativeRequestId,
    PlatformCapabilities, PlatformEvent, PlatformLifecycle, PlatformOperationError,
    PlatformOperationErrorKind, PlatformOperationResult, SingleInstancePolicy, TextInputClientId,
    TextInputCommand, WindowCommand, WindowEvent, WindowEventKind, WindowFocusDirection,
    WindowFocusEvent, WindowId, WindowLifecycle, WindowOperation, WindowOptions,
};
use incular_rendering::DisplayList;
use incular_widgets::internal::{MouseCursor, PlatformMenuBinding, TreeError, follow_link};
use incular_widgets::{RouteInformation, RouteInformationProvider, View, ViewCollection, Widget};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet, VecDeque},
    rc::{Rc, Weak},
    sync::{Arc, RwLock, atomic::Ordering, mpsc},
};
use tokio::sync::oneshot;

/// The view or semantic node named by a geometry query is not retained.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum SemanticViewLookupError {
    #[error("unknown semantics view {0:?}")]
    UnknownView(WindowId),
    #[error("unknown semantic node {node:?} in view {view:?}")]
    UnknownNode {
        view: WindowId,
        node: incular_semantics::SemanticNodeId,
    },
}

/// An application root that explicitly owns its views.
#[derive(Clone, Debug)]
pub enum ApplicationViewRoot {
    /// One view, mounted in the primary host.
    View(View),
    /// A collection of independently owned views, which may be empty.
    Collection(ViewCollection),
}

impl From<View> for ApplicationViewRoot {
    fn from(view: View) -> Self {
        Self::View(view)
    }
}

impl From<ViewCollection> for ApplicationViewRoot {
    fn from(collection: ViewCollection) -> Self {
        Self::Collection(collection)
    }
}

type WindowFocusHandler = dyn Fn(WindowFocusEvent);

/// Removes a platform window focus observer when dropped.
#[must_use = "retain the subscription to receive window focus events"]
pub struct WindowFocusSubscription {
    _listener: Rc<WindowFocusHandler>,
}

/// A registration handle that can be used during a view focus callback.
#[derive(Clone, Default)]
pub struct WindowFocusObservers(Rc<RefCell<Vec<Weak<WindowFocusHandler>>>>);

impl WindowFocusObservers {
    /// Registers a callback for the next focus notification.
    pub fn observe(
        &self,
        listener: impl Fn(WindowFocusEvent) + 'static,
    ) -> WindowFocusSubscription {
        let listener: Rc<WindowFocusHandler> = Rc::new(listener);
        let mut observers = self.0.borrow_mut();
        observers.retain(|observer| observer.strong_count() != 0);
        observers.push(Rc::downgrade(&listener));
        WindowFocusSubscription {
            _listener: listener,
        }
    }

    fn snapshot(&self) -> Vec<Rc<WindowFocusHandler>> {
        let mut observers = self.0.borrow_mut();
        observers.retain(|observer| observer.strong_count() != 0);
        observers.iter().filter_map(Weak::upgrade).collect()
    }
}

/// Flutter's GestureBinding queues pointer packets while a warm-up frame
/// rebuilds. Key events and window/lifecycle operations are separate.
fn is_pointer_packet(event: &PlatformEvent) -> bool {
    match event {
        PlatformEvent::Input(input) | PlatformEvent::InputAt { input, .. } => matches!(
            input,
            InputEvent::Pointer { .. }
                | InputEvent::PointerWithId { .. }
                | InputEvent::PointerWithMetadata { .. }
                | InputEvent::PointerPanZoom(_)
                | InputEvent::TrackpadGesture(_)
                | InputEvent::Scroll { .. }
                | InputEvent::ScrollAt { .. }
                | InputEvent::PointerScroll(_)
        ),
        PlatformEvent::HoverDevice(_) => true,
        _ => false,
    }
}

struct PendingNativeRequest {
    window_id: WindowId,
    /// Absent for framework-generated requests or abandoned sensitivity futures.
    sender: Option<oneshot::Sender<PlatformOperationResult>>,
    tracks_content_sensitivity: bool,
}

struct PendingFileDialogRequest {
    window_id: WindowId,
    request: FileDialogRequest,
    sender: Option<oneshot::Sender<Result<FileDialogOutcome, FileDialogError>>>,
    cancelled: Arc<std::sync::atomic::AtomicBool>,
}

struct RestorationFrameBarrier {
    scheduler_frame: bool,
    redraws: Vec<WindowId>,
}

/// Owns application services, one Tokio runtime, and multiple retained roots.
/// A root's environment, input/focus, semantics, compositor, frame work, and
/// cancellation scope are window-local; assets, Signals, and Tokio are shared.
pub struct Application {
    error_hook: Option<incular_core::ApplicationErrorHook>,
    pub(crate) scheduler: Rc<RefCell<tasks::TaskScheduler>>,
    pub(crate) registry: Rc<RefCell<WindowRegistry>>,
    pub(crate) manager: WindowManager,
    pub(crate) command_receiver: mpsc::Receiver<QueuedWindowCommand>,
    pub(crate) request_cancellation_receiver: mpsc::Receiver<NativeRequestId>,
    pending_native_requests: RequestRegistry<NativeRequestId, PendingNativeRequest>,
    file_dialog_receiver: mpsc::Receiver<QueuedFileDialogRequest>,
    file_dialog_cancellation_receiver: mpsc::Receiver<FileDialogRequestId>,
    file_dialog_bridge: Arc<FileDialogBridge>,
    pending_file_dialog_requests: RequestRegistry<FileDialogRequestId, PendingFileDialogRequest>,
    active_file_dialog_requests: HashMap<WindowId, FileDialogRequestId>,
    queued_file_dialog_requests: HashMap<WindowId, VecDeque<FileDialogRequestId>>,
    native_file_dialog_requests: VecDeque<NativeFileDialogRequest>,
    global_shortcut_receiver: mpsc::Receiver<QueuedGlobalShortcutRequest>,
    global_shortcut_bridge: Arc<GlobalShortcutBridge>,
    pending_global_shortcut_requests: RequestRegistry<
        crate::global_shortcuts::GlobalShortcutRequestId,
        PendingGlobalShortcutRequest,
    >,
    native_global_shortcut_requests: VecDeque<NativeGlobalShortcutRequest>,
    platform_capabilities: Arc<RwLock<PlatformCapabilities>>,
    application_shell: ApplicationShellService,
    activations: ApplicationActivationService,
    launch_activation: LaunchActivation,
    single_instance_policy: Option<SingleInstancePolicy>,
    declared_links: Option<DeclaredLinks>,
    declared_app: Option<DeclaredApp>,
    declared_icon_shortcuts: Vec<icon_shortcuts::Item>,
    declared_id: Option<&'static str>,
    link_routing: Cell<bool>,
    display_catalog: Arc<RwLock<DisplayCatalog>>,
    pub(crate) simulation_receiver: mpsc::Receiver<simulation::SimulationRequest>,
    pub(crate) simulation_bridge: Arc<simulation::SimulationBridge>,
    pub(crate) simulation_waiters: simulation::SimulationWaiters,
    pub(crate) native_commands: Rc<RefCell<VecDeque<NativeWindowCommand>>>,
    pub(crate) primary_window: WindowId,
    pub(crate) last_window_policy: LastWindowPolicy,
    pub(crate) should_exit: bool,
    pub(crate) close_request: Option<Box<dyn FnMut(WindowId) -> bool>>,
    relative_mouse_motion:
        Option<Box<dyn FnMut(WindowId, incular_platform::RelativeMouseMotionEvent)>>,
    window_focus_observers: WindowFocusObservers,
    pub(crate) dismissals: crate::window_relations::PendingDismissals,
    pub(crate) window_environment_observers:
        crate::window_environment_observers::WindowEnvironmentObservers,
    pub(crate) flutter_route_observers: crate::flutter_navigation::FlutterRouteObservers,
    /// The state the host reports, which every window's runtime follows.
    pub(crate) app_lifecycle: incular_platform::AppLifecycleBinding,
    app_lifecycle_listeners: Vec<incular_platform::AppLifecycleListener>,
    /// The computer is asleep, which Flutter has no state for.
    asleep: bool,
    /// Closing the last window, waiting for the application to agree.
    pub(crate) pending_exit: Option<crate::flutter_app_exit::PendingExit>,
    pub(crate) wake: Option<Arc<dyn RuntimeWake>>,
    pub(crate) memory_pressure_observers: SystemEventObservers,
    pub(crate) status_bar_tap_observers: SystemEventObservers,
    pub(crate) system_ui_change_observers: SystemEventObservers<bool>,
    pub(crate) restoration: Option<restoration::RestorationManager>,
    restoration_frame_barrier: Option<RestorationFrameBarrier>,
    /// True until the first build may read restored values. Only applications
    /// that forget a closed session wait for the shell to tell of it.
    awaits_launch: Option<crate::Signal<bool>>,
    pub(crate) restoration_window_factories:
        HashMap<String, (WindowOptions, RestorableWindowFactory)>,
    pub(crate) profiler: PerformanceProfiler,
    timing_callbacks: Option<crate::FrameTimingCallbacks>,
    pub(crate) hub: PerformanceHub,
    pub(crate) scheduler_counters: ApplicationSchedulerCounters,
    /// Absent until a tool calls a service extension.
    #[cfg(any(debug_assertions, feature = "devtools"))]
    pub(crate) service_extensions: Option<Box<crate::service_extensions::ServiceExtensions>>,
}
impl Drop for Application {
    fn drop(&mut self) {
        self.application_shell.stop();
    }
}
impl Application {
    /// Installs the app's recoverable error hook on its UI thread. It remains
    /// active while the application is owned by the host (including Android
    /// and web after run returns), and is released when the application drops.
    /// Replacing it releases the old hook. Scoped FlutterError handlers take
    /// precedence for framework reports. Typed failure observers remain active.
    /// Errors returned before this call are still ordinary Rust Results.
    #[must_use]
    pub fn on_error(
        mut self,
        handler: impl Fn(&incular_core::FlutterErrorDetails) + 'static,
    ) -> Self {
        self.error_hook = Some(incular_core::ApplicationErrorHook::new(handler));
        self
    }

    /// Installs the hook before running an application constructor, then
    /// transfers ownership to the constructed app.
    pub fn with_error_handler<E>(
        handler: impl Fn(&incular_core::FlutterErrorDetails) + 'static,
        create: impl FnOnce() -> Result<Self, E>,
    ) -> Result<Self, E> {
        let hook = incular_core::ApplicationErrorHook::new(handler);
        let mut app = create()?;
        app.error_hook = Some(hook);
        Ok(app)
    }

    /// Creates an application from a retained root builder.
    ///
    /// The builder runs during construction and may run again whenever state
    /// or environment values read by the builder change. Keep the builder
    /// free of external side effects such as network requests, file writes,
    /// or analytics; put those operations in event callbacks or tasks.
    ///
    /// The mounted application is confined to the UI thread. Send messages
    /// or tasks to the UI instead of moving the application to another thread.
    ///
    /// ```compile_fail,E0277
    /// use incular_core::{Color, Size};
    /// use incular_runtime::Application;
    /// use incular_widgets::Widget;
    ///
    /// let app = Application::new(|_| Widget::box_(Size::new(1.0, 1.0), Color::WHITE)).unwrap();
    /// std::thread::spawn(move || drop(app)).join().unwrap();
    /// ```
    pub fn new(
        build: impl FnMut(&mut BuildContext) -> Widget + 'static,
    ) -> Result<Self, TreeError> {
        Self::new_with_options(WindowOptions::default(), build).map_err(|error| match error {
            WindowError::Tree(error) => error,
            WindowError::Options(_)
            | WindowError::Restoration(_)
            | WindowError::UnknownParent(_)
            | WindowError::UnsupportedKind(_)
            | WindowError::ApplicationStopped => {
                unreachable!("default application options are valid while constructing")
            }
        })
    }

    /// Starts an application with a retained builder for explicit views.
    ///
    /// Return a [`View`], a [`ViewCollection`], or an [`ApplicationViewRoot`]
    /// when the builder switches between them. Unlike [`Self::new`], this
    /// entry point rejects a bare rendering widget at compile time.
    /// An empty collection keeps the primary host but paints no content.
    ///
    /// ```compile_fail,E0277
    /// use incular_runtime::Application;
    /// use incular_widgets::SizedBox;
    /// let _ = Application::with_explicit_views(|_| SizedBox::shrink());
    /// ```
    ///
    /// A key does not change that, so a painted widget cannot leave its view
    /// for the root:
    ///
    /// ```compile_fail,E0277
    /// use incular_core::Color;
    /// use incular_runtime::Application;
    /// use incular_widgets::{ColoredBox, Widget};
    /// let _ = Application::with_explicit_views(|_| {
    ///     Widget::from(ColoredBox::empty(Color::WHITE)).with_key("moved")
    /// });
    /// ```
    ///
    /// A [`ViewAnchor`](incular_widgets::ViewAnchor) belongs inside a view:
    ///
    /// ```compile_fail,E0277
    /// use incular_runtime::Application;
    /// use incular_widgets::{SizedBox, ViewAnchor};
    /// let _ = Application::with_explicit_views(|_| ViewAnchor::new(SizedBox::shrink()));
    /// ```
    pub fn with_explicit_views<R: Into<ApplicationViewRoot>>(
        mut build: impl FnMut(&mut BuildContext) -> R + 'static,
    ) -> Result<Self, TreeError> {
        Self::new(move |context| match build(context).into() {
            ApplicationViewRoot::View(view) => view.into(),
            ApplicationViewRoot::Collection(collection) => collection.into(),
        })
    }

    /// Builds the initial retained root with portable native-window options.
    pub fn new_with_options(
        options: WindowOptions,
        build: impl FnMut(&mut BuildContext) -> Widget + 'static,
    ) -> Result<Self, WindowError> {
        Self::new_inner(options, None, None, build)
    }

    /// Creates an application whose explicitly selected values can survive a
    /// restart. Restoration loads synchronously before the initial root build;
    /// a corrupt, incompatible, or unmigratable snapshot is reported through
    /// diagnostics and simply exposes application defaults instead.
    pub fn new_with_restoration(
        options: WindowOptions,
        restoration: RestorationConfig,
        build: impl FnMut(&mut BuildContext) -> Widget + 'static,
    ) -> Result<Self, WindowError> {
        Self::new_inner(options, Some(restoration), None, build)
    }

    /// Creates a restoration-enabled application whose primary native window
    /// also has a stable application identity. Use this instead of
    /// [`Self::new_with_restoration`] when its logical size/fullscreen state
    /// should be reconstructed across launches.
    pub fn new_restorable(
        restoration_id: WindowRestorationId,
        kind: impl Into<String>,
        options: WindowOptions,
        restoration: RestorationConfig,
        build: impl FnMut(&mut BuildContext) -> Widget + 'static,
    ) -> Result<Self, WindowError> {
        Self::new_inner(
            options,
            Some(restoration),
            Some(RestorableWindowMetadata::new(restoration_id, kind)?),
            build,
        )
    }

    fn new_inner(
        options: WindowOptions,
        restoration_config: Option<RestorationConfig>,
        primary_restoration: Option<RestorableWindowMetadata>,
        mut build: impl FnMut(&mut BuildContext) -> Widget + 'static,
    ) -> Result<Self, WindowError> {
        let awaits_launch = restoration_config
            .as_ref()
            .filter(|config| config.forgets_when_closed())
            .map(|_| crate::Signal::new_framework(true));
        let waiting = awaits_launch.clone();
        let build = move |cx: &mut BuildContext| match &waiting {
            Some(waiting) if waiting.get() => incular_widgets::SizedBox::shrink().into(),
            _ => build(cx),
        };
        let mut application =
            Self::with_primary(tasks::TaskScheduler::new(), restoration_config, |manager| {
                manager
                    .open_window_with_inner(options, build, primary_restoration)
                    .map(|handle| handle.id())
            })?;
        application.awaits_launch = awaits_launch;
        Ok(application)
    }

    /// Adopts an existing standalone runtime without remounting its tree or
    /// replacing its task scheduler. The action callback observes legacy action
    /// IDs on the UI thread; native event handling uses the application host.
    /// Existing reactive builders, focus and queued task completions are retained.
    ///
    /// Adoption transfers ownership; it cannot attach the same runtime twice.
    ///
    /// ```compile_fail,E0382
    /// use incular_runtime::{Application, Runtime};
    /// use incular_widgets::SizedBox;
    ///
    /// let root = Runtime::new(SizedBox::expand().into()).unwrap();
    /// let _first = Application::from_runtime(root, |_| {});
    /// let _second = Application::from_runtime(root, |_| {});
    /// ```
    pub fn from_runtime(
        mut runtime: Runtime,
        on_action: impl FnMut(incular_widgets::internal::ActionId) + 'static,
    ) -> Self {
        runtime.legacy_action_handler = Some(Box::new(on_action));
        Self::with_primary(runtime.scheduler.clone(), None, |manager| {
            Ok(manager.adopt_runtime(runtime))
        })
        .expect("adopting a mounted runtime with default window options is infallible")
    }

    fn with_primary(
        scheduler: Rc<RefCell<tasks::TaskScheduler>>,
        restoration_config: Option<RestorationConfig>,
        create: impl FnOnce(&WindowManager) -> Result<WindowId, WindowError>,
    ) -> Result<Self, WindowError> {
        // A page shows no panic message on its own. The first build may
        // already panic, or fail into an application's `expect`.
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        console_error_panic_hook::set_once();
        let restoration = restoration_config.map(restoration::RestorationManager::load);
        if let Some(restoration) = &restoration {
            restoration.attach_scheduler(&scheduler);
        }
        let registry = Rc::new(RefCell::new(WindowRegistry::default()));
        let native_commands = Rc::new(RefCell::new(VecDeque::new()));
        let (sender, command_receiver) = mpsc::channel();
        let (cancellation_sender, request_cancellation_receiver) = mpsc::channel();
        let (file_dialog_sender, file_dialog_receiver) = mpsc::channel();
        let (file_dialog_cancellation_sender, file_dialog_cancellation_receiver) = mpsc::channel();
        let file_dialog_bridge = Arc::new(FileDialogBridge::new(
            file_dialog_sender,
            file_dialog_cancellation_sender,
        ));
        let (global_shortcut_sender, global_shortcut_receiver) = mpsc::channel();
        let global_shortcut_bridge = Arc::new(GlobalShortcutBridge::new(global_shortcut_sender));
        let (simulation_sender, simulation_receiver) = mpsc::channel();
        let simulation_bridge = Arc::new(simulation::SimulationBridge::new(simulation_sender));
        let platform_capabilities = Arc::new(RwLock::new(PlatformCapabilities::default()));
        let application_shell = ApplicationShellService::new(platform_capabilities.clone());
        let activations = ApplicationActivationService::default();
        let display_catalog = Arc::new(RwLock::new(DisplayCatalog::default()));
        let application_lifecycle = Rc::new(std::cell::Cell::new(
            crate::application_types::ApplicationLifecycle::Starting,
        ));
        let app_lifecycle = incular_platform::AppLifecycleBinding::default();
        let bridge = Arc::new(WindowCommandBridge::new(sender, cancellation_sender));
        let hub = PerformanceHub::new();
        let overlay_hub = hub.clone();
        let masked_hub = hub.clone();
        let masked_overlay =
            RefCell::new(crate::profile_overlay::MaskedPerformanceOverlay::default());
        let performance_overlay = incular_widgets::internal::HostPerformanceOverlay::new(
            hub.automatic_overlay_source(),
            move || overlay_widget(&overlay_hub.snapshot()),
        )
        .with_masked_builder(move |mask| {
            masked_overlay
                .borrow_mut()
                .build(&masked_hub.snapshot(), mask)
        });
        let manager = WindowManager {
            registry: Rc::downgrade(&registry),
            scheduler: scheduler.clone(),
            bridge,
            file_dialog_bridge: file_dialog_bridge.clone(),
            global_shortcut_bridge: global_shortcut_bridge.clone(),
            application_shell: application_shell.clone(),
            native_commands: native_commands.clone(),
            restoration: restoration.clone(),
            application_capabilities: platform_capabilities.clone(),
            displays: display_catalog.clone(),
            application_lifecycle,
            app_lifecycle: app_lifecycle.observers(),
            global_semantics: Rc::default(),
            pending_platform_menu_intents: Rc::default(),
            performance_overlay,
            relations_changed: Rc::default(),
        };
        incular_assets::register_root_license_notices(|error| {
            // Applications that do not ship a bundled notice still expose
            // their explicit license collectors.
            if !matches!(error, incular_assets::AssetError::NotFound(_)) {
                incular_core::FlutterError::report_error(
                    &incular_core::FlutterErrorDetails::new(error.to_string())
                        .library("services library")
                        .context(incular_core::ErrorDescription::new(
                            "while loading bundled license notices",
                        )),
                );
            }
        });
        let primary_window = create(&manager)?;
        Ok(Self {
            error_hook: None,
            scheduler,
            registry,
            manager,
            command_receiver,
            request_cancellation_receiver,
            pending_native_requests: RequestRegistry::new(),
            file_dialog_receiver,
            file_dialog_cancellation_receiver,
            file_dialog_bridge,
            pending_file_dialog_requests: RequestRegistry::new(),
            active_file_dialog_requests: HashMap::new(),
            queued_file_dialog_requests: HashMap::new(),
            native_file_dialog_requests: VecDeque::new(),
            global_shortcut_receiver,
            global_shortcut_bridge,
            pending_global_shortcut_requests: RequestRegistry::new(),
            native_global_shortcut_requests: VecDeque::new(),
            platform_capabilities,
            application_shell,
            activations,
            launch_activation: LaunchActivation::current_process(),
            single_instance_policy: None,
            declared_links: None,
            declared_app: None,
            declared_icon_shortcuts: Vec::new(),
            declared_id: None,
            link_routing: Cell::new(true),
            display_catalog,
            simulation_receiver,
            simulation_bridge,
            simulation_waiters: simulation::SimulationWaiters::default(),
            native_commands,
            primary_window,
            last_window_policy: LastWindowPolicy::ExitOnLastWindow,
            should_exit: false,
            close_request: None,
            relative_mouse_motion: None,
            window_focus_observers: WindowFocusObservers::default(),
            dismissals: Default::default(),
            window_environment_observers: Default::default(),
            flutter_route_observers: Default::default(),
            app_lifecycle,
            app_lifecycle_listeners: Vec::new(),
            asleep: false,
            pending_exit: None,
            wake: None,
            memory_pressure_observers: SystemEventObservers::memory_pressure(),
            status_bar_tap_observers: SystemEventObservers::status_bar_tap(),
            system_ui_change_observers: SystemEventObservers::system_ui_change(),
            restoration,
            restoration_frame_barrier: None,
            awaits_launch: None,
            restoration_window_factories: HashMap::new(),
            profiler: PerformanceProfiler::new(ProfilerMode::Normal),
            timing_callbacks: None,
            hub,
            scheduler_counters: ApplicationSchedulerCounters::default(),
            #[cfg(any(debug_assertions, feature = "devtools"))]
            service_extensions: None,
        })
    }

    /// Adds an independent retained root. Native creation is deferred until a
    /// desktop adapter reaches an active Winit event-loop callback.
    pub fn open_window(
        &mut self,
        options: WindowOptions,
        root: Widget,
    ) -> Result<WindowHandle, WindowError> {
        self.manager.open_window(options, root)
    }

    /// Adds an independent declarative root with its own window environment
    /// and cancellation scope.
    pub fn open_window_with(
        &mut self,
        options: WindowOptions,
        build: impl FnMut(&mut BuildContext) -> Widget + 'static,
    ) -> Result<WindowHandle, WindowError> {
        self.manager.open_window_with(options, build)
    }

    /// Opens an auxiliary window with a stable restoration ID. A normal user
    /// close removes this descriptor and its window-scoped values from the
    /// next session; application shutdown preserves currently active
    /// restorable windows.
    pub fn open_restorable_window_with(
        &mut self,
        restoration_id: WindowRestorationId,
        kind: impl Into<String>,
        options: WindowOptions,
        build: impl FnMut(&mut BuildContext) -> Widget + 'static,
    ) -> Result<WindowHandle, WindowError> {
        self.manager
            .open_restorable_window_with(restoration_id, kind, options, build)
    }

    /// Registers an in-memory factory for one stable auxiliary window kind.
    /// Builders remain ordinary closures and are never stored in a snapshot.
    pub fn register_restorable_window_factory(
        &mut self,
        kind: impl Into<String>,
        options: WindowOptions,
        factory: impl Fn(&mut BuildContext) -> Widget + 'static,
    ) -> Result<(), WindowError> {
        let kind = kind.into();
        if kind.trim().is_empty() || kind.chars().any(char::is_control) {
            return Err(WindowError::Restoration(
                "window factory kind must be a non-empty printable stable identifier".to_owned(),
            ));
        }
        let factory: RestorableWindowFactory = Rc::new(move |context: &mut BuildContext| {
            incular_core::hot_reload::call_with(&mut &factory, context)
        });
        self.restoration_window_factories
            .insert(kind, (options, factory));
        Ok(())
    }

    /// Restores all persisted auxiliary windows whose stable factories have
    /// been registered. Call this after registration and before entering the
    /// native runner; it therefore cannot flash a default auxiliary UI before
    /// restore. Unknown kinds, unparseable ids, and duplicate descriptors are
    /// skipped safely and counted in diagnostics; only a genuine window-open
    /// failure aborts the remaining restores.
    pub fn restore_restorable_windows(&mut self) -> Result<usize, WindowError> {
        let Some(restoration) = self.restoration.clone() else {
            return Ok(0);
        };
        let mut active = self
            .registry
            .borrow()
            .slots
            .iter()
            .filter_map(|slot| slot.record.as_ref())
            .filter_map(|record| record.restoration.as_ref())
            .map(|metadata| metadata.id.as_key().as_str().to_owned())
            .collect::<HashSet<_>>();
        let descriptors = restoration.windows();
        let mut restored = 0;
        for descriptor in descriptors {
            if !active.insert(descriptor.restoration_id.clone()) {
                continue;
            }
            let restoration_id = match WindowRestorationId::new(descriptor.restoration_id) {
                Ok(id) => id,
                Err(_) => {
                    restoration.note_skipped_window();
                    continue;
                }
            };
            let Some((options, factory)) = self
                .restoration_window_factories
                .get(&descriptor.kind)
                .cloned()
            else {
                restoration.note_skipped_window();
                continue;
            };
            let kind = descriptor.kind;
            let factory = factory.clone();
            self.manager
                .open_restorable_window_with(restoration_id, kind, options, move |cx| {
                    factory(cx)
                })?;
            restored += 1;
        }
        Ok(restored)
    }

    #[must_use]
    pub const fn primary_window(&self) -> WindowId {
        self.primary_window
    }

    #[must_use]
    pub fn active_window_ids(&self) -> Vec<WindowId> {
        self.registry.borrow().ids()
    }

    /// Replaces a host's reusable snapshot of active windows in slot order.
    #[doc(hidden)]
    pub fn active_window_ids_into(&self, ids: &mut Vec<WindowId>) {
        ids.clear();
        ids.extend(self.registry.borrow().iter_ids());
    }

    /// Enumerates the retained side windows attached directly to this owner.
    #[must_use]
    pub fn auxiliary_window_ids(&self, owner: WindowId) -> Vec<WindowId> {
        self.registry.borrow().children(owner).collect()
    }

    /// Queries retained pointer geometry in one window's logical coordinates.
    ///
    /// A live window returns a hit result even if the point misses its
    /// content. A missing, foreign, or retired window returns `None`. This
    /// does not deliver input, change focus, or run layout.
    #[must_use]
    pub fn hit_test_in_view(
        &self,
        window_id: WindowId,
        point: Offset,
    ) -> Option<crate::PointerHitTest> {
        let registry = self.registry.borrow();
        let record = registry.get(window_id)?;
        if matches!(
            record.lifecycle,
            WindowLifecycle::Closing | WindowLifecycle::Closed
        ) {
            return None;
        }
        Some(record.runtime.tree().pointer_hit_test(point))
    }

    /// Returns a thread-safe command handle for one live Incular window.
    #[must_use]
    pub fn window_handle(&self, window_id: WindowId) -> Option<WindowHandle> {
        self.manager.handle(window_id)
    }

    /// Effective retained cursor for the window's current hover position.
    /// Native adapters use this after input and frame updates; applications
    /// should normally express cursor intent through `MouseRegion` instead.
    #[doc(hidden)]
    #[must_use]
    pub fn window_mouse_cursor(&self, window_id: WindowId) -> Option<MouseCursor> {
        self.registry
            .borrow()
            .get(window_id)
            .map(|record| record.runtime.effective_mouse_cursor())
    }

    /// Whether a window's app used its last key press, so that the text which
    /// came with the key is not typed.
    #[doc(hidden)]
    #[must_use]
    pub fn window_key_press_handled(&self, window_id: WindowId) -> bool {
        self.registry
            .borrow()
            .get(window_id)
            .is_some_and(|record| record.runtime.key_press_handled())
    }

    /// Returns the default application-menu bridges mounted in one retained
    /// window root. Desktop adapters bind them to their native menu delegate.
    #[doc(hidden)]
    #[must_use]
    pub fn platform_menu_bindings(&self, window_id: WindowId) -> Vec<PlatformMenuBinding> {
        self.registry
            .borrow()
            .get(window_id)
            .map_or_else(Vec::new, |record| record.runtime.platform_menu_bindings())
    }

    /// Returns the latest backend capability snapshot for application-level
    /// services. Before a native backend attaches, fields are `Unknown`.
    #[must_use]
    pub fn platform_capabilities(&self) -> PlatformCapabilities {
        *self
            .platform_capabilities
            .read()
            .expect("application capability snapshot lock")
    }

    /// Returns the application-scoped activation stream. Native open-file,
    /// deep-link, reopen, secondary-launch, and global-shortcut events all use
    /// this one ordered delivery path rather than a window input queue.
    #[must_use]
    pub fn activations(&self) -> ApplicationActivationService {
        self.activations.clone()
    }

    /// Returns the application-scoped native global shortcut service.
    #[must_use]
    pub fn global_shortcuts(&self) -> GlobalShortcutService {
        GlobalShortcutService::new(
            self.global_shortcut_bridge.clone(),
            self.platform_capabilities.clone(),
        )
    }

    /// Returns the application-owned native shell service. Tray/status items,
    /// notifications, and taskbar/Dock state are independent of retained widget
    /// lifetime and may therefore be created before or after windows.
    #[must_use]
    pub fn application_shell(&self) -> ApplicationShellService {
        self.application_shell.clone()
    }

    #[doc(hidden)]
    pub fn take_native_application_shell_requests(&self) -> Vec<NativeApplicationShellRequest> {
        self.application_shell.take_native_requests()
    }

    #[doc(hidden)]
    pub fn complete_application_shell_request(&self, completion: NativeApplicationShellCompletion) {
        self.application_shell.complete(completion);
    }

    #[doc(hidden)]
    pub fn handle_application_shell_event(&self, event: NativeApplicationShellEvent) -> bool {
        self.application_shell.handle_native_event(event)
    }

    /// Replaces the launch payload that the desktop runner publishes for this
    /// process. This is useful for custom launchers which already classified
    /// document or URL arguments and want to preserve those semantics.
    pub fn set_launch_activation(&mut self, activation: LaunchActivation) {
        self.launch_activation = activation;
    }

    #[doc(hidden)]
    #[must_use]
    pub fn launch_activation(&self) -> LaunchActivation {
        self.launch_activation.clone()
    }

    /// Enables or disables optional single-instance forwarding. Incular never
    /// enforces this policy unless the application explicitly supplies one.
    pub fn set_single_instance_policy(&mut self, policy: Option<SingleInstancePolicy>) {
        self.single_instance_policy = policy;
    }

    /// Tells which schemes the app declares, for Windows and Linux. The app may
    /// have been started by such a link, and a second process passes its link
    /// on to the first.
    #[doc(hidden)]
    pub fn declare_links(&mut self, links: Option<DeclaredLinks>) {
        if let Some(links) = &links
            && self.launch_activation.urls().is_empty()
            && let Some(link) = links.launch_link(self.launch_activation.arguments())
        {
            self.launch_activation = self.launch_activation.clone().with_urls([link]);
        }
        self.declared_links = links;
    }

    #[doc(hidden)]
    #[must_use]
    pub const fn declared_links(&self) -> Option<&DeclaredLinks> {
        self.declared_links.as_ref()
    }

    /// Tells the app's id and name, which notifications on Windows and Linux
    /// need.
    #[doc(hidden)]
    pub fn declare_app(&mut self, app: Option<DeclaredApp>) {
        self.declared_app = app;
    }

    #[doc(hidden)]
    #[must_use]
    pub const fn declared_app(&self) -> Option<&DeclaredApp> {
        self.declared_app.as_ref()
    }

    /// Tells which shortcuts the app declares, for Windows and macOS, where the
    /// app itself shows them.
    #[doc(hidden)]
    pub fn declare_icon_shortcuts(&mut self, shortcuts: Vec<icon_shortcuts::Item>) {
        self.declared_icon_shortcuts = shortcuts;
    }

    #[doc(hidden)]
    #[must_use]
    pub fn declared_icon_shortcuts(&self) -> &[icon_shortcuts::Item] {
        &self.declared_icon_shortcuts
    }

    /// Tells the app's id, under which desktops keep its data.
    #[doc(hidden)]
    pub const fn declare_id(&mut self, id: Option<&'static str>) {
        self.declared_id = id;
    }

    #[doc(hidden)]
    #[must_use]
    pub const fn declared_id(&self) -> Option<&'static str> {
        self.declared_id
    }

    /// Whether the outermost mounted `Router` follows the links that open the
    /// app, which it does unless this or [`Self::bridge_activation_routes`]
    /// turns it off.
    pub fn set_link_routing(&mut self, enabled: bool) {
        self.link_routing.set(enabled);
    }

    #[must_use]
    pub fn single_instance_policy(&self) -> Option<&SingleInstancePolicy> {
        self.single_instance_policy.as_ref()
    }

    /// Connects URL activations to an existing Router platform-route provider.
    ///
    /// The application supplies URL-to-route interpretation. This keeps deep
    /// link parsing in the route layer and prevents desktop adapters from
    /// acquiring application navigation policy. The router stops following links
    /// by itself, also once the bridge is dropped; [`Self::set_link_routing`]
    /// turns that on again.
    #[must_use]
    pub fn bridge_activation_routes(
        &self,
        provider: Rc<dyn RouteInformationProvider>,
        map: impl Fn(&str) -> Option<RouteInformation> + 'static,
    ) -> ActivationRouteBridge {
        self.link_routing.set(false);
        ActivationRouteBridge::new(&self.activations, provider, map)
    }

    /// Publishes a normalized activation from a native/application host. This
    /// method is public only for platform embedders and deterministic tests;
    /// normal application code observes [`Self::activations`] instead.
    #[doc(hidden)]
    pub fn handle_application_activation(&mut self, activation: ApplicationActivation) {
        let routed = self.link_routing.get();
        for url in activation.urls().iter().filter(|url| links::is_link(url)) {
            links::deliver(url);
            if routed {
                follow_link(url);
            }
        }
        self.activations.publish(activation);
    }

    /// Replaces the backend's immutable connected-display snapshot.
    ///
    /// Display IDs are allocated/generationally managed by the native backend.
    /// Replacing the snapshot immediately invalidates removed IDs at this API
    /// boundary; a later display using the same slot must have a new generation.
    /// Replaces the native backend's immutable display snapshot catalog.
    ///
    /// This is public for sibling platform adapters and headless/test hosts; UI
    /// code should read displays through [`Application::displays`] or a
    /// [`WindowHandle`](crate::WindowHandle), not manufacture native topology.
    #[doc(hidden)]
    pub fn publish_displays(
        &mut self,
        displays: impl IntoIterator<Item = DisplaySnapshot>,
        primary: Option<DisplayId>,
    ) {
        self.display_catalog
            .write()
            .expect("display catalog lock")
            .replace(displays, primary);
    }

    #[must_use]
    pub fn displays(&self) -> Vec<DisplaySnapshot> {
        self.display_catalog
            .read()
            .expect("display catalog lock")
            .all()
    }

    #[must_use]
    pub fn display(&self, id: DisplayId) -> Option<DisplaySnapshot> {
        self.display_catalog
            .read()
            .expect("display catalog lock")
            .get(id)
    }

    #[must_use]
    pub fn primary_display(&self) -> Option<DisplaySnapshot> {
        self.display_catalog
            .read()
            .expect("display catalog lock")
            .primary()
    }

    #[must_use]
    pub fn current_display(&self, window_id: WindowId) -> Option<DisplaySnapshot> {
        let display_id = self
            .window_handle(window_id)?
            .observed_state()
            .current_display?;
        self.display(display_id)
    }

    /// Publishes one backend/session capability snapshot and applies it to all
    /// currently live windows. Custom embedders may call this before entering
    /// their native event loop.
    pub fn set_platform_capabilities(&mut self, capabilities: PlatformCapabilities) {
        *self
            .platform_capabilities
            .write()
            .expect("application capability snapshot lock") = capabilities;
        let retired = self
            .registry
            .borrow_mut()
            .slots
            .iter_mut()
            .filter_map(|slot| slot.record.as_mut()?.publish_capabilities(capabilities))
            .collect::<Vec<_>>();
        for pending in retired {
            self.retire_content_sensitivity(pending);
        }
    }

    /// Returns the capability snapshot associated with one live window.
    #[must_use]
    pub fn window_capabilities(&self, window_id: WindowId) -> Option<PlatformCapabilities> {
        let registry = self.registry.borrow();
        let record = registry.get(window_id)?;
        Some(
            *record
                .capabilities
                .read()
                .expect("window capability snapshot lock"),
        )
    }

    /// Overrides capabilities for one live window when native support depends
    /// on that concrete surface/session rather than the application backend.
    pub fn set_window_capabilities(
        &mut self,
        window_id: WindowId,
        capabilities: PlatformCapabilities,
    ) -> bool {
        let Some(retired) = self.with_window_mut(window_id, |record| {
            record.publish_capabilities(capabilities)
        }) else {
            return false;
        };
        if let Some(pending) = retired {
            self.retire_content_sensitivity(pending);
        }
        true
    }

    /// Publishes the native adapter's resolved presentation for the visible
    /// semantic transients in one retained window. Custom embedders should
    /// replace the complete snapshot after each host-negotiation pass.
    pub fn set_transient_presentations(
        &mut self,
        window_id: WindowId,
        presentations: Vec<TransientPresentationResolution>,
    ) -> bool {
        self.with_window_mut(window_id, |record| {
            let native = presentations
                .iter()
                .filter_map(|presentation| {
                    (presentation.resolved == ResolvedTransientPresentation::Native)
                        .then_some(presentation.id)
                })
                .collect::<Vec<_>>();
            record.runtime.set_native_transient_presentations(native);
            *record
                .transient_presentations
                .write()
                .expect("transient presentation snapshot lock") = presentations;
        })
        .is_some()
    }

    /// Publishes the desktop bounds a confirmed native transient may use for
    /// collision placement. Bounds are parent-view-local logical geometry.
    pub fn set_native_transient_bounds(
        &mut self,
        window_id: WindowId,
        bounds: Option<incular_core::Rect>,
    ) -> bool {
        self.with_window_mut(window_id, |record| {
            record.runtime.set_native_transient_bounds(bounds)
        })
        .unwrap_or(false)
    }

    /// Development-only, read-only view of application windows.  Keeping this
    /// extraction here means platform runners never need to reach into the
    /// retained-window registry.
    #[cfg(feature = "devtools")]
    #[must_use]
    pub fn devtools_windows(&self) -> Vec<incular_devtools_protocol::WindowSummary> {
        self.active_window_ids()
            .into_iter()
            .filter_map(|id| {
                self.window_diagnostics(id)
                    .map(|window| incular_devtools_protocol::WindowSummary {
                        id: incular_devtools_protocol::DevWindowId::new(
                            u64::from(id.index()) + 1,
                            u64::from(id.generation()),
                        ),
                        title: window.title,
                        logical_size: [window.logical_size.width, window.logical_size.height],
                        scale_factor: window.scale_factor,
                    })
            })
            .collect()
    }

    /// Changes only when the retained window set changes, including when
    /// a replacement takes the same slot as a closed window.
    #[cfg(feature = "devtools")]
    pub fn devtools_window_membership_revision(&self) -> u64 {
        let registry = self.registry.borrow();
        registry.windows_created + registry.windows_closed
    }

    /// Extracts one window's retained widget tree for DevTools.  The method
    /// performs no layout, paint, or allocation proportional to the entire
    /// application beyond the explicit bounded protocol snapshot.
    #[cfg(feature = "devtools")]
    pub fn devtools_widget_tree(
        &self,
        window: incular_devtools_protocol::DevWindowId,
    ) -> Result<Vec<incular_devtools_protocol::TreeDelta>, incular_devtools_protocol::ErrorCode>
    {
        use incular_devtools_protocol::{ErrorCode, TreeDelta};
        self.with_devtools_window_tree(window, |tree| {
            let root = tree.root().ok_or(ErrorCode::UnknownId)?;
            let (mut nodes, truncated) = tree.devtools_snapshot(root, false);
            let root = nodes.first().cloned().ok_or(ErrorCode::UnknownId)?;
            nodes.remove(0);
            Ok(vec![TreeDelta::Snapshot {
                window,
                root: Box::new(root),
                nodes,
                truncated,
            }])
        })?
    }

    /// Traverses one mounted window's exact ancestry without subscribing to
    /// tree snapshots or materializing any new layout.
    #[cfg(feature = "devtools")]
    pub fn devtools_parent_chain(
        &self,
        window: incular_devtools_protocol::DevWindowId,
        id: incular_devtools_protocol::DevWidgetId,
    ) -> Result<
        Vec<incular_devtools_protocol::InspectorPathNode>,
        incular_devtools_protocol::ErrorCode,
    > {
        self.devtools_inspect_mounted(window, id, |tree, element| {
            tree.devtools_parent_chain(element)
        })
    }

    /// Returns one mounted element's immediate inspector-visible children.
    #[cfg(feature = "devtools")]
    pub fn devtools_inspector_children(
        &self,
        window: incular_devtools_protocol::DevWindowId,
        id: incular_devtools_protocol::DevWidgetId,
    ) -> Result<Vec<incular_devtools_protocol::InspectorNode>, incular_devtools_protocol::ErrorCode>
    {
        self.devtools_inspect_mounted(window, id, |tree, element| {
            tree.devtools_inspector_children(element)
        })
    }

    /// Returns the next visible source-local nodes in the window's Inspector
    /// summary. A caller can start at the retained root and query each branch
    /// without requesting a new build, layout, or full tree serialization.
    #[cfg(feature = "devtools")]
    pub fn devtools_inspector_summary_children(
        &self,
        window: incular_devtools_protocol::DevWindowId,
        id: incular_devtools_protocol::DevWidgetId,
        roots: &incular_widgets::FlutterInspectorProjectRoots,
    ) -> Result<Vec<incular_devtools_protocol::InspectorNode>, incular_devtools_protocol::ErrorCode>
    {
        self.devtools_inspect_mounted(window, id, |tree, element| {
            tree.devtools_inspector_summary_children(element, roots)
        })
    }

    #[cfg(feature = "devtools")]
    fn devtools_inspect_mounted<T>(
        &self,
        window: incular_devtools_protocol::DevWindowId,
        id: incular_devtools_protocol::DevWidgetId,
        inspect: impl FnOnce(
            &incular_widgets::internal::WidgetTree,
            incular_widgets::internal::ElementId,
        ) -> Result<T, incular_devtools_protocol::ErrorCode>,
    ) -> Result<T, incular_devtools_protocol::ErrorCode> {
        use incular_devtools_protocol::ErrorCode;
        self.with_devtools_window_tree(window, |tree| {
            let element = tree.devtools_resolve_id(id).ok_or(ErrorCode::StaleId)?;
            inspect(tree, element)
        })?
    }

    /// Cheap selected-node sample for the Inspector's live layout refresh.
    #[cfg(feature = "devtools")]
    pub fn devtools_window_node_state(
        &self,
        window: incular_devtools_protocol::DevWindowId,
        id: incular_devtools_protocol::DevWidgetId,
    ) -> Option<incular_devtools_protocol::ElementState> {
        self.devtools_inspect_mounted(window, id, |tree, element| {
            tree.devtools_element_state(element)
                .ok_or(incular_devtools_protocol::ErrorCode::StaleId)
        })
        .ok()
    }

    /// Returns curated details for a live DevTools element id, rejecting stale
    /// ids before touching the retained tree.
    #[cfg(feature = "devtools")]
    pub fn devtools_node_details(
        &self,
        id: incular_devtools_protocol::DevWidgetId,
    ) -> Result<incular_devtools_protocol::NodeDetails, incular_devtools_protocol::ErrorCode> {
        for window in self.active_window_ids() {
            let registry = self.registry.borrow();
            let Some(record) = registry.get(window) else {
                continue;
            };
            let tree = record.runtime.tree();
            if let Some(element) = tree.devtools_resolve_id(id) {
                let mut details = tree
                    .devtools_node_details(
                        element,
                        id,
                        incular_devtools_protocol::DevWindowId::new(
                            u64::from(window.index()) + 1,
                            u64::from(window.generation()),
                        ),
                    )
                    .ok_or(incular_devtools_protocol::ErrorCode::StaleId)?;
                let root = record.runtime.devtools_reactive_root();
                details.consumed_signals = crate::devtools_registry::with_all(|signals| {
                    signals
                        .iter()
                        .filter(|(_, registration)| {
                            (registration.subscribers)().into_iter().any(
                                |(subscriber_root, subscriber)| {
                                    subscriber_root == root && subscriber == element
                                },
                            )
                        })
                        .map(|(signal_id, _)| {
                            incular_devtools_protocol::DevSignalId::new(*signal_id, 1)
                        })
                        .collect()
                });
                return Ok(details);
            }
        }
        Err(incular_devtools_protocol::ErrorCode::StaleId)
    }

    /// Applies a supported temporary property override to one live retained
    /// node. Generational IDs make stale edits fail closed.
    #[cfg(feature = "devtools")]
    pub fn devtools_edit_property(
        &mut self,
        id: incular_devtools_protocol::DevWidgetId,
        name: &str,
        value: &incular_devtools_protocol::DebugValue,
    ) -> bool {
        let mut registry = self.registry.borrow_mut();
        for slot in &mut registry.slots {
            let Some(record) = slot.record.as_mut() else {
                continue;
            };
            if record.runtime.devtools_edit_property(id, name, value) {
                return true;
            }
        }
        false
    }

    /// Restores one overridden property and forgets the override, so a later
    /// application rebuild no longer re-applies it.
    #[cfg(feature = "devtools")]
    pub fn devtools_revert_property(
        &mut self,
        id: incular_devtools_protocol::DevWidgetId,
        name: &str,
        original: &incular_devtools_protocol::DebugValue,
    ) -> bool {
        let mut registry = self.registry.borrow_mut();
        for slot in &mut registry.slots {
            let Some(record) = slot.record.as_mut() else {
                continue;
            };
            if record.runtime.devtools_revert_property(id, name, original) {
                return true;
            }
        }
        false
    }

    /// Reads the exact world-space bounds for the selected-widget overlay.
    #[cfg(feature = "devtools")]
    pub fn devtools_node_bounds(
        &self,
        id: incular_devtools_protocol::DevWidgetId,
    ) -> Option<[f32; 4]> {
        for window in self.active_window_ids() {
            let registry = self.registry.borrow();
            let Some(record) = registry.get(window) else {
                continue;
            };
            let tree = record.runtime.tree();
            if let Some(element) = tree.devtools_resolve_id(id) {
                return tree.element_bounds(element).map(|bounds| {
                    [
                        bounds.origin.x,
                        bounds.origin.y,
                        bounds.size.width,
                        bounds.size.height,
                    ]
                });
            }
        }
        None
    }

    /// Read-only retained geometry for selected-node debug adornments.
    #[cfg(feature = "devtools")]
    pub fn devtools_node_overlay_geometry(
        &self,
        id: incular_devtools_protocol::DevWidgetId,
    ) -> Option<incular_widgets::devtools::DevOverlayGeometry> {
        for window in self.active_window_ids() {
            let registry = self.registry.borrow();
            let Some(record) = registry.get(window) else {
                continue;
            };
            let tree = record.runtime.tree();
            if let Some(element) = tree.devtools_resolve_id(id) {
                return tree.devtools_overlay_geometry(element);
            }
        }
        None
    }

    #[cfg(feature = "devtools")]
    fn with_devtools_window_target<T>(
        &self,
        window: WindowId,
        id: incular_devtools_protocol::DevWidgetId,
        read: impl FnOnce(
            &incular_widgets::internal::WidgetTree,
            incular_widgets::internal::ElementId,
        ) -> Option<T>,
    ) -> Option<T> {
        let registry = self.registry.borrow();
        let tree = registry.get(window)?.runtime.tree();
        read(tree, tree.devtools_resolve_id(id)?)
    }

    /// Reads a target only in the window named by an inspector request.
    #[cfg(feature = "devtools")]
    pub fn devtools_window_node_overlay_geometry(
        &self,
        window: WindowId,
        id: incular_devtools_protocol::DevWidgetId,
    ) -> Option<incular_widgets::devtools::DevOverlayGeometry> {
        self.with_devtools_window_target(window, id, |tree, node| {
            tree.devtools_overlay_geometry(node)
        })
    }

    /// Returns the live type label behind a window-local inspector id.
    #[cfg(feature = "devtools")]
    pub fn devtools_window_node_type_name(
        &self,
        window: WindowId,
        id: incular_devtools_protocol::DevWidgetId,
    ) -> Option<String> {
        self.with_devtools_window_target(window, id, |tree, node| {
            tree.devtools_node_type_name(node)
        })
    }

    /// Retained subtree layout bounds, limited to the requested view.
    #[cfg(feature = "devtools")]
    pub fn devtools_window_node_subtree_layout_bounds(
        &self,
        window: WindowId,
        id: incular_devtools_protocol::DevWidgetId,
        limit: usize,
    ) -> Option<Vec<[f32; 4]>> {
        self.with_devtools_window_target(window, id, |tree, node| {
            Some(tree.devtools_subtree_layout_bounds(node, limit))
        })
    }

    /// Bounded exact retained layout rectangles for one target window. The
    /// platform adapter consumes these in its compositor-only overlay pass;
    /// no widget, layout or semantics state changes as a consequence.
    #[cfg(feature = "devtools")]
    pub fn devtools_window_layout_bounds(&self, window: WindowId, limit: usize) -> Vec<[f32; 4]> {
        self.registry
            .borrow()
            .get(window)
            .map(|record| record.runtime.tree().devtools_layout_bounds(limit))
            .unwrap_or_default()
    }

    #[cfg(feature = "devtools")]
    pub fn devtools_window_semantics_bounds(
        &self,
        window: WindowId,
        limit: usize,
    ) -> Vec<[f32; 4]> {
        self.registry
            .borrow()
            .get(window)
            .map(|record| record.runtime.tree().devtools_semantics_bounds(limit))
            .unwrap_or_default()
    }

    #[cfg(feature = "devtools")]
    pub fn devtools_window_hit_regions(&self, window: WindowId, limit: usize) -> Vec<[f32; 4]> {
        self.registry
            .borrow()
            .get(window)
            .map(|record| record.runtime.tree().devtools_hit_regions(limit))
            .unwrap_or_default()
    }

    #[cfg(feature = "devtools")]
    pub fn devtools_window_scroll_viewports(
        &self,
        window: WindowId,
        limit: usize,
    ) -> Vec<[f32; 4]> {
        self.registry
            .borrow()
            .get(window)
            .map(|record| record.runtime.tree().devtools_scroll_viewports(limit))
            .unwrap_or_default()
    }

    #[cfg(feature = "devtools")]
    pub fn devtools_window_layer_bounds(&self, window: WindowId, limit: usize) -> Vec<[f32; 4]> {
        self.registry
            .borrow()
            .get(window)
            .map(|record| record.runtime.tree().devtools_layer_bounds(limit))
            .unwrap_or_default()
    }

    /// Bounded existing per-node work counters for target-side phase flashes.
    #[cfg(feature = "devtools")]
    pub fn devtools_window_phase_nodes(
        &self,
        window: WindowId,
        limit: usize,
    ) -> Vec<incular_widgets::devtools::DevPhaseNode> {
        self.registry
            .borrow()
            .get(window)
            .map(|record| record.runtime.tree().devtools_phase_nodes(limit))
            .unwrap_or_default()
    }

    /// Enables one bounded per-node Deep trace for the next frame of this
    /// window. Normal/Performance profiler modes never call this, so the hot
    /// path has only compile-time-gated instrumentation checks.
    #[cfg(feature = "devtools")]
    pub fn devtools_begin_deep_trace(&mut self, window: WindowId, max_events: usize) -> bool {
        self.with_window_mut(window, |record| {
            record.runtime.tree_mut().begin_deep_trace(max_events);
        })
        .is_some()
    }

    /// Takes the completed per-node trace without cloning its event buffer.
    #[cfg(feature = "devtools")]
    pub fn devtools_take_deep_trace(
        &mut self,
        window: WindowId,
        frame: u64,
    ) -> Option<incular_devtools_protocol::DeepFrameTrace> {
        let (events, dropped_events) = self
            .with_window_mut(window, |record| record.runtime.tree_mut().take_deep_trace())
            .flatten()?;
        Some(incular_devtools_protocol::DeepFrameTrace {
            window: incular_devtools_protocol::DevWindowId::new(
                u64::from(window.index()) + 1,
                u64::from(window.generation()),
            ),
            frame,
            truncated: dropped_events > 0,
            dropped_events,
            events,
        })
    }

    /// Exact retained subtree bounds for the selected DevTools node, together
    /// with its owning native window. Stale IDs return no result.
    #[cfg(feature = "devtools")]
    pub fn devtools_subtree_layout_bounds(
        &self,
        id: incular_devtools_protocol::DevWidgetId,
        limit: usize,
    ) -> Option<(WindowId, Vec<[f32; 4]>)> {
        for window in self.active_window_ids() {
            let registry = self.registry.borrow();
            let Some(record) = registry.get(window) else {
                continue;
            };
            let tree = record.runtime.tree();
            if let Some(element) = tree.devtools_resolve_id(id) {
                return Some((window, tree.devtools_subtree_layout_bounds(element, limit)));
            }
        }
        None
    }

    /// Hit-tests a retained root for Select Widget mode without dispatching
    /// the pointer to application widgets.
    #[cfg(feature = "devtools")]
    pub fn devtools_hit_test(
        &self,
        window: WindowId,
        point: incular_core::Offset,
    ) -> Option<(incular_devtools_protocol::DevWidgetId, [f32; 4])> {
        let registry = self.registry.borrow();
        let record = registry.get(window)?;
        let tree = record.runtime.tree();
        let element = tree.devtools_deepest_at(point)?;
        let id = tree.devtools_id_for_element(element)?;
        let bounds = tree.element_bounds(element)?;
        Some((
            id,
            [
                bounds.origin.x,
                bounds.origin.y,
                bounds.size.width,
                bounds.size.height,
            ],
        ))
    }

    /// The widgets that paint `pictures` in `window`, in the same order;
    /// `None` for a picture no mounted widget owns.
    #[cfg(feature = "devtools")]
    #[must_use]
    pub fn devtools_picture_owners(
        &self,
        window: WindowId,
        pictures: &[incular_rendering::LayerId],
    ) -> Vec<Option<incular_devtools_protocol::DevWidgetId>> {
        let registry = self.registry.borrow();
        match registry.get(window) {
            Some(record) => record.runtime.tree().devtools_picture_owners(pictures),
            None => vec![None; pictures.len()],
        }
    }

    /// Ordered paint-visible candidates for an explicit Select Widget pick.
    #[cfg(feature = "devtools")]
    #[must_use]
    pub fn devtools_inspector_candidates(
        &self,
        window: WindowId,
        point: incular_core::Offset,
    ) -> Vec<(incular_devtools_protocol::DevWidgetId, [f32; 4])> {
        let registry = self.registry.borrow();
        let Some(record) = registry.get(window) else {
            return Vec::new();
        };
        let tree = record.runtime.tree();
        let mut candidates = tree
            .devtools_inspector_candidates(point)
            .into_iter()
            .filter_map(|(element, rect, area)| {
                let id = tree.devtools_id_for_element(element)?;
                let route = tree
                    .with_element_context(element, |context| {
                        context.find_shared::<incular_navigation::ModalRoute>()
                    })
                    .flatten();
                Some((
                    id,
                    [
                        rect.origin.x,
                        rect.origin.y,
                        rect.size.width,
                        rect.size.height,
                    ],
                    area,
                    route,
                ))
            })
            .collect::<Vec<_>>();

        // Pick the first current route in hit priority. If none is
        // current, the smallest routed target identifies the scope.
        let scope = candidates
            .iter()
            .find_map(|(_, _, _, route)| route.as_ref().filter(|route| route.is_current()))
            .or_else(|| {
                candidates
                    .iter()
                    .filter(|item| item.3.is_some())
                    .min_by(|left, right| left.2.total_cmp(&right.2))
                    .and_then(|item| item.3.as_ref())
            })
            .cloned();
        if let Some(scope) = scope {
            // Scope identity is the actual shared provider: distinct
            // nested navigators can generate the same numerical route ID.
            candidates.retain(|(_, _, _, route)| {
                route
                    .as_ref()
                    .is_some_and(|route| Rc::ptr_eq(route, &scope))
            });
            incular_core::compact_sort::CompactSort::compact_sort_by(
                candidates.as_mut_slice(),
                |left, right| left.2.total_cmp(&right.2),
            );
        }
        candidates
            .into_iter()
            .map(|(id, bounds, _, _)| (id, bounds))
            .collect()
    }

    /// Removes destroyed generations from one window's inspector candidates.
    #[cfg(feature = "devtools")]
    pub fn devtools_retain_live_candidates(
        &self,
        window: WindowId,
        candidates: &mut Vec<incular_devtools_protocol::DevWidgetId>,
    ) {
        let registry = self.registry.borrow();
        let Some(record) = registry.get(window) else {
            candidates.clear();
            return;
        };
        let tree = record.runtime.tree();
        candidates.retain(|&id| tree.devtools_resolve_id(id).is_some());
    }

    /// Framework-owned memory/resource inventory.  This is deliberately a
    /// count of retained Incular objects, not a misleading attempt to inspect
    /// Rust's allocator or another crate's heap.
    #[cfg(feature = "devtools")]
    #[must_use]
    pub fn devtools_resource_counts(&self) -> incular_devtools_protocol::ResourceCounts {
        let mut counts = incular_devtools_protocol::ResourceCounts::default();
        for window in self.active_window_ids() {
            let registry = self.registry.borrow();
            let Some(record) = registry.get(window) else {
                continue;
            };
            let tree = record.runtime.tree();
            counts.elements += tree.element_count();
            counts.render_objects += tree.render_object_count();
            counts.layers += usize::try_from(tree.compositor_diagnostics().layers).unwrap_or(0);
            counts.semantics_nodes += tree.semantics().len();
            counts.tasks_active += record.runtime.runtime_diagnostics().active_tracked_tasks;
        }
        crate::devtools_registry::with_all(|signals| counts.signals = signals.len());
        counts
    }

    /// Returns only signals which explicitly opted into DevTools visibility.
    /// Values are already reduced to bounded summaries at write time.
    #[cfg(feature = "devtools")]
    #[must_use]
    pub fn devtools_signals(&self) -> Vec<incular_devtools_protocol::SignalSummary> {
        crate::devtools_registry::with_all(|signals| {
            signals
                .iter()
                .map(|(id, registration)| {
                    let (_, last_write) = (registration.last_write)();
                    let writes = (registration.write_count)();
                    incular_devtools_protocol::SignalSummary {
                        id: incular_devtools_protocol::DevSignalId::new(*id, 1),
                        name: registration.name.clone(),
                        type_name: registration.type_name.to_owned(),
                        generation: writes,
                        write_count: writes,
                        subscriber_count: (registration.subscriber_count)(),
                        last_write_summary: last_write,
                        editable: registration.editable_kind.is_some(),
                    }
                })
                .collect()
        })
    }

    /// Resolves actual live reactive dependencies for a DevTools-visible
    /// signal.  The registry stores only weak signal state and Element ids;
    /// this method resolves those ids against the matching live window tree,
    /// so unmounted elements are never retained or reported.
    #[cfg(feature = "devtools")]
    #[must_use]
    pub fn devtools_signal_subscribers(
        &self,
        signal: incular_devtools_protocol::DevSignalId,
    ) -> Vec<incular_devtools_protocol::SignalSubscriber> {
        let entries = crate::devtools_registry::with_all(|signals| {
            signals
                .iter()
                .find(|(id, _)| *id == signal.index())
                .and_then(|(_, registration)| {
                    (signal.generation() == 1).then(|| (registration.subscribers)())
                })
                .unwrap_or_default()
        });
        if entries.is_empty() {
            return Vec::new();
        }

        let windows = self.active_window_ids();
        let registry = self.registry.borrow();
        windows
            .into_iter()
            .flat_map(|window| {
                let Some(record) = registry.get(window) else {
                    return Vec::new();
                };
                let root = record.runtime.devtools_reactive_root();
                let tree = record.runtime.tree();
                entries
                    .iter()
                    .filter(|(entry_root, _)| *entry_root == root)
                    .filter_map(|(_, element)| {
                        tree.devtools_id_for_element(*element).map(|dev_id| {
                            incular_devtools_protocol::SignalSubscriber {
                                signal,
                                element: dev_id,
                                path: tree.devtools_element_path(*element),
                            }
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// Applies an explicitly opted-in typed DevTools edit on the UI thread.
    /// The conversion and the normal `Signal::set` invalidation both live in
    /// the signal registration; unsupported types are rejected.
    #[cfg(feature = "devtools")]
    pub fn devtools_edit_signal(
        &self,
        signal: incular_devtools_protocol::DevSignalId,
        value: &incular_devtools_protocol::EditableValue,
    ) -> bool {
        if signal.generation() != 1 {
            return false;
        }
        crate::devtools_registry::with_all(|signals| {
            signals
                .iter()
                .find(|(id, registration)| {
                    *id == signal.index() && registration.editable_kind.is_some()
                })
                .is_some_and(|(_, registration)| (registration.apply_edit)(value))
        })
    }

    #[must_use]
    pub fn contains_window(&self, window_id: WindowId) -> bool {
        self.registry.borrow().contains(window_id)
    }

    /// Visible transient surfaces belonging to `window_id` after its latest
    /// retained layout. Geometry is window-local logical space and therefore
    /// remains anchored when the native parent moves; the platform adapter is
    /// responsible only for mapping that geometry into desktop coordinates.
    #[must_use]
    pub fn transient_surfaces(
        &self,
        window_id: WindowId,
    ) -> Vec<incular_widgets::TransientSurfaceSnapshot> {
        self.registry
            .borrow()
            .get(window_id)
            .map_or_else(Vec::new, |record| record.runtime.transient_surfaces())
    }

    pub fn set_last_window_policy(&mut self, policy: LastWindowPolicy) {
        self.last_window_policy = policy;
    }

    #[must_use]
    pub const fn last_window_policy(&self) -> LastWindowPolicy {
        self.last_window_policy
    }

    /// Installs the application policy used for a native close request. The
    /// callback returns `true` to accept closing and `false` to keep the
    /// window alive (for example, an unsaved-work dialog flow).
    pub fn on_close_request(&mut self, callback: impl FnMut(WindowId) -> bool + 'static) {
        self.close_request = Some(Box::new(callback));
    }

    pub fn set_wake_handler(&mut self, wake: Arc<dyn RuntimeWake>) {
        crate::tasks::install_scheduled_task_wake(&wake);
        self.wake = Some(wake.clone());
        self.scheduler.borrow_mut().set_wake(wake.clone());
        self.manager.bridge.set_wake(wake.clone());
        self.file_dialog_bridge.set_wake(wake.clone());
        self.global_shortcut_bridge.set_wake(wake.clone());
        self.application_shell.set_wake(wake.clone());
        self.simulation_bridge.set_wake(wake);
    }

    /// Returns a cloneable, in-process controller for the primary window.
    /// Simulation commands are serviced by the native event loop and never
    /// synthesize OS-level mouse or keyboard input.
    #[must_use]
    pub fn simulation(&self) -> Simulation {
        Simulation::new(self.simulation_bridge.clone(), self.primary_window)
    }

    /// Returns the non-blocking controller, including on a browser's only
    /// thread. Native timeouts use the application's lazily started executor.
    #[must_use]
    pub fn async_simulation(&self) -> crate::AsyncSimulation {
        crate::AsyncSimulation::new(
            self.simulation(),
            #[cfg(not(target_arch = "wasm32"))]
            self.tokio_handle(),
        )
    }

    /// Runs `access` with one window's runtime, for tests and embedders that
    /// draw frames themselves. `None` when the window is gone or already in
    /// use further up the stack.
    pub fn with_window_runtime<R>(
        &mut self,
        window_id: WindowId,
        access: impl FnOnce(&mut Runtime) -> R,
    ) -> Option<R> {
        self.with_window_mut(window_id, |record| access(&mut record.runtime))
    }

    pub(crate) fn with_window_mut<R>(
        &mut self,
        window_id: WindowId,
        callback: impl FnOnce(&mut WindowRecord) -> R,
    ) -> Option<R> {
        let mut record = self.registry.borrow_mut().take(window_id)?;
        let result = callback(&mut record);
        // `callback` may have opened a different window through BuildContext,
        // so borrow the registry only after it returns.
        // The root being serviced remains generationally reserved throughout.
        self.registry.borrow_mut().restore(window_id, record);
        Some(result)
    }
    /// Starts application-scoped Tokio work. It is not cancelled when any
    /// individual window closes.
    pub fn spawn<F, T>(&self, future: F) -> Task<T>
    where
        F: std::future::Future<Output = T> + MaybeSend + 'static,
        T: Send + 'static,
    {
        tasks::TaskScheduler::spawner(&self.scheduler).spawn(future)
    }

    pub fn spawn_blocking<T>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        complete: impl FnOnce(Result<T, TaskFailure>, &mut Runtime) + 'static,
    ) -> TaskHandle
    where
        T: Send + 'static,
    {
        self.scheduler.borrow_mut().spawn_blocking(work, complete)
    }

    /// Queues a UI callback for the primary window. For work targeting another
    /// root, capture that root's `BuildContext` dispatcher instead.
    pub fn dispatch(&self, callback: impl FnOnce(&mut Runtime) + Send + 'static) {
        self.scheduler
            .borrow()
            .dispatcher_for(Some(self.primary_window))
            .dispatch(callback);
    }

    pub fn spawn_into<F, T>(
        &self,
        future: F,
        complete: impl FnOnce(Result<T, TaskFailure>, &mut Runtime) + 'static,
    ) -> TaskHandle
    where
        F: std::future::Future<Output = T> + MaybeSend + 'static,
        T: Send + 'static,
    {
        tasks::TaskScheduler::spawner(&self.scheduler).spawn_into(future, complete)
    }

    #[must_use]
    #[cfg(not(target_arch = "wasm32"))]
    pub fn tokio_handle(&self) -> TokioHandle {
        self.scheduler.borrow().tokio_handle()
    }

    /// Runs callbacks on this thread for others, before and while the
    /// application runs.
    #[must_use]
    pub fn dispatcher(&self) -> UiDispatcher {
        tasks::TaskScheduler::spawner(&self.scheduler).dispatcher()
    }

    fn dispatch_pending_platform_menu_intents(&mut self) {
        let events = std::mem::take(&mut *self.manager.pending_platform_menu_intents.borrow_mut());
        for (owner, intent) in events {
            let Some(owner) = owner else {
                continue;
            };
            let target = {
                let registry = self.registry.borrow();
                let Some(owner_record) = registry.get(owner) else {
                    continue; // An event from a destroyed or recycled menu owner is stale.
                };
                if owner_record.native_focused {
                    owner
                } else {
                    registry
                        .ids()
                        .into_iter()
                        .find(|&id| registry.get(id).is_some_and(|record| record.native_focused))
                        .unwrap_or(owner)
                }
            };
            self.with_window_mut(target, |record| {
                record.runtime.invoke_platform_menu_intent(&intent)
            });
        }
    }

    /// Drains at most one bounded Tokio UI turn, routing each completion to
    /// the window scope that created it. Closed/reused IDs discard stale work.
    pub fn process_runtime_work_at(&mut self, _now: Instant) {
        let work = self.scheduler.borrow_mut().take_turn();
        for item in work {
            let requested_window = match &item {
                tasks::UiWork::Dispatch { window_id, .. } => *window_id,
                tasks::UiWork::Task(pending) => pending.control.window_id(),
            };
            // Application-scoped work (including restoration write completion)
            // is not owned by a particular root. If the original primary has
            // closed while another window remains, deliver it to that live UI
            // turn rather than discarding persistence bookkeeping.
            let window_id = requested_window.or_else(|| {
                if self.contains_window(self.primary_window) {
                    Some(self.primary_window)
                } else {
                    self.active_window_ids().into_iter().next()
                }
            });
            let Some(window_id) = window_id else {
                self.discard_stale_ui_work(item);
                continue;
            };
            let record = self.registry.borrow_mut().take(window_id);
            if let Some(mut record) = record {
                record.runtime.process_ui_work(&self.scheduler, item);
                self.registry.borrow_mut().restore(window_id, record);
            } else {
                self.discard_stale_ui_work(item);
            }
        }
        self.drain_window_commands();
        self.drain_native_request_cancellations();
        self.drain_file_dialog_requests();
        self.drain_file_dialog_cancellations();
        self.drain_global_shortcut_requests();
        self.dispatch_pending_platform_menu_intents();
        self.process_simulation_requests();
        self.settle_pending_exit();
        self.settle_restoration_frames(None);
    }

    pub fn process_runtime_work(&mut self) {
        self.process_runtime_work_at(incular_core::time::now());
    }

    fn discard_stale_ui_work(&mut self, work: tasks::UiWork) {
        if let tasks::UiWork::Task(pending) = work {
            self.scheduler.borrow().detach_scope(&pending.control);
            (pending.discard)();
            self.scheduler
                .borrow_mut()
                .record_discard(pending.blocking, true);
        }
    }

    /// Routes external platform transfer data to one retained window and
    /// returns the operation requested by the currently hit-tested target.
    /// Native adapters with richer drag protocols can feed this response back
    /// to the source; adapters such as Winit file-drop may simply ignore it.
    #[must_use]
    pub fn handle_external_drag_event(
        &mut self,
        window_id: WindowId,
        event: ExternalDragEvent,
    ) -> ExternalDragResponse {
        self.with_window_mut(window_id, |record| {
            record.input_events = record.input_events.wrapping_add(1);
            record.runtime.handle_external_drag(event)
        })
        .unwrap_or_default()
    }

    /// Returns a registration handle that does not borrow the application.
    #[must_use]
    pub fn window_focus_observers(&self) -> WindowFocusObservers {
        self.window_focus_observers.clone()
    }

    /// Observes focus delivered by the platform for a currently retained window.
    pub fn observe_window_focus(
        &mut self,
        listener: impl Fn(WindowFocusEvent) + 'static,
    ) -> WindowFocusSubscription {
        self.window_focus_observers.observe(listener)
    }

    fn handle_window_focus(&mut self, event: WindowFocusEvent, apply_view_entry: bool) {
        if self.with_window_mut(event.window_id, |record| {
            if record.lifecycle == WindowLifecycle::Closed {
                return false;
            }
            record.lifecycle = if event.focused {
                WindowLifecycle::Focused
            } else {
                WindowLifecycle::Unfocused
            };
            record.runtime.set_host_view_lifecycle(record.lifecycle);
            record.publish_native_activation(event.window_id, event.focused);
            if apply_view_entry {
                record
                    .runtime
                    .handle_view_focus_entry(event.focused, event.direction);
            }
            true
        }) != Some(true)
        {
            return;
        }
        self.note_window_focus(event.window_id, event.focused);
        for observer in self.window_focus_observers.snapshot() {
            if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                observer(event);
            })) {
                let message = payload
                    .downcast_ref::<&str>()
                    .copied()
                    .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                    .unwrap_or("window focus observer panicked");
                let details = FlutterErrorDetails::new(message)
                    .library("widgets library")
                    .context(ErrorDescription::new(format!(
                        "while dispatching view focus for window {}",
                        event.window_id,
                    )));
                FlutterError::report_error(&details);
            }
        }
    }

    /// Receives position-free mouse deltas on the UI thread, identified by
    /// the window that owns the confirmed cursor lock. Replaces any previous
    /// callback; ordinary pointer gestures are not synthesized from deltas.
    pub fn on_relative_mouse_motion(
        &mut self,
        callback: impl FnMut(WindowId, incular_platform::RelativeMouseMotionEvent) + 'static,
    ) {
        self.relative_mouse_motion = Some(Box::new(callback));
    }

    /// Removes the application mouse-look listener.
    pub fn clear_relative_mouse_motion(&mut self) {
        self.relative_mouse_motion = None;
    }

    /// Routes a normalized event to exactly one retained root.
    pub fn handle_window_event(&mut self, event: WindowEvent) {
        self.handle_window_event_for_host(event);
    }

    /// Like `handle_window_event`, but signals when a Tab traversal
    /// explicitly released this window's focus to the host.
    #[doc(hidden)]
    pub fn handle_window_event_for_host(&mut self, event: WindowEvent) -> bool {
        let window_id = event.window_id;
        let mut release_tab = false;
        match event.kind {
            WindowEventKind::Platform(PlatformEvent::CloseRequested) => {
                self.request_close(window_id);
            }
            WindowEventKind::Platform(PlatformEvent::Metrics(metrics)) => {
                let observe = self.window_environment_observers.has_live_observers();
                let mut resized = false;
                let publication = self
                    .with_window_mut(window_id, |record| {
                        let size = metrics.logical_size();
                        resized = record.metrics.physical_size != metrics.physical_size;
                        if record.observed_content_size != size {
                            record.observed_content_size = size;
                            record.refresh_window_scope(window_id);
                        }
                        if record.metrics == metrics {
                            return None;
                        }
                        record.metrics = metrics;
                        record.surface_generation = record
                            .surface_generation
                            .checked_add(1)
                            .expect("runtime surface generation exhausted");
                        record.runtime.update_window_metrics(metrics);
                        observe.then(|| record.runtime.environment())
                    })
                    .flatten();
                if resized {
                    self.note_window_resized(window_id);
                }
                if let Some(environment) = publication {
                    self.window_environment_observers.notify(
                        window_id,
                        &environment,
                        crate::environment::EnvironmentFields::VIEWPORT,
                    );
                }
                self.manager.sync_restorable_windows(true);
                self.settle_restoration_frames(None);
            }
            WindowEventKind::Platform(PlatformEvent::RelativeMouseMotion(motion)) => {
                if self.contains_window(window_id)
                    && !self.is_window_blocked(window_id)
                    && let Some(motion) = incular_platform::RelativeMouseMotionEvent::new(
                        motion.device,
                        motion.delta_x,
                        motion.delta_y,
                    )
                    && let Some(callback) = self.relative_mouse_motion.as_mut()
                    && let Err(payload) =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            callback(window_id, motion);
                        }))
                {
                    let message = payload
                        .downcast_ref::<&str>()
                        .copied()
                        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                        .unwrap_or("relative mouse motion callback panicked");
                    FlutterError::report_error(
                        &FlutterErrorDetails::new(message)
                            .library("widgets library")
                            .context(ErrorDescription::new(
                                "while dispatching relative mouse motion",
                            )),
                    );
                }
            }
            WindowEventKind::Platform(PlatformEvent::Environment(environment)) => {
                self.set_window_environment(window_id, environment);
            }
            WindowEventKind::Platform(
                event @ (PlatformEvent::Input(_)
                | PlatformEvent::InputAt { .. }
                | PlatformEvent::KeyboardInput { .. }
                | PlatformEvent::HoverDevice(_)),
            ) => {
                if self.is_window_blocked(window_id)
                    && !crate::window_relations::ends_interaction(&event)
                {
                    return false;
                }
                let window_id = if crate::window_relations::is_keyboard_packet(&event) {
                    self.keyboard_target(window_id)
                } else {
                    window_id
                };
                let _ = self.with_window_mut(window_id, |record| {
                    record.input_events = record.input_events.wrapping_add(1);
                    if (record.warm_up_requested || !record.warm_up_pointer_events.is_empty())
                        && is_pointer_packet(&event)
                    {
                        let packet = match event {
                            PlatformEvent::Input(input) => PlatformEvent::InputAt {
                                input,
                                time: incular_core::time::now(),
                                embedder_id: 0,
                            },
                            packet => packet,
                        };
                        record.warm_up_pointer_events.push_back(packet);
                    } else {
                        let is_key = matches!(
                            &event,
                            PlatformEvent::Input(InputEvent::Key(_))
                                | PlatformEvent::InputAt {
                                    input: InputEvent::Key(_),
                                    ..
                                }
                                | PlatformEvent::KeyboardInput { .. }
                        );
                        record.runtime.keyboard_traversal_left_view = false;
                        let _ = record.runtime.handle_platform_event(event);
                        release_tab = is_key && record.runtime.keyboard_traversal_left_view;
                    }
                });
            }
            WindowEventKind::Platform(
                event @ (PlatformEvent::TextInputAction(_)
                | PlatformEvent::TextEditingState(_)
                | PlatformEvent::TextEditingStateForClient { .. }
                | PlatformEvent::TextInputActionForClient { .. }
                | PlatformEvent::TextInputForClient { .. }
                | PlatformEvent::RequestExistingTextInputState
                | PlatformEvent::TextInputConnectionClosed(_)
                | PlatformEvent::PlatformView(_)),
            ) => {
                let _ = self.with_window_mut(window_id, |record| {
                    let _ = record.runtime.handle_platform_event(event);
                });
            }
            WindowEventKind::Platform(PlatformEvent::Lifecycle(lifecycle)) => {
                self.handle_application_lifecycle(lifecycle);
            }
            WindowEventKind::Platform(PlatformEvent::ExternalDrag(event)) => {
                let _ = self.handle_external_drag_event(window_id, event);
            }
            WindowEventKind::Platform(PlatformEvent::Undo(direction)) => {
                let _ = self.with_window_mut(window_id, |record| {
                    record.input_events = record.input_events.wrapping_add(1);
                    let _ = record.runtime.handle_platform_undo(direction);
                });
            }
            WindowEventKind::Platform(PlatformEvent::BackGesture(event)) => {
                let _ = self.with_window_mut(window_id, |record| {
                    record.input_events = record.input_events.wrapping_add(1);
                    let _ = record.runtime.handle_back_gesture(event);
                });
            }
            WindowEventKind::Lifecycle(lifecycle) => {
                match lifecycle {
                    WindowLifecycle::Focused | WindowLifecycle::Unfocused => {
                        self.handle_window_focus(
                            WindowFocusEvent {
                                window_id,
                                focused: lifecycle == WindowLifecycle::Focused,
                                direction: WindowFocusDirection::Undefined,
                            },
                            false,
                        );
                    }
                    _ => {
                        let _ = self.with_window_mut(window_id, |record| {
                            if record.lifecycle == WindowLifecycle::Closed {
                                return;
                            }
                            record.lifecycle = lifecycle;
                            record.runtime.set_host_view_lifecycle(lifecycle);
                            // A confirmed hidden/destroyed surface cannot
                            // still be the active window, even if the host
                            // never sends a separate focus-loss event.
                            if matches!(
                                lifecycle,
                                WindowLifecycle::Hidden | WindowLifecycle::Closed
                            ) {
                                record.publish_native_activation(window_id, false);
                            }
                        });
                    }
                }
            }
            WindowEventKind::FocusChanged { focused, direction } => {
                self.handle_window_focus(
                    WindowFocusEvent {
                        window_id,
                        focused,
                        direction,
                    },
                    true,
                );
            }
            WindowEventKind::RedrawRequested => {}
            WindowEventKind::StateChanged(state) => {
                let _ = self.with_window_mut(window_id, |record| {
                    if record.lifecycle == WindowLifecycle::Closed {
                        return;
                    }
                    *record
                        .observed_state
                        .write()
                        .expect("window observed-state snapshot lock") = state;
                    if state.minimized == Some(true) {
                        if record.lifecycle == WindowLifecycle::Focused {
                            record.lifecycle = WindowLifecycle::Unfocused;
                            record.runtime.set_host_view_lifecycle(record.lifecycle);
                        }
                        record.publish_native_activation(window_id, false);
                    } else {
                        record.refresh_window_scope(window_id);
                    }
                });
            }
        }
        release_tab
    }

    /// Calls these for as long as the application runs: when the user leaves
    /// or returns, when its windows are hidden or shown, and before it exits.
    ///
    /// ```
    /// use incular_platform::AppLifecycleListenerOptions;
    /// # use incular_runtime::Application;
    /// # use incular_widgets::SizedBox;
    /// # let mut app = Application::new(|_| SizedBox::shrink().into()).unwrap();
    /// app.on_app_lifecycle(AppLifecycleListenerOptions {
    ///     on_hide: Some(Box::new(|| println!("nobody can see the application"))),
    ///     ..AppLifecycleListenerOptions::default()
    /// });
    /// ```
    pub fn on_app_lifecycle(&mut self, options: incular_platform::AppLifecycleListenerOptions) {
        let listener = self.app_lifecycle().listen(options);
        self.app_lifecycle_listeners.push(listener);
    }

    /// The application's Flutter lifecycle: its state, and callbacks that end
    /// with the listener they return. In a page `run` returns at once, so a
    /// listener that `main` holds would end there: use
    /// [`Self::on_app_lifecycle`] instead.
    #[must_use]
    pub fn app_lifecycle(&self) -> incular_platform::AppLifecycleObservers {
        self.app_lifecycle.observers()
    }

    /// Enters the Flutter lifecycle state a host reports, through those
    /// Flutter puts before it. Every window follows before the application's
    /// own listeners hear of a state.
    pub fn handle_app_lifecycle(&mut self, state: AppLifecycleState) {
        // Someone using the application proves that the computer is awake.
        self.asleep &= state != AppLifecycleState::Resumed;
        // Publish the actual host state, not intermediate Flutter transition
        // states, so device services cannot briefly restart on the way to hidden.
        incular_platform::device::visibility::set_app_visible(
            !self.asleep
                && matches!(
                    state,
                    AppLifecycleState::Resumed | AppLifecycleState::Inactive
                ),
        );
        let mut resumed = false;
        for step in state.path_from(self.app_lifecycle.state()) {
            resumed |= step == AppLifecycleState::Resumed;
            if !self.asleep
                && let Some(lifecycle) = platform_lifecycle(step)
            {
                self.enter_platform_lifecycle(lifecycle);
            }
            for id in self.active_window_ids() {
                let _ = self.with_window_mut(id, |record| {
                    record.runtime.enter_app_lifecycle(step);
                });
            }
            self.app_lifecycle.transition_to(step);
            incular_widgets::internal::media_players_follow_app_lifecycle(step);
        }
        // Hosts can report a state again that has not changed.
        if resumed {
            crate::query::resume_all();
        }
        // The listeners may have changed settings, and the system can stop a
        // paused application before the background save.
        if matches!(
            state,
            AppLifecycleState::Paused | AppLifecycleState::Detached
        ) {
            crate::preferences::flush_all();
        }
    }

    /// Applies a transition Flutter has no state for, such as the computer
    /// going to sleep, to every window. Hosts report whether the application
    /// is in use with [`Self::handle_app_lifecycle`]; waking returns to that.
    pub fn handle_application_lifecycle(&mut self, lifecycle: PlatformLifecycle) {
        self.asleep = lifecycle == PlatformLifecycle::Suspended;
        let visible = matches!(
            self.app_lifecycle.state(),
            Some(AppLifecycleState::Resumed | AppLifecycleState::Inactive)
        );
        incular_platform::device::visibility::set_app_visible(
            !self.asleep && lifecycle != PlatformLifecycle::Stopping && visible,
        );
        let current = self.app_lifecycle.state().and_then(platform_lifecycle);
        self.enter_platform_lifecycle(match (lifecycle, current) {
            (PlatformLifecycle::Resumed, Some(current)) => current,
            _ => lifecycle,
        });
    }

    fn enter_platform_lifecycle(&mut self, lifecycle: PlatformLifecycle) {
        self.manager.application_lifecycle.set(lifecycle.into());
        if matches!(lifecycle, PlatformLifecycle::Stopping) {
            self.shutdown();
            return;
        }
        let ids = self.active_window_ids();
        for id in ids {
            let _ = self.with_window_mut(id, |record| {
                let _ = record
                    .runtime
                    .handle_platform_event(PlatformEvent::Lifecycle(lifecycle));
            });
        }
        if matches!(lifecycle, PlatformLifecycle::Suspended) {
            crate::preferences::flush_all();
            self.flush_restoration_and_wait();
        }
    }

    /// Records a backend failure for a user-driven operation that does not
    /// have an explicit result consumer (for example a `WindowDragRegion`).
    pub fn record_platform_operation_error(
        &mut self,
        window_id: WindowId,
        error: PlatformOperationError,
    ) -> bool {
        self.with_window_mut(window_id, |record| {
            record.last_platform_error = Some(error);
        })
        .is_some()
    }

    /// Reads the locale resolved by one view, rather than the host's
    /// input list of preferred locales.
    #[must_use]
    pub fn window_application_locale(&self, window_id: WindowId) -> Option<incular_config::Locale> {
        self.registry
            .borrow()
            .get(window_id)?
            .runtime
            .application_locale()
    }

    /// Drains the latest changed locale for one view's native host.
    pub fn take_window_application_locale_update(
        &self,
        window_id: WindowId,
    ) -> Option<incular_config::Locale> {
        self.registry
            .borrow()
            .get(window_id)?
            .runtime
            .take_application_locale_update()
    }

    pub fn set_window_environment(
        &mut self,
        window_id: WindowId,
        environment: RuntimeEnvironment,
    ) -> bool {
        use crate::window_environment_observers::WindowEnvironmentObservers;

        #[cfg(any(debug_assertions, feature = "devtools"))]
        let environment = self.with_overridden_brightness(window_id, environment);

        let observe = self.window_environment_observers.has_live_observers();
        let publication = self.with_window_mut(window_id, |record| {
            let fields = record.runtime.set_environment_with_changes(environment)?;
            let snapshot = (observe && WindowEnvironmentObservers::observes(fields))
                .then(|| record.runtime.environment());
            Some((fields, snapshot))
        });
        let Some(Some((fields, snapshot))) = publication else {
            return false;
        };
        if let Some(snapshot) = snapshot {
            self.window_environment_observers
                .notify(window_id, &snapshot, fields);
        }
        true
    }

    /// Delivers the host's password-echo preference to one native window.
    #[doc(hidden)]
    pub fn set_window_briefly_show_password(&mut self, window_id: WindowId, allowed: bool) {
        let _ = self.with_window_mut(window_id, |record| {
            record.runtime.set_briefly_show_password(allowed);
        });
    }

    /// Delivers the system back button to one window; see
    /// [`Runtime::handle_back_button`](crate::Runtime::handle_back_button).
    /// Returns `false` when nothing used it and the host should leave the
    /// app.
    pub fn handle_window_back_button(&mut self, window_id: WindowId) -> bool {
        self.with_window_mut(window_id, |record| {
            record.input_events = record.input_events.wrapping_add(1);
            record.runtime.handle_back_button()
        })
        .unwrap_or(false)
    }

    /// Routes an input method key to its live editor. Returns true when the
    /// framework handled it or the host must discard a retired connection's key.
    #[doc(hidden)]
    pub fn handle_window_ime_key(
        &mut self,
        window_id: WindowId,
        client: TextInputClientId,
        event: KeyboardEvent,
    ) -> bool {
        self.with_window_mut(window_id, |record| {
            record.input_events = record.input_events.wrapping_add(1);
            record.runtime.dispatch_ime_key(client, event)
        })
        .unwrap_or(true)
    }

    /// Routes a hardware key, and reports whether the app used it. A host whose
    /// system types text itself passes on the keys the app left alone.
    #[doc(hidden)]
    pub fn handle_window_key(
        &mut self,
        window_id: WindowId,
        event: KeyboardEvent,
        source: incular_platform::KeyboardInputSource,
    ) -> bool {
        self.with_window_mut(window_id, |record| {
            record.input_events = record.input_events.wrapping_add(1);
            record.runtime.dispatch_keyboard_event_from(event, source)
        })
        .unwrap_or(false)
    }

    /// Cancels an interrupted native gesture without reporting a fling.
    #[doc(hidden)]
    pub fn cancel_window_pointer_pan_zoom(
        &mut self,
        window_id: WindowId,
        device: u64,
        pointer: u64,
    ) {
        let window = (u64::from(window_id.index()) << 32) | u64::from(window_id.generation());
        let _ = self.with_window_mut(window_id, |record| {
            record
                .runtime
                .tree
                .cancel_pointer_pan_zoom_in_window(window, device, pointer);
            record.runtime.request_frame();
        });
    }

    /// Stops the scroll view under `position` from coasting: the user put a
    /// finger back on the trackpad.
    #[doc(hidden)]
    pub fn cancel_window_scroll_inertia(
        &mut self,
        window_id: WindowId,
        position: incular_core::Offset,
    ) {
        let _ = self.with_window_mut(window_id, |record| {
            record.runtime.cancel_scroll_inertia_at(position);
        });
    }

    /// Moves the caret the user drags with the keyboard's trackpad. Returns
    /// `false` when no text field is attached.
    #[doc(hidden)]
    pub fn update_window_floating_cursor(
        &mut self,
        window_id: WindowId,
        point: incular_platform::FlutterFloatingCursorPoint,
    ) -> bool {
        self.with_window_mut(window_id, |record| {
            record.runtime.update_floating_cursor(point)
        })
        .unwrap_or(false)
    }

    /// Focuses the field of a text input connection the system gave the
    /// keyboard back to. Returns whether the field took it.
    #[doc(hidden)]
    pub fn restore_window_text_input_focus(
        &mut self,
        window_id: WindowId,
        client: TextInputClientId,
    ) -> bool {
        self.with_window_mut(window_id, |record| {
            record.runtime.text_input_focus_received(client)
        })
        .unwrap_or(false)
    }

    /// The fields a password manager may fill in this window, see
    /// [`Runtime::autofill_fields`].
    #[must_use]
    pub fn window_autofill_fields(
        &self,
        window_id: WindowId,
    ) -> Vec<incular_platform::autofill::AutofillField> {
        self.registry
            .borrow()
            .get(window_id)
            .map_or_else(Vec::new, |record| record.runtime.autofill_fields())
    }

    /// Where a window's field with the keyboard is, see
    /// [`Runtime::text_input_geometry`].
    #[must_use]
    pub fn window_text_input_geometry(
        &self,
        window_id: WindowId,
    ) -> Option<incular_platform::TextInputGeometry> {
        self.registry
            .borrow()
            .get(window_id)?
            .runtime
            .text_input_geometry()
    }

    /// The fields of a window a pencil can write in inside `area`, with their
    /// bounds.
    #[must_use]
    pub fn window_handwriting_targets(
        &self,
        window_id: WindowId,
        area: incular_core::Rect,
    ) -> Vec<(String, incular_core::Rect)> {
        use incular_platform::FlutterMountedScribbleTargets as _;
        self.registry
            .borrow()
            .get(window_id)
            .map_or_else(Vec::new, |record| {
                record.runtime.scribble_targets_in_rect(area)
            })
    }

    /// Reports what a pencil does, see [`Runtime::handle_handwriting`].
    pub fn handle_window_handwriting(
        &mut self,
        window_id: WindowId,
        event: incular_platform::HandwritingEvent,
    ) -> bool {
        self.with_window_mut(window_id, |record| record.runtime.handle_handwriting(event))
            .unwrap_or(false)
    }

    /// Takes what a password manager filled in, see [`Runtime::autofill`].
    pub fn autofill_window(
        &mut self,
        window_id: WindowId,
        values: Vec<(incular_platform::autofill::AutofillFieldId, String)>,
    ) -> usize {
        self.with_window_mut(window_id, |record| record.runtime.autofill(values))
            .unwrap_or(0)
    }

    /// Offers iOS's Live Text (typing from the camera) in the text menu of
    /// this window's fields. `start` opens it for the attached field.
    #[doc(hidden)]
    pub fn set_window_live_text_input_handler(
        &mut self,
        window_id: WindowId,
        start: impl Fn(TextInputClientId) + 'static,
    ) {
        let _ = self.with_window_mut(window_id, |record| {
            record.runtime.set_live_text_input_handler(move |client| {
                start(client);
                std::future::ready(Ok::<(), std::convert::Infallible>(()))
            });
        });
    }

    /// Supplies the system's spell checker to fields that bring none.
    #[doc(hidden)]
    pub fn set_window_default_spell_check_provider(
        &mut self,
        window_id: WindowId,
        provider: Option<incular_widgets::DefaultSpellCheckProvider>,
    ) {
        let _ = self.with_window_mut(window_id, |record| {
            record.runtime.set_default_spell_check_provider(provider);
        });
    }

    /// Hands a picture or another rich insertion from the keyboard to the
    /// field of `client`. Returns whether the field took it.
    #[doc(hidden)]
    pub fn insert_window_keyboard_content(
        &mut self,
        window_id: WindowId,
        client: TextInputClientId,
        content: incular_platform::KeyboardInsertedContent,
    ) -> bool {
        self.with_window_mut(window_id, |record| {
            record.runtime.active_flutter_editable_client() == Some(client)
                && record.runtime.dispatch_flutter_keyboard_content(content)
        })
        .unwrap_or(false)
    }

    /// Drains a deferred back request that should continue at the native host.
    #[doc(hidden)]
    pub fn take_window_deferred_host_back(&mut self, window_id: WindowId) -> bool {
        self.with_window_mut(window_id, |record| record.runtime.take_deferred_host_back())
            .unwrap_or(false)
    }

    /// Reads Back availability from the mounted tree of exactly one view.
    #[must_use]
    pub fn window_framework_handles_back(&self, window_id: WindowId) -> bool {
        self.registry
            .borrow()
            .get(window_id)
            .is_some_and(|record| record.runtime.framework_handles_back())
    }

    /// Sends a native predictive Back stage to the owning window. A
    /// commit with no follower falls through to ordinary pop-route.
    pub fn handle_window_back_gesture(
        &mut self,
        window_id: WindowId,
        event: incular_platform::BackGestureEvent,
    ) -> bool {
        self.with_window_mut(window_id, |record| {
            record.input_events = record.input_events.wrapping_add(1);
            record.runtime.handle_host_back_gesture(event)
        })
        .unwrap_or(false)
    }

    /// Returns the window's service so a native host can bind playback.
    #[doc(hidden)]
    #[must_use]
    pub fn window_system_sound(
        &self,
        window_id: WindowId,
    ) -> Option<incular_platform::SystemSound> {
        self.registry
            .borrow()
            .get(window_id)
            .map(|record| record.runtime.system_sound())
    }

    /// Binds the Android shell's handwriting backend to the owning window.
    #[doc(hidden)]
    pub fn set_window_android_stylus_handwriting_handler(
        &mut self,
        window_id: WindowId,
        query: impl Fn() -> bool + 'static,
        start: impl Fn() + 'static,
    ) {
        let _ = self.with_window_mut(window_id, |record| {
            record
                .runtime
                .set_text_target_platform(incular_config::TargetPlatform::Android);
            record
                .runtime
                .set_android_stylus_handwriting_handler(query, start);
        });
    }

    /// Binds the owning window's haptic requests to a native host.
    #[doc(hidden)]
    pub fn set_window_haptic_feedback_handler(
        &mut self,
        window_id: WindowId,
        handler: impl Fn(incular_platform::HapticFeedbackType) + 'static,
    ) {
        let _ = self.with_window_mut(window_id, |record| {
            record
                .runtime
                .set_haptic_feedback_handler(Some(std::rc::Rc::new(handler)));
        });
    }

    /// Binds the owning window's accessibility events to a native host; see
    /// [`crate::Runtime::set_semantics_event_handler`].
    #[doc(hidden)]
    pub fn set_window_semantics_event_handler(
        &mut self,
        window_id: WindowId,
        handler: impl Fn(Option<incular_semantics::SemanticNodeId>, incular_platform::SemanticsEvent)
        + 'static,
    ) {
        let _ = self.with_window_mut(window_id, |record| {
            record
                .runtime
                .set_semantics_event_handler(Some(std::rc::Rc::new(handler)));
        });
    }

    /// Installs a platform clipboard for one window's input/editing bridge.
    /// The clipboard service itself may be application-wide; the runtime keeps
    /// the mutable adapter at the window input boundary.
    pub fn set_window_clipboard(&mut self, window_id: WindowId, clipboard: Box<dyn Clipboard>) {
        let _ = self.with_window_mut(window_id, |record| {
            record.runtime.set_clipboard(clipboard);
        });
    }

    /// Installs a browser selection host for one canvas-backed window.
    pub fn set_window_browser_selection(
        &mut self,
        window_id: WindowId,
        browser: Box<dyn incular_platform::BrowserSelection>,
    ) {
        let _ = self.with_window_mut(window_id, |record| {
            record.runtime.set_browser_selection(browser);
        });
    }

    /// Drains text-input commands for one native window. The caller applies
    /// them on that window's platform/UI thread.
    pub fn take_window_text_input_commands(
        &mut self,
        window_id: WindowId,
    ) -> Vec<TextInputCommand> {
        self.with_window_mut(window_id, |record| {
            record.runtime.take_text_input_commands()
        })
        .unwrap_or_default()
    }

    /// Drains the selected-text actions requested in one window.
    pub fn take_window_text_selection_actions(
        &mut self,
        window_id: WindowId,
    ) -> Vec<incular_platform::TextSelectionActionRequest> {
        self.with_window_mut(window_id, |record| {
            record.runtime.take_text_selection_actions()
        })
        .unwrap_or_default()
    }

    /// Drains the native text menu commands of one window, in order.
    pub fn take_window_system_context_menu_commands(
        &mut self,
        window_id: WindowId,
    ) -> Vec<incular_platform::SystemContextMenuCommand> {
        self.with_window_mut(window_id, |record| {
            record.runtime.take_system_context_menu_commands()
        })
        .unwrap_or_default()
    }

    /// The window's native text menu went away without being asked to.
    pub fn window_system_context_menu_dismissed(&mut self, window_id: WindowId) {
        let _ = self.with_window_mut(window_id, |record| {
            record.runtime.system_context_menu_dismissed();
        });
    }

    /// Runs a custom item of the window's native text menu. Returns whether
    /// the menu still had it.
    pub fn perform_window_system_context_menu_action(
        &mut self,
        window_id: WindowId,
        id: &str,
    ) -> bool {
        self.with_window_mut(window_id, |record| {
            record
                .runtime
                .perform_system_context_menu_action(id)
                .is_ok()
        })
        .unwrap_or(false)
    }

    /// Supplies the actions a native host has discovered for this window.
    pub fn set_window_process_text_actions(
        &mut self,
        window_id: WindowId,
        actions: Vec<incular_platform::ProcessTextAction>,
    ) {
        let _ = self.with_window_mut(window_id, |record| {
            record.runtime.set_process_text_actions(actions);
        });
    }

    /// Drains only native text-processing actions selected in this window.
    pub fn take_window_process_text_requests(
        &mut self,
        window_id: WindowId,
    ) -> Vec<incular_platform::ProcessTextRequest> {
        self.with_window_mut(window_id, |record| {
            record.runtime.take_process_text_requests()
        })
        .unwrap_or_default()
    }

    /// Delivers the native action's result to the owning framework window.
    pub fn complete_window_process_text_request(
        &mut self,
        window_id: WindowId,
        token: u64,
        succeeded: bool,
    ) {
        let _ = self.with_window_mut(window_id, |record| {
            record
                .runtime
                .complete_process_text_request(token, succeeded);
        });
    }

    /// Delivers a successful text-processing result to its originating window.
    pub fn complete_window_process_text_result(
        &mut self,
        window_id: WindowId,
        token: u64,
        text: Option<String>,
    ) {
        let _ = self.with_window_mut(window_id, |record| {
            record.runtime.complete_process_text_result(token, text);
        });
    }

    /// Sets the status and navigation bar style of one native window, as Flutter's
    /// `SystemChrome.setSystemUIOverlayStyle`. Hosts without system bars drop it.
    pub fn set_window_system_ui_overlay_style(
        &mut self,
        window_id: WindowId,
        style: incular_platform::SystemUiOverlayStyle,
    ) {
        let _ = self.with_window_mut(window_id, |record| {
            record.runtime.set_system_ui_overlay_style(style);
        });
    }

    /// Drains the system bar style one native window should show now; the caller
    /// applies it on that window's platform/UI thread.
    pub fn take_window_system_ui_overlay_style(
        &mut self,
        window_id: WindowId,
    ) -> Option<incular_platform::SystemUiOverlayStyle> {
        self.with_window_mut(window_id, |record| {
            record.runtime.take_system_ui_overlay_style()
        })
        .flatten()
    }

    /// Forgets the style delivered to a detached or replaced native host.
    /// The next matching request is delivered again, without discarding a
    /// style that is already pending.
    pub fn invalidate_applied_window_system_ui_overlay_style(&mut self, window_id: WindowId) {
        let _ = self.with_window_mut(window_id, |record| {
            record.runtime.system_ui_overlay_style_applied = None;
        });
    }

    /// Records the native capture policy discovered by a window adapter
    /// before Incular applies any widget overrides. The value is also restored
    /// after the final override leaves the retained tree.
    pub fn record_native_content_sensitivity(
        &mut self,
        window_id: WindowId,
        sensitivity: incular_config::ContentSensitivity,
    ) -> bool {
        let Some(retired) = self.with_window_mut(window_id, |record| {
            record.fallback_content_sensitivity = sensitivity;
            record.unknown_native_content_sensitivity = false;
            record.requested_content_sensitivity = Some(sensitivity);
            record.applied_content_sensitivity = Some(sensitivity);
            let retired = record.pending_content_sensitivity.take();
            record.update_content_sensitivity_delivery();
            record.runtime.request_frame();
            retired
        }) else {
            return false;
        };
        if let Some(pending) = retired {
            self.retire_content_sensitivity(pending);
        }
        true
    }

    fn retire_content_sensitivity(&mut self, pending: PendingContentSensitivity) {
        if let Some(request) = self.pending_native_requests.remove(&pending.id)
            && let Some(sender) = request.sender
        {
            let _ = sender.send(Err(PlatformOperationError::unavailable()));
        }
        self.native_commands.borrow_mut().retain(|command| {
            !matches!(command, NativeWindowCommand::Operate(command)
                if command.request_id == Some(pending.id))
        });
    }

    /// Drains the platform view commands of one native window.
    pub fn take_window_platform_view_commands(
        &mut self,
        window_id: WindowId,
    ) -> Vec<incular_platform::PlatformViewCommand> {
        self.with_window_mut(window_id, |record| {
            record.runtime.take_platform_view_commands()
        })
        .unwrap_or_default()
    }

    /// Drains the platform undo manager commands of one native window.
    pub fn take_window_undo_manager_commands(
        &mut self,
        window_id: WindowId,
    ) -> Vec<incular_platform::UndoManagerCommand> {
        self.with_window_mut(window_id, |record| {
            record.runtime.take_undo_manager_commands()
        })
        .unwrap_or_default()
    }

    #[must_use]
    pub fn frame_requested(&self, window_id: WindowId) -> bool {
        self.registry
            .borrow()
            .slots
            .get(window_id.index() as usize)
            .filter(|slot| slot.generation == window_id.generation())
            .and_then(|slot| slot.record.as_ref())
            .is_some_and(|record| record.runtime.frame_requested())
    }

    /// Frame work which must not be deferred by an animation cadence cap.
    #[must_use]
    pub fn window_has_urgent_frame_work(&self, window_id: WindowId, now: Instant) -> bool {
        self.registry
            .borrow()
            .slots
            .get(window_id.index() as usize)
            .filter(|slot| slot.generation == window_id.generation())
            .and_then(|slot| slot.record.as_ref())
            .is_some_and(|record| {
                record.runtime.has_unshown_changes()
                    || record.warm_up_requested
                    || incular_animation::scheduler::has_forced_frame_request()
                    || incular_animation::scheduler::has_ready_scheduled_task()
                    || record
                        .runtime
                        .next_frame_deadline()
                        .is_some_and(|at| at <= now)
            })
            || self.simulation_capture_pending(window_id)
    }

    /// Configures optional touch sampling for this window. A zero or
    /// omitted lookbehind disables sampling and flushes pending input.
    pub fn set_window_touch_resampling_delay(
        &mut self,
        window_id: WindowId,
        delay: Option<std::time::Duration>,
    ) -> bool {
        self.with_window_mut(window_id, |record| {
            record.runtime.set_touch_resampling_delay(delay)
        })
        .is_some()
    }

    /// Delivers a window's due touch samples without requiring a presentation.
    pub fn poll_window_touch_resampling_at(&mut self, window_id: WindowId, now: Instant) -> bool {
        self.with_window_mut(window_id, |record| {
            record.runtime.poll_touch_resampling_at(now)
        })
        .unwrap_or(false)
    }

    /// Earliest non-animating wake a native window needs.
    #[must_use]
    pub fn frame_deadline(&self, window_id: WindowId) -> Option<Instant> {
        self.registry
            .borrow()
            .slots
            .get(window_id.index() as usize)
            .filter(|slot| slot.generation == window_id.generation())
            .and_then(|slot| slot.record.as_ref())
            .and_then(|record| record.runtime.next_frame_deadline())
    }

    /// Requests one warm-up for this window. The reservation begins only
    /// when this window can draw, so a hidden or zero-size window does not
    /// block other windows on the same UI thread.
    pub fn schedule_window_warm_up_frame(&mut self, window_id: WindowId) -> bool {
        self.with_window_mut(window_id, |record| {
            if record.warm_up_requested {
                return false;
            }
            record.warm_up_requested = true;
            record.runtime.frame_requested = true;
            true
        })
        .unwrap_or(false)
    }

    pub fn note_frame_requested(&mut self, window_id: WindowId) {
        let mut registry = self.registry.borrow_mut();
        let Some(record) = registry.get_mut(window_id) else {
            return;
        };
        record.requested_frames = record.requested_frames.wrapping_add(1);
        record.frame_scheduled = true;
        scheduler_counters::REDRAW_REQUESTS.fetch_add(1, Ordering::Relaxed);
        self.scheduler_counters.redraw_requests =
            self.scheduler_counters.redraw_requests.wrapping_add(1);
    }

    /// Records one UI-relevant runtime wake (async completion or message).
    /// Wakes that mutate no visible state must not produce redraws; the idle
    /// contract test relies on these counters staying independent.
    pub fn note_runtime_wake(&mut self) {
        scheduler_counters::RUNTIME_WAKES.fetch_add(1, Ordering::Relaxed);
        self.scheduler_counters.runtime_wakes =
            self.scheduler_counters.runtime_wakes.wrapping_add(1);
    }

    pub fn run_window_frame_at(
        &mut self,
        window_id: WindowId,
        constraints: Constraints,
        now: Instant,
    ) -> Result<Option<(DisplayList, FrameStats)>, TreeError> {
        self.begin_launch(true);
        self.dispatch_pending_platform_menu_intents();
        #[cfg(any(debug_assertions, feature = "devtools"))]
        self.apply_service_extension_switches(window_id);
        let mut sensitivity_update = None;
        let mut content_size_request = None;
        let mut ran_frame = false;
        let bridge = self.manager.bridge.clone();
        let available = self.shrink_wrap_limit(window_id);
        let outcome = self
            .with_window_mut(window_id, |record| {
                record.frame_scheduled = false;
                record.content_sizing.available = available;
                record.update_content_sensitivity_delivery();
                if record.metrics.physical_size.is_zero() {
                    record.skipped_frames = record.skipped_frames.wrapping_add(1);
                    scheduler_counters::FRAMES_SKIPPED.fetch_add(1, Ordering::Relaxed);
                    Ok(None)
                } else {
                    if record.runtime.defer_native_frame_during_warm_up() {
                        return Ok(None);
                    }
                    record.warm_up_requested |= record.runtime.first_frame.take_warm_up_request();
                    if record.warm_up_requested {
                        record.warm_up_requested = !record.runtime.schedule_warm_up_frame();
                    }
                    let frame_constraints = record
                        .content_sizing
                        .layout_constraints(&record.options, constraints);
                    record
                        .runtime
                        .run_frame_at(frame_constraints, now)
                        .map(|(list, mut stats)| {
                            ran_frame = true;
                            if !record.warm_up_requested
                                && !record.warm_up_pointer_events.is_empty()
                            {
                                // The rebuilt layout is now the hit target. Input
                                // can request a follow-up frame without consuming
                                // this warm-up frame's clock or timing sample.
                                while let Some(packet) = record.warm_up_pointer_events.pop_front() {
                                    let _ = record.runtime.handle_platform_event(packet);
                                }
                                stats.requested_another_frame |= record.runtime.frame_requested();
                            }
                            let scoped = record.runtime.tree().calculated_content_sensitivity();
                            let desired = scoped.or_else(|| {
                                record
                                    .requested_content_sensitivity
                                    .map(|_| record.fallback_content_sensitivity)
                            });
                            if let Some(sensitivity) = desired
                                && (!record.unknown_native_content_sensitivity
                                    || sensitivity == incular_config::ContentSensitivity::Sensitive)
                                && record.requested_content_sensitivity != Some(sensitivity)
                                && record.pending_content_sensitivity.is_none()
                            {
                                let operation = WindowOperation::SetContentSensitivity(sensitivity);
                                if !record.manages_content_sensitivity() {
                                    record.requested_content_sensitivity = Some(sensitivity);
                                    sensitivity_update =
                                        Some(WindowCommand::new(window_id, operation));
                                } else if let Some(id) = bridge.reserve_native_request_id() {
                                    record.requested_content_sensitivity = Some(sensitivity);
                                    record.pending_content_sensitivity =
                                        Some(PendingContentSensitivity {
                                            id,
                                            policy: sensitivity,
                                            sets_fallback: false,
                                        });
                                    sensitivity_update =
                                        Some(WindowCommand::with_request(window_id, id, operation));
                                }
                            }
                            content_size_request = record.content_sizing.reconcile(
                                &record.options,
                                record.metrics,
                                record.runtime.tree().root_layout_size(),
                            );
                            record.last_frame = FrameRecord {
                                frame: 0,
                                timings: stats.timings,
                                work: FrameWork {
                                    updated_elements: stats.updated_elements as u64,
                                    rebuilt_elements: stats.rebuilt_elements,
                                    laid_out_render_objects: stats.laid_out_render_objects,
                                    repainted_render_objects: stats.repainted_render_objects,
                                    composited_layers: stats.composited,
                                    active_animations: stats.active_animations,
                                    display_list_commands: stats.display_list_commands,
                                    requested_another_frame: stats.requested_another_frame,
                                },
                                over_budget: false,
                            };
                            record.runtime.submit_window_frame.then_some((list, stats))
                        })
                }
            })
            .unwrap_or(Ok(None));
        if let Some(size) = content_size_request {
            self.native_commands
                .borrow_mut()
                .push_back(NativeWindowCommand::Operate(WindowCommand::new(
                    window_id,
                    WindowOperation::SetLogicalSize(size),
                )));
        }
        if let Some(command) = sensitivity_update {
            if let Some(id) = command.request_id {
                self.pending_native_requests.insert(
                    id,
                    PendingNativeRequest {
                        window_id,
                        sender: None,
                        tracks_content_sensitivity: true,
                    },
                );
            }
            self.native_commands
                .borrow_mut()
                .push_back(NativeWindowCommand::Operate(command));
        }
        if matches!(outcome, Ok(None)) && self.contains_window(window_id) {
            self.scheduler_counters.frames_skipped =
                self.scheduler_counters.frames_skipped.wrapping_add(1);
        }
        if ran_frame {
            scheduler_counters::FRAMES_STARTED.fetch_add(1, Ordering::Relaxed);
            self.scheduler_counters.frames_started =
                self.scheduler_counters.frames_started.wrapping_add(1);
            self.settle_restoration_frames(Some(window_id));
            self.settle_ui_cache(window_id.generation());
            #[cfg(any(debug_assertions, feature = "devtools"))]
            self.note_service_extension_frame(window_id);
        } else if matches!(outcome, Ok(None)) && self.contains_window(window_id) {
            self.settle_restoration_frames(None);
        }
        outcome
    }

    /// Projects this window's retained semantics through its window-local
    /// AccessKit bridge. Native adapters call this on the UI/event-loop thread
    /// only after AccessKit activation; a changed semantic revision or window
    /// scale can produce an update while ordinary paint/compositor frames
    /// produce no work.
    pub fn sync_accessibility(
        &mut self,
        window_id: WindowId,
        projection: &mut AccessKitProjection,
    ) -> Option<NativeAccessibilityUpdate> {
        let update = self
            .with_window_mut(window_id, |record| {
                if !record.runtime.first_frame.can_publish_semantics() {
                    return None;
                }
                if record.metrics.physical_size.is_zero() {
                    projection.sync_zero_surface(record.metrics.scale_factor)
                } else {
                    let tree = record.runtime.tree();
                    projection.sync_with_text(tree.semantics(), tree, record.metrics.scale_factor)
                }
            })
            .flatten();
        let diagnostics = projection.diagnostics();
        let _ = self.with_window_mut(window_id, |record| {
            record.accessibility = diagnostics;
        });
        update
    }

    /// Projects this window's retained semantics into stable-ID node updates
    /// for hosts that present them without AccessKit, such as a browser page.
    /// Bounds stay in logical pixels.
    pub fn sync_semantics_projection(
        &mut self,
        window_id: WindowId,
        projection: &mut MobileAccessibilityProjection,
    ) -> Option<MobileAccessibilityUpdate> {
        let update = self
            .with_window_mut(window_id, |record| {
                if !record.runtime.first_frame.can_publish_semantics() {
                    return None;
                }
                if record.metrics.physical_size.is_zero() {
                    projection.sync_zero_surface()
                } else {
                    projection.sync(record.runtime.tree().semantics())
                }
            })
            .flatten();
        let diagnostics = projection.diagnostics();
        let _ = self.with_window_mut(window_id, |record| {
            record.accessibility = diagnostics;
        });
        update
    }

    /// Receives a native semantic request for exactly one window. The
    /// retained dispatcher checks live input focus before a built-in text
    /// edit, since the previous native announcement may be out of date.
    pub fn dispatch_accessibility_action(
        &mut self,
        window_id: WindowId,
        request: SemanticActionRequest,
    ) -> bool {
        self.with_window_mut(window_id, |record| {
            !record.metrics.physical_size.is_zero()
                && record
                    .runtime
                    .dispatch_native_semantic_action(request.node, request.action)
        })
        .unwrap_or(false)
    }

    /// The topmost semantic node at a logical point of a window that `accept`
    /// takes, for a screen reader that follows a finger.
    #[must_use]
    pub fn semantic_node_at(
        &self,
        window_id: WindowId,
        position: incular_core::Offset,
        accept: impl Fn(&incular_semantics::SemanticNode) -> bool,
    ) -> Option<incular_semantics::SemanticNodeId> {
        let registry = self.registry.borrow();
        let window = registry.get(window_id)?;
        window.runtime.tree().semantic_node_at(position, accept)
    }

    /// Whether a native view is what a touch at a logical point of a window
    /// lands on, for hosts that decide so before the touch is sent.
    #[must_use]
    pub fn platform_view_at(&self, window_id: WindowId, position: incular_core::Offset) -> bool {
        self.registry
            .borrow()
            .get(window_id)
            .is_some_and(|window| window.runtime.hit_test_contains_platform_view(position))
    }

    /// Reads the current semantic node rectangle in the view's logical
    /// coordinate space. Unknown IDs do not resolve against another view.
    pub fn semantic_rect_in_view(
        &self,
        view: WindowId,
        node: incular_semantics::SemanticNodeId,
    ) -> Result<incular_core::Rect, SemanticViewLookupError> {
        let registry = self.registry.borrow();
        let window = registry
            .get(view)
            .ok_or(SemanticViewLookupError::UnknownView(view))?;
        window
            .runtime
            .tree()
            .semantics()
            .node(node)
            .map(|value| value.bounds)
            .ok_or(SemanticViewLookupError::UnknownNode { view, node })
    }

    /// Describes the most recently collected semantics for each window. If
    /// a view has no semantic tree, explains how to enable collection once,
    /// even when several views have not produced nodes.
    #[must_use]
    pub fn debug_dump_semantics(&self) -> String {
        self.debug_dump_semantics_in_order(incular_semantics::DebugSemanticsDumpOrder::Traversal)
    }

    /// Reports each collected view using the requested diagnostic child order.
    #[must_use]
    pub fn debug_dump_semantics_in_order(
        &self,
        order: incular_semantics::DebugSemanticsDumpOrder,
    ) -> String {
        let registry = self.registry.borrow();
        let mut explained = false;
        let trees = registry
            .ids()
            .into_iter()
            .filter_map(|id| {
                let record = registry.get(id)?;
                let tree = record.runtime.tree().semantics();
                if !tree.roots().is_empty() {
                    return Some(format!(
                        "Window {id}:\n{}",
                        record.runtime.tree().semantics_debug_dump_in_order(order),
                    ));
                }
                let mut notice = format!(
                    "Semantics not generated for {}.",
                    record.runtime.tree().debug_render_view_name()
                );
                if !explained {
                    notice.push_str(concat!(
                        "\nFor performance reasons, the framework only generates semantics when asked to do so by the platform.",
                        "\nUsually, platforms only ask for semantics when assistive technologies (like screen readers) are running.",
                        "\nTo generate semantics, try turning on an assistive technology (like VoiceOver or TalkBack) on your device.",
                    ));
                    explained = true;
                }
                Some(notice)
            })
            .collect::<Vec<_>>();
        if trees.is_empty() {
            "No render tree root is registered.".to_owned()
        } else {
            trees.join("\n\n")
        }
    }

    /// Turns one window's per-frame semantics pass on or off. Native hosts
    /// enable it when an assistive technology requests the tree; enabling
    /// schedules a frame so the first native update is complete.
    pub fn set_semantics_enabled(&mut self, window_id: WindowId, enabled: bool) {
        let _ = self.with_window_mut(window_id, |record| {
            record.runtime.set_platform_semantics_enabled(enabled);
        });
    }

    /// Keeps this window's semantics available independently of the native host.
    pub fn ensure_semantics(&mut self, window_id: WindowId) -> Option<crate::SemanticsHandle> {
        self.with_window_mut(window_id, |record| record.runtime.ensure_semantics())
    }

    /// Keeps semantics active across all current and future window roots of
    /// this application. Native consumers and window-local handles do not
    /// need to change their requests.
    pub fn ensure_global_semantics(&mut self) -> crate::GlobalSemanticsHandle {
        let scope = &self.manager.global_semantics;
        if scope.start_tracking() {
            // The scope has no outstanding demand yet, so registration here
            // does not notify listeners or schedule a transition.
            for record in self
                .registry
                .borrow_mut()
                .slots
                .iter_mut()
                .filter_map(|slot| slot.record.as_mut())
            {
                record.runtime.register_global_semantics(scope);
            }
        }
        scope.acquire()
    }

    /// Whether there is platform or application demand for this window's semantics.
    #[must_use]
    pub fn semantics_enabled(&self, window_id: WindowId) -> Option<bool> {
        self.registry
            .borrow()
            .get(window_id)
            .map(|record| record.runtime.semantics_enabled())
    }

    /// Observes changes to this window's effective semantics state.
    pub fn on_semantics_enabled_changed(
        &mut self,
        window_id: WindowId,
        listener: impl Fn(bool) + 'static,
    ) -> Option<crate::SemanticsEnabledSubscription> {
        self.with_window_mut(window_id, |record| {
            record.runtime.on_semantics_enabled_changed(listener)
        })
    }

    /// Synchronizes a native accessibility tree with one window's
    /// current and future effective semantics activation.
    pub fn bind_semantics_tree_enabled(
        &mut self,
        window_id: WindowId,
        update_native_tree: impl Fn(bool) + 'static,
    ) -> Option<crate::SemanticsEnabledSubscription> {
        self.with_window_mut(window_id, |record| {
            record
                .runtime
                .bind_semantics_tree_enabled(update_native_tree)
        })
    }

    /// Updates one window's value-free bridge diagnostics after a lifecycle or
    /// action event that did not emit a tree update.
    pub fn set_accessibility_diagnostics(
        &mut self,
        window_id: WindowId,
        diagnostics: AccessibilityDiagnostics,
    ) {
        let _ = self.with_window_mut(window_id, |record| {
            record.accessibility = diagnostics;
        });
    }

    /// Selects how much profiling state is retained. Normal keeps only
    /// counters and the latest frame; higher modes retain bounded history.
    pub fn set_profiler_mode(&mut self, mode: ProfilerMode) {
        self.profiler.set_mode(mode);
    }

    /// Applies the DevTools animation speed to every live window. This is a
    /// retained animation-clock setting, not a scheduler or Tokio setting.
    pub fn set_animation_time_scale(&mut self, scale: f32) {
        for window in self.active_window_ids() {
            let _ = self.with_window_mut(window, |record| {
                record.runtime.set_animation_time_scale(scale);
            });
        }
    }

    /// Rebuilds every retained builder in every live window on the next
    /// frame. Element identity, focus, scroll offsets and signal values are
    /// kept; only widget descriptions and the callbacks they carry are
    /// replaced. Use this after application code was swapped underneath a
    /// running tree.
    #[cfg(any(debug_assertions, feature = "devtools", feature = "hot-reload"))]
    pub fn reassemble(&mut self) {
        #[cfg(feature = "devtools")]
        self.reset_structured_error_count();
        for window in self.active_window_ids() {
            let _ = self.with_window_mut(window, |record| {
                record.runtime.reassemble();
                record.warm_up_requested = true;
            });
        }
    }

    /// Loads a hot patch and [reassembles](Self::reassemble) every window.
    /// A patch that fails to load leaves the running code untouched.
    ///
    /// # Safety
    ///
    /// The patch must have been built against the executable image of this
    /// exact process; see [`HotPatch::apply`](crate::HotPatch::apply).
    #[cfg(feature = "hot-reload")]
    pub unsafe fn apply_hot_patch(
        &mut self,
        patch: crate::HotPatch,
    ) -> Result<(), crate::HotPatchError> {
        // SAFETY: forwarded caller contract.
        unsafe { patch.apply() }?;
        self.reassemble();
        Ok(())
    }

    #[must_use]
    pub const fn profiler_mode(&self) -> ProfilerMode {
        self.profiler.mode()
    }

    /// Derives frame budgets from an actual refresh rate (Hz). `None` clears.
    pub fn set_refresh_rate_hz(&mut self, hz: Option<f32>) {
        self.profiler.set_refresh_rate_hz(hz);
    }

    /// Observe completed frame reports from this application's renderer.
    /// No timing observer state is allocated until first requested.
    pub fn frame_timing_callbacks(&mut self) -> crate::FrameTimingCallbacks {
        self.timing_callbacks
            .get_or_insert_with(Default::default)
            .clone()
    }

    /// Delivers a host's native frame-phase timestamps to timeline observers.
    /// The regular renderer summary does not imply these timestamps exist.
    pub fn report_native_frame_timings(&self, timings: &[crate::NativeFrameTiming]) {
        if let Some(callbacks) = &self.timing_callbacks {
            callbacks.report_native_timeline(timings);
        }
    }

    /// Merges renderer-reported metrics into one window's latest record and
    /// feeds the application profiler history with a complete frame sample.
    pub fn note_render_metrics(
        &mut self,
        window_id: WindowId,
        mut render: RenderFrameMetrics,
        gpu: Option<GpuSample>,
    ) {
        let completed = {
            let mut registry = self.registry.borrow_mut();
            let Some(record) = registry.get_mut(window_id) else {
                return;
            };
            let frame_id = self.profiler.next_frame_id();
            render.frame = frame_id;
            record.render_metrics = render;
            record.gpu_sample = gpu;
            record.last_frame.frame = frame_id;
            // Renderer prepare/encode/submit completes the CPU picture.
            let timings = &mut record.last_frame.timings;
            timings.cpu_total = timings
                .cpu_total
                .saturating_add(render.prepare_us)
                .saturating_add(render.encode_us)
                .saturating_add(render.submit_us);
            record.last_frame
        };
        self.profiler.record(completed);
        if let Some(callbacks) = &self.timing_callbacks {
            callbacks.report(std::slice::from_ref(&completed));
        }
        // WidgetsApp explicitly opting in gets samples even in Normal mode.
        // Manually installed diagnostic overlays still obey the profiler mode.
        // With neither observer there is no snapshot allocation or widget work.
        if self.hub.observes_samples_in(self.profiler.mode())
            && self.hub.publish_due(std::time::Duration::from_millis(200))
        {
            self.hub.publish(self.performance_snapshot());
        }
    }

    /// Shared handle to the observable performance snapshot. Overlay builders
    /// read [`PerformanceHub::version`] so only they rebuild on publish.
    #[must_use]
    pub const fn performance_hub(&self) -> &PerformanceHub {
        &self.hub
    }

    #[must_use]
    pub fn profiler_history(&self) -> &FrameHistory {
        self.profiler.history()
    }

    /// Builds a complete read-only performance view. This allocates and is
    /// intended for diagnostics tooling, the debug overlay, and JSON export —
    /// never for the per-frame hot path.
    #[must_use]
    pub fn performance_snapshot(&self) -> PerformanceSnapshot {
        let mut windows = Vec::new();
        let registry = self.registry.borrow();
        for slot in &registry.slots {
            let Some(record) = slot.record.as_ref() else {
                continue;
            };
            windows.push(WindowPerformance {
                requested_frames: record.requested_frames,
                presented_frames: record.presented_frames,
                skipped_frames: record.skipped_frames,
                latest: Some(record.last_frame),
                render: record.render_metrics,
                gpu: record.gpu_sample,
            });
        }
        // Widget/text totals come from the primary window's retained tree;
        // accessibility counters merge across every live window adapter.
        let mut widgets = WidgetWorkSnapshot::default();
        let mut text = TextCacheSnapshot::default();
        let mut accessibility = AccessibilitySnapshot::default();
        for slot in &registry.slots {
            let Some(record) = slot.record.as_ref() else {
                continue;
            };
            let tree = record.runtime.tree();
            if widgets.elements_total == 0 {
                let diagnostics = tree.diagnostics();
                widgets = WidgetWorkSnapshot {
                    mounts: diagnostics.mounts,
                    unmounts: diagnostics.unmounts,
                    rebuilds: diagnostics.rebuilds,
                    layouts: diagnostics.layouts,
                    paints: diagnostics.paints,
                    composites: diagnostics.composites,
                    animation_ticks: diagnostics.animation_ticks,
                    scroll_offset_updates: diagnostics.scroll_offset_updates,
                    reconciliation_fast_paths: diagnostics.reconciliation_fast_paths,
                    layout_cache_hits: diagnostics.layout_cache_hits,
                    display_lists_reused: diagnostics.display_lists_reused,
                    compositor_only_updates: diagnostics.compositor_only_updates,
                    lazy_layouts: diagnostics.lazy_layouts,
                    items_built: diagnostics.items_built,
                    items_reused: diagnostics.items_reused,
                    child_list_scans: diagnostics.child_list_scans,
                    identical_child_bailouts: diagnostics.identical_child_bailouts,
                    elements_created: diagnostics.elements_created,
                    elements_removed: diagnostics.elements_removed,
                    elements_moved: diagnostics.elements_moved,
                    dirty_requests: diagnostics.dirty_requests,
                    dirty_queue_deduplicated: diagnostics.dirty_queue_deduplicated,
                    elements_total: tree.element_count(),
                    render_objects_total: tree.render_object_count(),
                    layers_total: usize::try_from(tree.compositor_diagnostics().layers)
                        .unwrap_or(0),
                };
                let text_diagnostics = tree.text_diagnostics();
                text = TextCacheSnapshot {
                    layouts_requested: text_diagnostics.layouts_requested,
                    cache_hits: text_diagnostics.cache_hits,
                    cache_misses: text_diagnostics.cache_misses,
                    paragraphs_reshaped: text_diagnostics.paragraphs_reshaped,
                    parley_layouts_reused: text_diagnostics.parley_layouts_reused,
                    documents_composed: text_diagnostics.documents_composed,
                };
            }
            accessibility.nodes_published += record.accessibility.nodes_published;
            accessibility.updates_skipped_unchanged +=
                record.accessibility.semantic_updates_skipped_unchanged;
        }
        let mut scheduler = scheduler_counters();
        self.scheduler_counters.apply_to(&mut scheduler);
        PerformanceSnapshot {
            scheduler,
            budget: *self.profiler.budget(),
            fps: self.profiler.frames_per_second(),
            windows,
            frame_statistics: self.profiler.history().statistics(),
            widgets,
            text,
            accessibility,
        }
    }

    #[must_use]
    pub const fn profiler_budget(&self) -> &BudgetStatistics {
        self.profiler.budget()
    }

    pub fn note_presented(&mut self, window_id: WindowId, presented: bool) {
        let mut registry = self.registry.borrow_mut();
        let Some(record) = registry.get_mut(window_id) else {
            return;
        };
        if presented {
            record.presented_frames = record.presented_frames.wrapping_add(1);
            scheduler_counters::FRAMES_PRESENTED.fetch_add(1, Ordering::Relaxed);
            self.scheduler_counters.frames_presented =
                self.scheduler_counters.frames_presented.wrapping_add(1);
        } else {
            record.skipped_frames = record.skipped_frames.wrapping_add(1);
            scheduler_counters::FRAMES_SKIPPED.fetch_add(1, Ordering::Relaxed);
            self.scheduler_counters.frames_skipped =
                self.scheduler_counters.frames_skipped.wrapping_add(1);
        }
        self.profiler.note_present(presented);
    }

    pub fn request_close(&mut self, window_id: WindowId) -> bool {
        if !self.contains_window(window_id) {
            return false;
        }
        if self
            .close_request
            .as_mut()
            .is_some_and(|callback| !callback(window_id))
        {
            return false;
        }
        if self.closing_exits(window_id) && !self.may_exit(window_id) {
            return false;
        }
        if !self.delegate_accepts_close(window_id) {
            return false;
        }
        self.close_window(window_id)
    }

    fn delegate_accepts_close(&self, window_id: WindowId) -> bool {
        let slot = self
            .registry
            .borrow()
            .shared(window_id)
            .map(|shared| shared.delegate.clone());
        let Some(slot) = slot else {
            return true;
        };
        // The callback may replace the delegate, so it runs outside the slot.
        let mut delegate = slot.take();
        let accepted = delegate.close_requested();
        if slot.borrow().is_empty() {
            slot.replace(delegate);
        }
        accepted
    }

    /// Whether closing this window ends the application.
    fn closing_exits(&self, window_id: WindowId) -> bool {
        if self.last_window_policy != LastWindowPolicy::ExitOnLastWindow {
            return false;
        }
        let registry = self.registry.borrow();
        registry.visible_ids().all(|mut id| {
            // Side windows close with their owner.
            while id != window_id {
                match registry.get(id).and_then(|record| record.parent) {
                    Some(owner) => id = owner,
                    None => return false,
                }
            }
            true
        })
    }

    pub fn close_window(&mut self, window_id: WindowId) -> bool {
        self.fail_simulation_window(window_id);
        self.fail_native_requests_for_window(window_id, PlatformOperationError::stale_resource());
        self.fail_file_dialog_requests_for_window(window_id, FileDialogError::ParentClosed);
        let slot = self
            .registry
            .borrow()
            .shared(window_id)
            .map(|shared| shared.delegate.clone());
        if let Some(slot) = slot {
            let mut delegate = slot.take();
            let closing = delegate.take_closing();
            slot.replace(delegate);
            if let Some(closing) = closing {
                closing();
            }
        }
        let record = self.registry.borrow_mut().close(window_id);
        let Some(mut record) = record else {
            self.registry.borrow_mut().stale_window_commands += 1;
            return false;
        };
        // Each side window belongs to its generational owner. Close the
        // subordinate surfaces before asking the backend to close the owner.
        for child in self.auxiliary_window_ids(window_id) {
            self.close_window(child);
        }
        // Whoever this window blocked takes input again before it goes, so
        // that the window system activates a window of this application next.
        self.manager.relations_changed.set(true);
        self.settle_window_relations();
        record
            .transient_presentations
            .write()
            .expect("transient presentation snapshot lock")
            .clear();
        record.scope.cancel();
        record.lifecycle = WindowLifecycle::Closed;
        let was_active = record.native_focused;
        record.native_focused = false;
        record.inherits_activation = false;
        record.refresh_window_scope(window_id);
        record
            .runtime
            .set_host_view_lifecycle(WindowLifecycle::Closed);
        record.runtime.dispose_window();
        self.native_commands
            .borrow_mut()
            .push_back(NativeWindowCommand::Operate(WindowCommand::new(
                window_id,
                WindowOperation::Close,
            )));
        if was_active
            && record.options.kind == incular_platform::WindowKind::Dialog
            && let Some(parent) = record.parent.filter(|&parent| self.contains_window(parent))
        {
            self.push_window_operation(parent, WindowOperation::RequestFocus);
        }
        // Explicit user close removes the auxiliary descriptor and its
        // window-scoped values; shutdown bypasses this method and therefore
        // preserves active descriptors. Not-yet-restored descriptors for other
        // windows are retained.
        let closed_restoration = record.restoration.take();
        if let (Some(metadata), Some(restoration)) = (&closed_restoration, &self.restoration) {
            restoration.remove_window_descriptor(metadata.id.as_key().as_str());
            restoration.remove_scope(&[
                RestorationKey::new("window").expect("static key"),
                metadata.id.as_key().clone(),
            ]);
        }
        self.manager.sync_restorable_windows(true);
        self.settle_restoration_frames(None);
        if self.registry.borrow().visible_count() == 0
            && self.last_window_policy == LastWindowPolicy::ExitOnLastWindow
        {
            self.should_exit = true;
        }
        record.shared.delegate.take().destroyed();
        true
    }

    fn drain_window_commands(&mut self) {
        while let Ok(queued) = self.command_receiver.try_recv() {
            let QueuedWindowCommand {
                mut command,
                request,
            } = queued;
            let Some(window_id) =
                self.resolve_window_operation(command.window_id, &command.operation)
            else {
                if let Some(request) = request {
                    Self::resolve_queued_request(
                        request,
                        Err(PlatformOperationError::with_context(
                            PlatformOperationErrorKind::InvalidState,
                            "this kind of window does not have the operation",
                        )),
                    );
                }
                continue;
            };
            command.window_id = window_id;
            match &command.operation {
                WindowOperation::Close => {
                    if let Some(request) = request {
                        Self::resolve_queued_request(
                            request,
                            Err(PlatformOperationError::with_context(
                                PlatformOperationErrorKind::InvalidState,
                                "window close does not expose a native completion request",
                            )),
                        );
                    }
                    let _ = self.close_window(window_id);
                }
                operation => {
                    let mut tracks_content_sensitivity = false;
                    let relations_changed = self.manager.relations_changed.clone();
                    let applied = self.with_window_mut(window_id, |record| {
                        match operation {
                            WindowOperation::SetTitle(title) => {
                                record.options.title.clone_from(title);
                                record.refresh_window_scope(window_id);
                            }
                            WindowOperation::SetVisible(visible) => {
                                record.options.visible = *visible;
                                record.requested_state.visible = *visible;
                                relations_changed.set(true);
                                record.lifecycle = if *visible {
                                    WindowLifecycle::Visible
                                } else {
                                    WindowLifecycle::Hidden
                                };
                            }
                            WindowOperation::SetLogicalSize(size) => {
                                if size.width.is_finite()
                                    && size.height.is_finite()
                                    && size.width > 0.0
                                    && size.height > 0.0
                                {
                                    record.content_sizing.set_explicit_size(&record.options);
                                    record.options.initial_logical_size = *size;
                                } else {
                                    return false;
                                }
                            }
                            WindowOperation::SetOuterPosition(_) => {}
                            WindowOperation::BeginMoveDrag
                            | WindowOperation::BeginResizeDrag(_) => {}
                            WindowOperation::SetMinimized(minimized) => {
                                record.requested_state.minimized = *minimized;
                            }
                            WindowOperation::SetMaximized(maximized) => {
                                record.options.maximized = *maximized;
                                record.requested_state.maximized = *maximized;
                            }
                            WindowOperation::SetFullscreen(fullscreen) => {
                                record.options.fullscreen = *fullscreen;
                                record.requested_state.fullscreen = *fullscreen;
                            }
                            WindowOperation::SetResizable(resizable) => {
                                record.options.resizable = *resizable;
                                record.requested_state.resizable = *resizable;
                            }
                            WindowOperation::SetDecorations(decorations) => {
                                record.options.decorations = *decorations;
                                record.requested_state.decorations = *decorations;
                            }
                            WindowOperation::SetLogicalSizeLimits(limits) => {
                                record.options.minimum_logical_size = limits.minimum();
                                record.options.maximum_logical_size = limits.maximum();
                                record.requested_state.size_limits = *limits;
                                record.content_sizing.reset();
                            }
                            WindowOperation::SetWindowLevel(level) => {
                                record.options.window_level = *level;
                                record.requested_state.level = *level;
                            }
                            WindowOperation::SetWindowIcon(icon) => {
                                record.options.window_icon = icon.clone();
                            }
                            WindowOperation::RequestUserAttention(_) => {}
                            WindowOperation::SetCursorGrab(_)
                            | WindowOperation::SetCursorVisible(_)
                            | WindowOperation::SetCursorPosition(_) => {}
                            WindowOperation::SetFrameRate(_) => {}
                            WindowOperation::SetContentSensitivity(sensitivity) => {
                                let scoped = record.runtime.tree().calculated_content_sensitivity();
                                if record.manages_content_sensitivity() {
                                    // Do not let a manual setting bypass a mounted
                                    // widget's capture policy or interleave with
                                    // another request whose native result is pending.
                                    if scoped.is_some()
                                        || record.pending_content_sensitivity.is_some()
                                    {
                                        return false;
                                    }
                                    let id =
                                        command.request_id.expect("manual sensitivity request id");
                                    record.pending_content_sensitivity =
                                        Some(PendingContentSensitivity {
                                            id,
                                            policy: *sensitivity,
                                            sets_fallback: true,
                                        });
                                    record.update_content_sensitivity_delivery();
                                    tracks_content_sensitivity = true;
                                } else if scoped.is_none() {
                                    record.fallback_content_sensitivity = *sensitivity;
                                    record.unknown_native_content_sensitivity = false;
                                }
                                record.requested_content_sensitivity = Some(*sensitivity);
                            }
                            WindowOperation::SetParent(parent) => {
                                record.parent = Some(*parent);
                                record.options.parent = Some(*parent);
                                record.refresh_window_scope(window_id);
                                relations_changed.set(true);
                            }
                            WindowOperation::SetPlacement(placement) => {
                                record.options.placement = Some(*placement);
                            }
                            // Only the runtime blocks windows, and it does
                            // so past this queue.
                            WindowOperation::SetEnabled(_) => return false,
                            // `Title` asks for this on every platform.
                            WindowOperation::SetSwitcherDescription(_) => {
                                let capabilities = record
                                    .capabilities
                                    .read()
                                    .expect("window capability snapshot lock");
                                return capabilities.window.switcher_description.is_supported();
                            }
                            WindowOperation::SetPreferredOrientations(_)
                            | WindowOperation::SetSystemUiMode(_)
                            | WindowOperation::SetSystemUiOverlays(_)
                            | WindowOperation::RestoreSystemUiOverlays => {}
                            WindowOperation::RequestFocus => {}
                            WindowOperation::RequestRedraw => record.runtime.request_frame(),
                            WindowOperation::Close => unreachable!(),
                        }
                        true
                    });
                    if applied == Some(true) {
                        if let Some(request) = request {
                            let request_id = command
                                .request_id
                                .expect("result-bearing command has request id");
                            let caller = (!request.cancelled.load(Ordering::Acquire))
                                .then_some(request.sender);
                            if caller.is_some() || tracks_content_sensitivity {
                                self.pending_native_requests.insert(
                                    request_id,
                                    PendingNativeRequest {
                                        window_id,
                                        sender: caller,
                                        tracks_content_sensitivity,
                                    },
                                );
                            }
                        } else {
                            debug_assert!(command.request_id.is_none());
                        }
                        let hides = matches!(operation, WindowOperation::SetVisible(false));
                        self.native_commands
                            .borrow_mut()
                            .push_back(NativeWindowCommand::Operate(command));
                        if hides
                            && self.registry.borrow().visible_count() == 0
                            && self.last_window_policy == LastWindowPolicy::ExitOnLastWindow
                        {
                            self.should_exit = true;
                        }
                        self.manager.sync_restorable_windows(true);
                    } else if applied == Some(false) {
                        if let Some(request) = request {
                            Self::resolve_queued_request(
                                request,
                                Err(PlatformOperationError::with_context(
                                    PlatformOperationErrorKind::InvalidState,
                                    "window operation arguments were rejected by the runtime",
                                )),
                            );
                        }
                    } else if applied.is_none() {
                        if let Some(request) = request {
                            Self::resolve_queued_request(
                                request,
                                Err(PlatformOperationError::stale_resource()),
                            );
                        }
                        self.registry.borrow_mut().stale_window_commands += 1;
                    }
                }
            }
        }
    }

    fn resolve_queued_request(request: QueuedNativeRequest, result: PlatformOperationResult) {
        if !request.cancelled.load(Ordering::Acquire) {
            let _ = request.sender.send(result);
        }
    }

    fn drain_native_request_cancellations(&mut self) {
        while let Ok(request_id) = self.request_cancellation_receiver.try_recv() {
            if let Some(pending) = self.pending_native_requests.get_mut(&request_id)
                && pending.tracks_content_sensitivity
            {
                // Dropping the caller does not cancel the native operation.
                // Keep its policy acknowledgement to protect later frames.
                pending.sender = None;
            } else {
                self.pending_native_requests.remove(&request_id);
            }
        }
    }

    fn fail_native_requests_for_window(
        &mut self,
        window_id: WindowId,
        error: PlatformOperationError,
    ) {
        let request_ids = self
            .pending_native_requests
            .iter()
            .filter_map(|(request_id, request)| {
                (request.window_id == window_id).then_some(*request_id)
            })
            .collect::<Vec<_>>();
        for request_id in request_ids {
            if let Some(request) = self.pending_native_requests.remove(&request_id)
                && let Some(sender) = request.sender
            {
                let _ = sender.send(Err(error.clone()));
            }
        }
    }

    fn fail_all_native_requests(&mut self, error: PlatformOperationError) {
        while self.request_cancellation_receiver.try_recv().is_ok() {}
        for (_, request) in self.pending_native_requests.drain() {
            if let Some(sender) = request.sender {
                let _ = sender.send(Err(error.clone()));
            }
        }
        while let Ok(queued) = self.command_receiver.try_recv() {
            if let Some(request) = queued.request {
                Self::resolve_queued_request(request, Err(error.clone()));
            }
        }
    }

    fn drain_file_dialog_requests(&mut self) {
        while let Ok(queued) = self.file_dialog_receiver.try_recv() {
            if queued.cancelled.load(std::sync::atomic::Ordering::Acquire) {
                continue;
            }
            if !self.contains_window(queued.window_id) {
                let _ = queued.sender.send(Err(FileDialogError::ParentClosed));
                continue;
            }
            let capabilities = self
                .window_capabilities(queued.window_id)
                .expect("live file-dialog parent has capabilities")
                .application_services
                .file_dialogs;
            if let Some(error) = explicitly_unsupported_request(capabilities, &queued.request) {
                let _ = queued.sender.send(Err(error));
                continue;
            }
            let request_id = queued.request_id;
            let window_id = queued.window_id;
            self.pending_file_dialog_requests.insert(
                request_id,
                PendingFileDialogRequest {
                    window_id,
                    request: queued.request,
                    sender: Some(queued.sender),
                    cancelled: queued.cancelled,
                },
            );
            if self.active_file_dialog_requests.contains_key(&window_id) {
                self.queued_file_dialog_requests
                    .entry(window_id)
                    .or_default()
                    .push_back(request_id);
            } else {
                self.activate_file_dialog(request_id);
            }
        }
    }

    fn activate_file_dialog(&mut self, request_id: FileDialogRequestId) {
        let Some(pending) = self.pending_file_dialog_requests.get(&request_id) else {
            return;
        };
        if pending.cancelled.load(std::sync::atomic::Ordering::Acquire) {
            let window_id = pending.window_id;
            self.pending_file_dialog_requests.remove(&request_id);
            self.promote_next_file_dialog(window_id);
            return;
        }
        let window_id = pending.window_id;
        debug_assert!(!self.active_file_dialog_requests.contains_key(&window_id));
        self.active_file_dialog_requests
            .insert(window_id, request_id);
        self.native_file_dialog_requests
            .push_back(NativeFileDialogRequest {
                request_id,
                window_id,
                request: pending.request.clone(),
            });
    }

    fn promote_next_file_dialog(&mut self, window_id: WindowId) {
        if self.active_file_dialog_requests.contains_key(&window_id)
            || !self.contains_window(window_id)
        {
            return;
        }
        loop {
            let next = self
                .queued_file_dialog_requests
                .get_mut(&window_id)
                .and_then(VecDeque::pop_front);
            let Some(request_id) = next else {
                self.queued_file_dialog_requests.remove(&window_id);
                return;
            };
            let cancelled = self
                .pending_file_dialog_requests
                .get(&request_id)
                .is_none_or(|pending| pending.cancelled.load(std::sync::atomic::Ordering::Acquire));
            if cancelled {
                self.pending_file_dialog_requests.remove(&request_id);
                continue;
            }
            self.activate_file_dialog(request_id);
            return;
        }
    }

    fn drain_file_dialog_cancellations(&mut self) {
        while let Ok(request_id) = self.file_dialog_cancellation_receiver.try_recv() {
            let Some(window_id) = self
                .pending_file_dialog_requests
                .get(&request_id)
                .map(|pending| pending.window_id)
            else {
                continue;
            };
            let is_active = self.active_file_dialog_requests.get(&window_id) == Some(&request_id);
            if is_active {
                // If the desktop host has not taken this request yet, cancellation
                // can prevent native presentation and the FIFO may advance.
                let not_started = self.pending_file_dialog_requests.phase(&request_id)
                    == Some(RequestPhase::Queued);
                self.native_file_dialog_requests
                    .retain(|request| request.request_id != request_id);
                if not_started {
                    self.active_file_dialog_requests.remove(&window_id);
                    self.pending_file_dialog_requests.remove(&request_id);
                    self.promote_next_file_dialog(window_id);
                } else if let Some(pending) = self.pending_file_dialog_requests.get_mut(&request_id)
                {
                    // The native modal operation already owns the slot. Detach
                    // result delivery, but keep serialization until completion.
                    pending.sender = None;
                    self.pending_file_dialog_requests.abandon(&request_id);
                }
            } else {
                if let Some(queue) = self.queued_file_dialog_requests.get_mut(&window_id) {
                    queue.retain(|queued| *queued != request_id);
                    if queue.is_empty() {
                        self.queued_file_dialog_requests.remove(&window_id);
                    }
                }
                self.pending_file_dialog_requests.remove(&request_id);
            }
        }
    }

    fn fail_file_dialog_requests_for_window(
        &mut self,
        window_id: WindowId,
        error: FileDialogError,
    ) {
        self.native_file_dialog_requests
            .retain(|request| request.window_id != window_id);
        self.active_file_dialog_requests.remove(&window_id);
        self.queued_file_dialog_requests.remove(&window_id);
        let request_ids = self
            .pending_file_dialog_requests
            .iter()
            .filter_map(|(request_id, pending)| {
                (pending.window_id == window_id).then_some(*request_id)
            })
            .collect::<Vec<_>>();
        for request_id in request_ids {
            if let Some(mut pending) = self.pending_file_dialog_requests.remove(&request_id)
                && !pending.cancelled.load(std::sync::atomic::Ordering::Acquire)
                && let Some(sender) = pending.sender.take()
            {
                let _ = sender.send(Err(error.clone()));
            }
        }
    }

    fn fail_all_file_dialog_requests(&mut self, error: FileDialogError) {
        self.file_dialog_bridge.stop();
        while self.file_dialog_cancellation_receiver.try_recv().is_ok() {}
        while let Ok(queued) = self.file_dialog_receiver.try_recv() {
            if !queued.cancelled.load(std::sync::atomic::Ordering::Acquire) {
                let _ = queued.sender.send(Err(error.clone()));
            }
        }
        for (_, mut pending) in self.pending_file_dialog_requests.drain() {
            if !pending.cancelled.load(std::sync::atomic::Ordering::Acquire)
                && let Some(sender) = pending.sender.take()
            {
                let _ = sender.send(Err(error.clone()));
            }
        }
        self.active_file_dialog_requests.clear();
        self.queued_file_dialog_requests.clear();
        self.native_file_dialog_requests.clear();
    }

    /// Takes native file-dialog work ready to start. At most one request per
    /// parent window is active; later requests for that window remain FIFO in
    /// the runtime until completion or cancellation.
    pub fn take_native_file_dialog_requests(&mut self) -> Vec<NativeFileDialogRequest> {
        self.drain_file_dialog_requests();
        self.drain_file_dialog_cancellations();
        let requests: Vec<_> = self.native_file_dialog_requests.drain(..).collect();
        for request in &requests {
            self.pending_file_dialog_requests
                .dispatch(&request.request_id);
        }
        requests
    }

    /// Completes one active file dialog and promotes the next request for the
    /// same parent. Backends must invoke this only on the application UI/event
    /// loop thread; native dialog objects never cross this boundary.
    pub fn complete_file_dialog(
        &mut self,
        completion: NativeFileDialogCompletion,
    ) -> FileDialogCompletionStatus {
        let Some(pending) = self
            .pending_file_dialog_requests
            .get(&completion.request_id)
        else {
            return FileDialogCompletionStatus::UnknownRequest;
        };
        if pending.window_id != completion.window_id {
            return FileDialogCompletionStatus::TargetMismatch;
        }
        if self.active_file_dialog_requests.get(&completion.window_id)
            != Some(&completion.request_id)
        {
            return FileDialogCompletionStatus::UnknownRequest;
        }

        let Ok(mut pending) = self
            .pending_file_dialog_requests
            .complete(&completion.request_id, |_| true)
        else {
            return FileDialogCompletionStatus::UnknownRequest;
        };
        self.active_file_dialog_requests
            .remove(&completion.window_id);

        let (result, status) = match completion.result {
            Ok(outcome) if result_matches_request(&pending.request, &outcome) => {
                (Ok(outcome), FileDialogCompletionStatus::Completed)
            }
            Ok(_) => (
                Err(FileDialogError::InvalidResult),
                FileDialogCompletionStatus::InvalidResult,
            ),
            Err(error) => (Err(error), FileDialogCompletionStatus::Completed),
        };
        if !pending.cancelled.load(std::sync::atomic::Ordering::Acquire)
            && let Some(sender) = pending.sender.take()
        {
            let _ = sender.send(result);
        }
        self.promote_next_file_dialog(completion.window_id);
        status
    }

    fn drain_global_shortcut_requests(&mut self) {
        drain_queued(
            &self.global_shortcut_receiver,
            &mut self.pending_global_shortcut_requests,
            &mut self.native_global_shortcut_requests,
        );
        if !self
            .pending_global_shortcut_requests
            .iter()
            .any(|(_, pending)| pending.reply.is_abandoned())
        {
            return;
        }
        let abandoned: Vec<_> = self
            .pending_global_shortcut_requests
            .iter()
            .filter(|(_, pending)| pending.reply.is_abandoned())
            .map(|(id, pending)| (*id, pending.operation))
            .collect();
        for (id, operation) in abandoned {
            if self.pending_global_shortcut_requests.phase(&id) == Some(RequestPhase::Queued) {
                if matches!(operation, NativeGlobalShortcutOperation::Register { .. }) {
                    self.pending_global_shortcut_requests.remove(&id);
                    self.native_global_shortcut_requests
                        .retain(|request| request.request_id != id);
                }
            } else {
                self.pending_global_shortcut_requests.abandon(&id);
            }
        }
    }

    fn fail_all_global_shortcut_requests(&mut self) {
        self.global_shortcut_bridge.stop();
        while let Ok(queued) = self.global_shortcut_receiver.try_recv() {
            queued.reply.finish(
                queued.operation,
                Err(incular_platform::GlobalShortcutError::ApplicationStopped),
            );
        }
        for (_, pending) in self.pending_global_shortcut_requests.drain() {
            pending.reply.finish(
                pending.operation,
                Err(incular_platform::GlobalShortcutError::ApplicationStopped),
            );
        }
        self.native_global_shortcut_requests.clear();
    }

    /// Takes application-scoped global-shortcut work ready for the native UI
    /// thread. Custom desktop embedders may implement this boundary without
    /// exposing native hotkey handles to runtime/application code.
    #[doc(hidden)]
    pub fn take_native_global_shortcut_requests(&mut self) -> Vec<NativeGlobalShortcutRequest> {
        self.drain_global_shortcut_requests();
        let requests: Vec<_> = self.native_global_shortcut_requests.drain(..).collect();
        for request in &requests {
            self.pending_global_shortcut_requests
                .dispatch(&request.request_id);
        }
        requests
    }

    /// Completes one native global-shortcut request. If the requesting future
    /// was abandoned after a registration succeeded, the caller is instructed
    /// to roll that native registration back immediately.
    #[doc(hidden)]
    pub fn complete_global_shortcut_request(
        &mut self,
        completion: NativeGlobalShortcutCompletion,
    ) -> GlobalShortcutCompletionStatus {
        let Ok(pending) = self
            .pending_global_shortcut_requests
            .complete(&completion.request_id, |_| true)
        else {
            return GlobalShortcutCompletionStatus::UnknownRequest;
        };
        pending.reply.finish(pending.operation, completion.result)
    }

    /// Completes one result-bearing native operation. Backends call this only
    /// after applying the operation on the owning native/UI thread.
    pub fn complete_native_operation(
        &mut self,
        completion: NativeOperationCompletion,
    ) -> NativeOperationCompletionStatus {
        let pending = match self
            .pending_native_requests
            .complete(&completion.request_id, |pending| {
                pending.window_id == completion.window_id
            }) {
            Ok(pending) => pending,
            Err(CompletionRejection::TargetMismatch) => {
                return NativeOperationCompletionStatus::TargetMismatch;
            }
            Err(_) => return NativeOperationCompletionStatus::UnknownRequest,
        };
        if !self.contains_window(completion.window_id) {
            if let Some(sender) = pending.sender {
                let _ = sender.send(Err(PlatformOperationError::stale_resource()));
            }
            return NativeOperationCompletionStatus::StaleTarget;
        }
        let status = if pending.tracks_content_sensitivity {
            self.complete_content_sensitivity(&completion)
        } else {
            if let Err(error) = &completion.result {
                let error = error.clone();
                let _ = self.with_window_mut(completion.window_id, |record| {
                    record.last_platform_error = Some(error);
                });
            }
            NativeOperationCompletionStatus::Completed
        };
        if let Some(sender) = pending.sender {
            let _ = sender.send(completion.result);
        }
        status
    }

    fn complete_content_sensitivity(
        &mut self,
        completion: &NativeOperationCompletion,
    ) -> NativeOperationCompletionStatus {
        self.with_window_mut(completion.window_id, |record| {
            let Some(request) = record.pending_content_sensitivity else {
                return NativeOperationCompletionStatus::UnknownRequest;
            };
            if completion.request_id != request.id {
                return NativeOperationCompletionStatus::UnknownRequest;
            }
            record.pending_content_sensitivity = None;
            record.applied_content_sensitivity = match &completion.result {
                Ok(()) => {
                    if request.sets_fallback {
                        record.fallback_content_sensitivity = request.policy;
                        record.unknown_native_content_sensitivity = false;
                    }
                    Some(request.policy)
                }
                Err(error) => {
                    record.last_platform_error = Some(error.clone());
                    None
                }
            };
            record.update_content_sensitivity_delivery();
            // A newer desired policy may have arrived during the request.
            record.runtime.request_frame();
            NativeOperationCompletionStatus::Completed
        })
        .unwrap_or(NativeOperationCompletionStatus::UnknownRequest)
    }

    /// Takes all UI-thread native operations. Adapters must call this only
    /// from their event-loop callback; creation is consequently valid for
    /// Winit 0.30's active-loop restriction.
    pub fn take_native_window_commands(&mut self) -> Vec<NativeWindowCommand> {
        self.drain_window_commands();
        self.settle_window_relations();
        self.drain_native_request_cancellations();
        let commands: Vec<_> = self.native_commands.borrow_mut().drain(..).collect();
        for command in &commands {
            if let NativeWindowCommand::Operate(command) = command
                && let Some(id) = command.request_id
            {
                self.pending_native_requests.dispatch(&id);
            }
        }
        commands
    }

    #[must_use]
    pub const fn should_exit(&self) -> bool {
        self.should_exit
    }

    #[must_use]
    pub fn window_diagnostics(&self, window_id: WindowId) -> Option<WindowDiagnostics> {
        let registry = self.registry.borrow();
        let slot = registry.slots.get(window_id.index() as usize)?;
        if slot.generation != window_id.generation() {
            return None;
        }
        let record = slot.record.as_ref()?;
        Some(WindowDiagnostics {
            id: window_id,
            title: record.options.title.clone(),
            logical_size: record.metrics.logical_size(),
            physical_size: record.metrics.physical_size,
            scale_factor: record.metrics.scale_factor,
            visible: record.options.visible,
            native_focused: record.native_focused,
            lifecycle: record.lifecycle,
            application_lifecycle: record.runtime.lifecycle(),
            frame_requested: record.runtime.frame_requested(),
            requested_frames: record.requested_frames,
            presented_frames: record.presented_frames,
            skipped_frames: record.skipped_frames,
            input_events: record.input_events,
            surface_generation: record.surface_generation,
            content_sensitivity: record
                .runtime
                .tree()
                .calculated_content_sensitivity()
                .unwrap_or(record.fallback_content_sensitivity),
            elements: record.runtime.tree().element_count(),
            render_objects: record.runtime.tree().render_object_count(),
            semantics: record.runtime.tree().semantics().len(),
            accessibility: record.accessibility,
            capabilities: *record
                .capabilities
                .read()
                .expect("window capability snapshot lock"),
            last_platform_error: record.last_platform_error.clone(),
            requested_state: record.requested_state,
            observed_state: *record
                .observed_state
                .read()
                .expect("window observed-state snapshot lock"),
            transient_presentations: record
                .transient_presentations
                .read()
                .expect("transient presentation snapshot lock")
                .clone(),
        })
    }

    #[must_use]
    pub fn diagnostics(&self) -> ApplicationDiagnostics {
        let registry = self.registry.borrow();
        ApplicationDiagnostics {
            windows_created: registry.windows_created,
            windows_closed: registry.windows_closed,
            active_windows: registry.iter_ids().count(),
            stale_window_commands: registry.stale_window_commands,
            pending_native_requests: self.pending_native_requests.len(),
            pending_file_dialog_requests: self.pending_file_dialog_requests.len(),
        }
    }

    /// Returns value-free health and persistence-coalescing data when the
    /// application opted into restoration.
    #[must_use]
    pub fn restoration_diagnostics(&self) -> Option<RestorationDiagnostics> {
        self.restoration
            .as_ref()
            .map(restoration::RestorationManager::diagnostics)
    }

    /// Returns the configured snapshot path for developer tooling. In-memory
    /// and custom stores intentionally have no filesystem location.
    #[must_use]
    pub fn restoration_path(&self) -> Option<std::path::PathBuf> {
        self.restoration
            .as_ref()
            .and_then(restoration::RestorationManager::store_location)
    }

    /// Tells whether the system ended the app before and now brings it back.
    /// If not, someone closed it, and an application with
    /// [`RestorationConfig::forget_when_closed`] starts afresh.
    ///
    /// Phone shells call this once, before the first frame. Without a call the
    /// restored values stay.
    pub fn begin_launch(&mut self, ended_by_system: bool) {
        let Some(waiting) = self.awaits_launch.take() else {
            return;
        };
        if !ended_by_system && let Some(restoration) = &self.restoration {
            restoration.forget_session();
        }
        waiting.set(false);
    }

    /// Removes every opt-in persisted value and every restorable-window
    /// descriptor. The deletion is coalesced through the normal Tokio-backed
    /// persistence pipeline; call [`Self::flush_restoration`] before an
    /// immediate process handoff if required.
    pub fn reset_restoration(&mut self) -> bool {
        let Some(restoration) = &self.restoration else {
            return false;
        };
        restoration.reset();
        true
    }

    /// Bypasses the normal 250ms debounce but still writes on Tokio's
    /// blocking pool. A pending frame gets to finish first so its state
    /// changes are saved with the rest. A lifecycle shutdown flushes
    /// without waiting for a frame.
    pub fn flush_restoration(&mut self) -> bool {
        let Some(restoration) = &self.restoration else {
            return false;
        };
        let registry = self.registry.borrow();
        let mut has_drawable_window = false;
        let mut redraws = Vec::new();
        for id in registry.ids() {
            if let Some(record) = registry.get(id)
                && record.options.visible
                && !record.metrics.physical_size.is_zero()
            {
                has_drawable_window = true;
                if record.frame_scheduled {
                    redraws.push(id);
                }
            }
        }
        drop(registry);
        let scheduler_frame =
            has_drawable_window && incular_animation::scheduler::has_scheduled_frame();
        if scheduler_frame || !redraws.is_empty() {
            self.restoration_frame_barrier = Some(RestorationFrameBarrier {
                scheduler_frame,
                redraws,
            });
            restoration.defer_flush_until_frame();
        } else {
            self.restoration_frame_barrier = None;
            restoration.flush();
        }
        true
    }

    fn settle_restoration_frames(&mut self, completed: Option<WindowId>) {
        let Some(barrier) = self.restoration_frame_barrier.as_mut() else {
            return;
        };
        let registry = self.registry.borrow();
        let drawable = |id| {
            registry.get(id).is_some_and(|record| {
                record.options.visible && !record.metrics.physical_size.is_zero()
            })
        };
        if completed.is_some()
            || (barrier.scheduler_frame && !registry.ids().into_iter().any(drawable))
        {
            barrier.scheduler_frame = false;
        }
        barrier
            .redraws
            .retain(|&id| completed != Some(id) && drawable(id));
        drop(registry);
        if !barrier.scheduler_frame && barrier.redraws.is_empty() {
            self.restoration_frame_barrier = None;
            if let Some(restoration) = &self.restoration {
                restoration.finish_frame();
            }
        }
    }

    /// Flushes restoration and bounded-waits for the blocking save to settle,
    /// mirroring the shutdown handoff. Used when the host may freeze or kill
    /// the process after the lifecycle event (for example mobile suspend).
    fn flush_restoration_and_wait(&mut self) {
        self.restoration_frame_barrier = None;
        let Some(restoration) = self.restoration.clone() else {
            return;
        };
        restoration.flush();
        // A browser thread cannot block: the save completes on a later turn.
        #[cfg(not(target_arch = "wasm32"))]
        {
            let deadline = Instant::now() + std::time::Duration::from_millis(100);
            while !restoration.is_clean() && Instant::now() < deadline {
                self.process_runtime_work();
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
    }

    #[must_use]
    pub fn debug_dump(&self) -> String {
        let mut lines = vec!["Application".to_owned()];
        if let Some(restoration) = &self.restoration {
            lines.push(restoration.debug_dump());
        }
        for id in self.active_window_ids() {
            if let Some(window) = self.window_diagnostics(id) {
                lines.push(format!(
                    "  {id} title={:?} {:.0}x{:.0} @{} focused={}\n    root elements={} render={} semantics={} dirty={}",
                    window.title,
                    window.logical_size.width,
                    window.logical_size.height,
                    window.scale_factor,
                    window.native_focused,
                    window.elements,
                    window.render_objects,
                    window.semantics,
                    window.frame_requested,
                ));
            }
        }
        lines.join("\n")
    }

    pub fn shutdown(&mut self) {
        incular_platform::device::visibility::set_app_visible(false);
        crate::preferences::flush_all();
        self.flush_restoration_before_shutdown();
        self.application_shell.stop();
        self.manager.bridge.stop();
        self.fail_all_file_dialog_requests(FileDialogError::ApplicationStopped);
        self.fail_all_global_shortcut_requests();
        self.fail_all_native_requests(PlatformOperationError::with_context(
            PlatformOperationErrorKind::Unavailable,
            "application runtime stopped before native completion",
        ));
        let ids = self.active_window_ids();
        for id in ids {
            self.fail_simulation_window(id);
            if let Some(mut record) = self.registry.borrow_mut().close(id) {
                record.scope.cancel();
                record.runtime.dispose_window();
            }
        }
        self.native_commands.borrow_mut().clear();
        self.scheduler.borrow_mut().shutdown();
        self.stop_simulation();
        self.should_exit = true;
    }

    fn flush_restoration_before_shutdown(&mut self) {
        self.flush_restoration_and_wait();
    }

    /// Compatibility escape hatch for existing single-window embedders and
    /// tests. Extra windows are cancelled; desktop `run` retains all windows.
    /// Pending restoration state is flushed with the same bounded wait as
    /// shutdown so the extracted runtime does not silently drop it.
    #[must_use]
    pub fn into_runtime(mut self) -> Runtime {
        self.begin_launch(true);
        self.flush_restoration_and_wait();
        self.manager.bridge.stop();
        self.fail_all_file_dialog_requests(FileDialogError::ApplicationStopped);
        self.fail_all_global_shortcut_requests();
        let primary = self.primary_window;
        let mut primary_record = self
            .registry
            .borrow_mut()
            .close(primary)
            .expect("application primary window exists");
        for id in self.active_window_ids() {
            if let Some(record) = self.registry.borrow_mut().close(id) {
                record.scope.cancel();
            }
        }
        primary_record.runtime.window_manager = None;
        primary_record.runtime.window_id = None;
        primary_record.runtime.rebind_builders();
        primary_record.runtime.rebind_semantics_dispatcher();
        primary_record
            .runtime
            .unregister_global_semantics(&self.manager.global_semantics);
        primary_record.runtime
    }
}

/// Builds the repaint-contained overlay visual from one snapshot.
fn overlay_widget(snapshot: &PerformanceSnapshot) -> incular_widgets::Widget {
    use incular_widgets::{DecoratedBox, Padding, Text, Widget};
    let lines = snapshot.overlay_lines();
    let monospace = || {
        incular_widgets::TextStyle::default()
            .family(incular_text::FontFamily::Monospace)
            .font_size(11.)
            .color(incular_core::Color::rgba(190, 220, 255, 255))
    };
    let rows: Vec<Widget> = lines
        .into_iter()
        .map(|line| Widget::from(Text::new(line).style(monospace())))
        .collect();
    // The overlay is diagnostic chrome, not an application control. Keep the
    // visual mounted in the tree while allowing the widgets underneath it to
    // receive pointer events, just like Flutter's non-interactive performance
    // overlay.
    Widget::from(
        incular_widgets::IgnorePointer::new(Widget::from(incular_widgets::RepaintBoundary::new(
            Widget::from(
                DecoratedBox::new(Padding::all(
                    6.,
                    incular_widgets::Column::new(rows)
                        .cross_axis_alignment(incular_widgets::CrossAxisAlignment::Start),
                ))
                .background(incular_core::Color::rgba(12, 14, 18, 216))
                .radius(4.)
                .border(incular_rendering::Border {
                    color: incular_core::Color::rgba(120, 170, 245, 90),
                    width: 1.,
                }),
            ),
        )))
        .ignoring(true),
    )
}

/// What a Flutter state means to the parts of the runtime that predate it.
/// A detached application keeps the last one.
fn platform_lifecycle(state: AppLifecycleState) -> Option<PlatformLifecycle> {
    match state {
        AppLifecycleState::Detached => None,
        AppLifecycleState::Resumed => Some(PlatformLifecycle::Active),
        AppLifecycleState::Inactive | AppLifecycleState::Hidden => {
            Some(PlatformLifecycle::Inactive)
        }
        AppLifecycleState::Paused => Some(PlatformLifecycle::Suspended),
    }
}
