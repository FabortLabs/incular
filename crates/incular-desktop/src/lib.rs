//! Shared desktop event-loop bridge for Incular.
mod application_shell;
mod auxiliary_positioning;
#[cfg(not(target_arch = "wasm32"))]
mod background;
#[cfg_attr(target_arch = "wasm32", path = "browser/clipboard.rs")]
mod clipboard;
mod content_protection;
#[cfg(not(target_arch = "wasm32"))]
mod device_files;
mod display;
mod display_identity;
mod environment;
mod external_drag;
mod file_dialogs;
#[cfg_attr(target_arch = "wasm32", path = "browser/global_shortcuts.rs")]
mod global_shortcuts;
mod gpu_recovery;
mod host_environment;
mod input;
mod mouse_look;
mod native_requests;
pub use mouse_look::{
    NativeMouseLookEnd, NativeMouseLookEvent, NativeMouseLookSink, NativeMouseLookStart,
};
mod owned_windows;
mod pen_input;
mod platform_menus;
mod platform_services;
mod pointer;
#[cfg(all(feature = "spell-check", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub mod spell_check;
pub use pen_input::{NativePenChange, NativePenEvent, NativePenSink};
mod presentation;
mod resize;
mod window_host;
pub mod winit_adapter;
use input::{InputKind, WindowInputState};
use window_host::{NativeAccessibilityState, NativeWindowState};
#[cfg_attr(target_arch = "wasm32", path = "browser/single_instance.rs")]
mod single_instance;
mod transient_input;
mod transients;

#[doc(hidden)]
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub use application_shell::NativeTrays;
pub use application_shell::{ShellEventRegistration, ShellEventSink, emit_shell_event};
pub use auxiliary_positioning::{AuxiliaryWindowGeometry, NativePlacement, plan_auxiliary_window};
#[cfg(not(target_arch = "wasm32"))]
pub use background::install as install_background_host;
#[doc(hidden)]
pub use content_protection::ContentProtection;
pub use external_drag::ExternalFileDragState;
pub use gpu_recovery::GpuContextChange;
pub use incular_host::PresentGate;
pub use owned_windows::{centered_origin, satellite_offset, satellite_origin};
#[doc(hidden)]
pub use platform_menus::{
    NativeMenuCommandId, NativeMenuCommandRegistry, NativeMenuMessage, NativeMenuRegistryError,
    format_menu_shortcut, matching_menu_shortcut, native_menu_structure_equal,
};
pub use platform_services::{
    DefaultDesktopPlatformServices, DesktopApplicationShellServices, DesktopPlatformServices,
    DesktopSemanticsEvent, NativeTrackpadInput, NativeTrackpadSink, bind_desktop_system_alert,
    transient_role,
};
#[doc(hidden)]
pub use single_instance::{
    SingleInstanceError, SingleInstancePrimary, SingleInstanceRole, acquire_single_instance,
};
#[doc(hidden)]
#[cfg(not(target_arch = "wasm32"))]
pub use single_instance::{acquire_for_links_in, acquire_single_instance_in};

use crate::winit_adapter::native_window_system;
use accesskit_winit::{
    Adapter as AccessKitAdapter, Event as AccessKitEvent, WindowEvent as AccessKitWindowEvent,
};
use incular_accessibility::AccessKitProjection;
use incular_config::Constraints;
#[cfg(feature = "devtools")]
use incular_core::InputEvent;
use incular_core::Offset;
use incular_core::WindowResizeDirection;
use incular_core::time::Instant;
use incular_platform::{
    ApplicationActivation, Assertiveness, CapabilitySupport, CursorGrabMode, Fullscreen,
    NativeOperationCompletion, NativeWindowSystem, PhysicalScreenPosition, PhysicalSize,
    PlatformCapabilities, PlatformEvent, PlatformLifecycle, PlatformOperationError,
    PlatformOperationErrorKind, SemanticsAnnouncement, SemanticsEvent, UserAttentionType,
    WindowCommand, WindowEvent as IncularWindowEvent, WindowIcon, WindowId as IncularWindowId,
    WindowKind, WindowLevel, WindowLifecycle, WindowMetrics, WindowObservedState, WindowOperation,
    WindowOptions,
};
use incular_runtime::{
    Application, NativeApplicationShellEvent, NativeFileDialogCompletion, NativeWindowCommand,
    Runtime, RuntimeWake, TransientFallbackReason,
};
use incular_wgpu::{ReclaimStaleTextures, SharedGpuContext, SharedImageMaintenance};
use incular_widgets::{PlatformMenuDelegate, ShortcutModifiers, internal::ActionId};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};
#[cfg(feature = "devtools")]
use std::{path::PathBuf, process::Command};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalPosition, PhysicalPosition},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{
        CursorGrabMode as NativeCursorGrabMode, Icon as NativeWindowIcon,
        ResizeDirection as NativeResizeDirection, UserAttentionType as NativeAttentionType, Window,
        WindowAttributes, WindowId as NativeWindowId, WindowLevel as NativeWindowLevel,
    },
};

use crate::clipboard::DesktopClipboard;
#[doc(hidden)]
#[cfg(not(target_arch = "wasm32"))]
pub use crate::clipboard::desktop_clipboard_write_report;
#[cfg(not(target_arch = "wasm32"))]
pub use crate::clipboard::install_device_clipboard;
use crate::display::DesktopDisplayRegistry;
use crate::environment::DesktopEnvironmentProvider;
#[doc(hidden)]
pub use crate::file_dialogs::desktop_file_dialog_capabilities;
use crate::global_shortcuts::{
    DesktopGlobalShortcuts, GlobalShortcutEventSinkGuard, NativeGlobalShortcutEvent,
};
use crate::pointer::{NativeCursorCoordinator, PointerDeviceRegistry};
use crate::transients::{NativeTransientState, TransientHostKey, TransientNativeRejection};

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("event-loop setup failed: {0}")]
    EventLoop(#[source] winit::error::EventLoopError),
    #[error("single-instance setup failed: {0}")]
    SingleInstance(#[source] SingleInstanceError),
}

/// Runs a native desktop window until close. The renderer's owned surface target
/// keeps the native window alive for the complete surface lifetime.
pub fn run_window(
    runtime: Runtime,
    on_action: impl FnMut(ActionId) + 'static,
) -> Result<(), RunError> {
    run_window_with_services(runtime, on_action, DefaultDesktopPlatformServices)
}

/// Runs the standalone-runtime desktop path with the same OS environment and
/// lifecycle facade used by [`run_application_with_services`]. Platform crates
/// call this so `run_window` and `run_application` never disagree about native
/// theme, locale, accessibility, input, or lifecycle state.
#[doc(hidden)]
pub fn run_window_with_services(
    runtime: Runtime,
    on_action: impl FnMut(ActionId) + 'static,
    platform_services: impl DesktopPlatformServices + 'static,
) -> Result<(), RunError> {
    run_application_with_services(
        Application::from_runtime(runtime, on_action),
        platform_services,
    )
}

/// A Tokio completion wake has no payload: `Runtime` owns the bounded UI
/// message drain and runs it on the UI thread when this user event reaches
/// Winit.
enum RuntimeWakeEvent {
    Runtime,
    #[cfg(feature = "devtools")]
    DevTools,
    #[cfg(not(target_arch = "wasm32"))]
    UiWork(incular_platform::device::UiWork),
    #[cfg(not(target_arch = "wasm32"))]
    Files(incular_platform::files::FilesRequest),
    #[cfg(not(target_arch = "wasm32"))]
    Quit,
    #[cfg(feature = "hot-reload")]
    HotPatch(incular_runtime::HotPatch),
    Accessibility(AccessKitEvent),
    FileDialog(NativeFileDialogCompletion),
    ApplicationActivation(ApplicationActivation),
    GlobalShortcut(NativeGlobalShortcutEvent),
    ApplicationShell(NativeApplicationShellEvent),
    /// The user responded to a notification, which may lead to a link.
    NotificationOpened(Option<Box<incular_platform::links::Url>>),
    SingleInstanceActivation,
    SystemEnvironmentChanged,
    NativePen(Box<(NativeWindowId, NativePenEvent)>),
    MouseLook(Box<(NativeWindowId, u64, NativeMouseLookEvent)>),
    NativeTrackpad(NativeWindowId, IncularWindowId, NativeTrackpadInput),
    /// The compositor thread finished a frame; settle it on this thread.
    #[cfg(not(target_arch = "wasm32"))]
    CompositorFrame,
    /// A browser window whose renderer finished initializing on a later page
    /// task. Native targets create renderers inline and never send this.
    #[cfg(target_arch = "wasm32")]
    WindowRendererReady(Box<(PendingWindow, NewRenderer)>),
}

/// A window's renderer and the device it draws with.
type NewRenderer =
    Result<(incular_wgpu::WgpuRenderer, SharedGpuContext), incular_wgpu::RendererError>;

/// A native window that exists but has no renderer yet.
struct PendingWindow {
    id: IncularWindowId,
    options: WindowOptions,
    window: Arc<winit::window::Window>,
    metrics: WindowMetrics,
}

impl std::fmt::Debug for PendingWindow {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PendingWindow")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl From<AccessKitEvent> for RuntimeWakeEvent {
    fn from(event: AccessKitEvent) -> Self {
        Self::Accessibility(event)
    }
}

fn native_trackpad_sink(
    proxy: &winit::event_loop::EventLoopProxy<RuntimeWakeEvent>,
    native: NativeWindowId,
    owner: IncularWindowId,
) -> NativeTrackpadSink {
    let proxy = proxy.clone();
    Arc::new(move |input| {
        let _ = proxy.send_event(RuntimeWakeEvent::NativeTrackpad(native, owner, input));
    })
}

struct DesktopWake(winit::event_loop::EventLoopProxy<RuntimeWakeEvent>);
impl RuntimeWake for DesktopWake {
    fn wake(&self) {
        let _ = self.0.send_event(RuntimeWakeEvent::Runtime);
    }
}
#[cfg(feature = "devtools")]
mod devtools_automation;
/// Runs an application built with Incular's declarative root API. Button
/// callbacks are dispatched by `Runtime`; the legacy action callback is empty.
#[cfg(feature = "devtools")]
pub mod devtools_overlay;
#[cfg(feature = "devtools")]
pub mod devtools_runner;
#[cfg(feature = "hot-reload")]
pub mod hot_reload;

#[cfg(feature = "devtools")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevToolsLaunchMode {
    Disabled,
    AgentOnly,
    OpenUi,
}

#[cfg(feature = "devtools")]
pub fn devtools_launch_mode_from(
    args: impl IntoIterator<Item = impl AsRef<std::ffi::OsStr>>,
    environment_enabled: bool,
) -> DevToolsLaunchMode {
    if args.into_iter().any(|argument| {
        matches!(
            argument.as_ref().to_str(),
            Some("--devtools" | "--incular-devtools")
        )
    }) {
        DevToolsLaunchMode::OpenUi
    } else if environment_enabled {
        DevToolsLaunchMode::AgentOnly
    } else {
        DevToolsLaunchMode::Disabled
    }
}

#[cfg(feature = "devtools")]
fn devtools_launch_mode() -> DevToolsLaunchMode {
    devtools_launch_mode_from(
        std::env::args_os(),
        std::env::var_os("INCULAR_DEVTOOLS").is_some(),
    )
}

#[cfg(feature = "devtools")]
pub fn devtools_ui_candidates(current_exe: Option<PathBuf>) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    let ui_binary = if cfg!(windows) {
        "incular-devtools.exe"
    } else {
        "incular-devtools"
    };
    if let Some(explicit) = std::env::var_os("INCULAR_DEVTOOLS_UI") {
        candidates.push(PathBuf::from(explicit));
    }
    if let Some(executable) = current_exe
        && let Some(directory) = executable.parent()
    {
        candidates.push(directory.join(ui_binary));
        // Cargo examples live under target/{profile}/examples while the
        // DevTools binary lives one directory above them.
        if directory.file_name().and_then(|name| name.to_str()) == Some("examples")
            && let Some(profile_directory) = directory.parent()
        {
            candidates.push(profile_directory.join(ui_binary));
        }
    }
    candidates
}

#[cfg(feature = "devtools")]
fn launch_devtools_ui() {
    let pid = std::process::id().to_string();
    let candidates = devtools_ui_candidates(std::env::current_exe().ok());
    for candidate in &candidates {
        if !candidate.is_file() {
            continue;
        }
        match Command::new(candidate)
            .arg("--target-pid")
            .arg(&pid)
            .stdin(std::process::Stdio::null())
            .spawn()
        {
            Ok(_) => return,
            Err(error) => incular_core::console_error!(
                "Incular DevTools: could not launch {}: {error}",
                candidate.display()
            ),
        }
    }
    let ui_command = if cfg!(windows) {
        "incular-devtools.exe"
    } else {
        "incular-devtools"
    };
    match Command::new(ui_command)
        .arg("--target-pid")
        .arg(pid)
        .stdin(std::process::Stdio::null())
        .spawn()
    {
        Ok(_) => {}
        Err(error) => incular_core::console_error!(
            "Incular DevTools: --devtools started the target agent, but the UI binary was not found ({error}). Build it with `cargo build -p incular-devtools-ui` or set INCULAR_DEVTOOLS_UI."
        ),
    }
}

pub fn run_application(application: Application) -> Result<(), RunError> {
    run_application_with_services(application, DefaultDesktopPlatformServices)
}

/// Runs an application with optional OS-specific desktop geometry services.
/// The shared shell remains Winit-owned; facade crates use this seam only for
/// data Winit does not expose portably, such as a taskbar/dock-adjusted work
/// area.
pub fn run_application_with_services(
    mut application: Application,
    platform_services: impl DesktopPlatformServices + 'static,
) -> Result<(), RunError> {
    application.set_platform_capabilities(desktop_platform_capabilities());
    let launch_activation = ApplicationActivation::Launch(application.launch_activation());
    let single_instance = if let Some(policy) = application.single_instance_policy() {
        match acquire_single_instance(policy, launch_activation.clone())
            .map_err(RunError::SingleInstance)?
        {
            SingleInstanceRole::Primary(primary) => Some(primary),
            SingleInstanceRole::Secondary => None,
            SingleInstanceRole::SecondaryForwarded => return Ok(()),
        }
    } else if let Some(links) = application.declared_links() {
        match single_instance::acquire_for_links(links, &launch_activation) {
            SingleInstanceRole::Primary(primary) => Some(primary),
            SingleInstanceRole::Secondary => None,
            SingleInstanceRole::SecondaryForwarded => return Ok(()),
        }
    } else {
        None
    };
    // Launch is an application activation, not a window event. Publish it
    // before Winit creates the first native surface so pre-run subscribers can
    // observe it and later subscribers can drain it from the activation buffer.
    application.handle_application_activation(launch_activation);
    let platform_menu_delegate = platform_services.platform_menu_delegate();
    // Loading Vulkan and OpenGL drivers takes about as long as connecting to
    // the display server and opening the window, and needs neither.
    #[cfg(target_os = "linux")]
    let gpu_preload =
        (!application.active_window_ids().is_empty()).then(incular_wgpu::GpuPreload::start);
    let mut event_loop_builder = EventLoop::<RuntimeWakeEvent>::with_user_event();
    // Windows and Linux run an event loop on whichever thread creates it.
    // Winit refuses anything but the main thread by default, which rules out
    // driving an application from a test thread. macOS truly requires the
    // main thread, so it keeps Winit's check.
    #[cfg(target_os = "windows")]
    {
        use winit::platform::windows::EventLoopBuilderExtWindows;
        event_loop_builder.with_any_thread(true);
        if let Some(hook) = platform_services.windows_message_hook() {
            event_loop_builder.with_msg_hook(hook);
        }
    }
    #[cfg(any(
        target_os = "linux",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd"
    ))]
    {
        winit::platform::x11::EventLoopBuilderExtX11::with_any_thread(
            &mut event_loop_builder,
            true,
        );
        winit::platform::wayland::EventLoopBuilderExtWayland::with_any_thread(
            &mut event_loop_builder,
            true,
        );
    }
    let event_loop = event_loop_builder.build().map_err(RunError::EventLoop)?;
    let proxy = event_loop.create_proxy();
    let pen_proxy = proxy.clone();
    platform_services.start_native_pen_input(Arc::new(move |window, event| {
        let _ = pen_proxy.send_event(RuntimeWakeEvent::NativePen(Box::new((window, event))));
    }));
    let window_system = event_loop_window_system(&event_loop);
    let global_shortcuts = DesktopGlobalShortcuts::new(window_system);
    let mut capabilities = refine_window_capabilities(
        desktop_platform_capabilities(),
        window_system,
        &platform_services,
    );
    capabilities.application_services.global_shortcuts = global_shortcuts.support();
    platform_services
        .application_shell()
        .refine_application_shell_capabilities(window_system, &mut capabilities);
    application.set_platform_capabilities(capabilities);
    let wake = Arc::new(DesktopWake(proxy.clone()));
    let environment_proxy = proxy.clone();
    let environment_wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let _ = environment_proxy.send_event(RuntimeWakeEvent::SystemEnvironmentChanged);
    });
    #[cfg(not(target_arch = "wasm32"))]
    platform_services
        .start_system_environment_watch(&|| application.tokio_handle(), environment_wake);
    #[cfg(target_arch = "wasm32")]
    platform_services.start_system_environment_watch(environment_wake);
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Work for an event loop that has ended is dropped, which its callers
        // see as a stopped application.
        let work_proxy = proxy.clone();
        incular_platform::device::install_ui_thread(move |work| {
            let _ = work_proxy.send_event(RuntimeWakeEvent::UiWork(work));
        });
        crate::device_files::install(proxy.clone());
        let quit_proxy = proxy.clone();
        incular_platform::device::install_quit(move || {
            let _ = quit_proxy.send_event(RuntimeWakeEvent::Quit);
        });
    }
    #[cfg(target_arch = "wasm32")]
    {
        let work_wake = wake.clone();
        incular_platform::device::install_ui_thread(move |work| {
            work();
            // The work runs at once, outside the event loop, which has to draw
            // what it changed.
            work_wake.wake();
        });
    }
    application.install_background_work();
    platform_services.install_media_player(application.dispatcher());
    platform_services.install_permissions();
    platform_services.install_clipboard();
    platform_services.install_links(application.declared_links());
    platform_services.install_screen();
    platform_services.install_haptics();
    platform_services.install_share();
    platform_services.install_network();
    platform_services.install_icon_services(&application);
    platform_services.install_notifications(application.declared_app());
    platform_services.install_background(application.declared_id());
    let notification_proxy = proxy.clone();
    incular_platform::notifications::install_opener(move |link| {
        let opened = RuntimeWakeEvent::NotificationOpened(link.map(Box::new));
        let _ = notification_proxy.send_event(opened);
    });
    let activation_proxy = proxy.clone();
    platform_services.start_application_activation_watch(Arc::new(move |activation| {
        let _ = activation_proxy.send_event(RuntimeWakeEvent::ApplicationActivation(activation));
    }));
    if let Some(primary) = single_instance.as_ref() {
        let instance_proxy = proxy.clone();
        primary.set_wake(Arc::new(move || {
            let _ = instance_proxy.send_event(RuntimeWakeEvent::SingleInstanceActivation);
        }));
    }
    let shortcut_proxy = proxy.clone();
    let global_shortcut_event_sink =
        crate::global_shortcuts::install_event_sink(Arc::new(move |event| {
            let _ = shortcut_proxy.send_event(RuntimeWakeEvent::GlobalShortcut(event));
        }));
    let shell_proxy = proxy.clone();
    platform_services
        .application_shell()
        .start_application_shell_watch(Arc::new(move |event| {
            let _ = shell_proxy.send_event(RuntimeWakeEvent::ApplicationShell(event));
        }));
    #[cfg(feature = "devtools")]
    let devtools_mode = devtools_launch_mode();
    #[cfg(feature = "devtools")]
    let devtools_agent = if devtools_mode != DevToolsLaunchMode::Disabled {
        let config = incular_devtools::session::SessionConfig {
            app_name: std::env::current_exe()
                .ok()
                .and_then(|path| path.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_else(|| "incular-app".into()),
        };
        let devtools_proxy = proxy.clone();
        let log_proxy = proxy.clone();
        incular_runtime::set_log_wake(Arc::new(move || {
            let _ = log_proxy.send_event(RuntimeWakeEvent::DevTools);
        }));
        match incular_devtools::spawn(
            config,
            application.tokio_handle(),
            Arc::new(move || {
                let _ = devtools_proxy.send_event(RuntimeWakeEvent::DevTools);
            }),
        ) {
            Ok(agent) => Some(agent),
            Err(error) => {
                incular_core::console_error!("Incular DevTools: agent unavailable: {error}");
                None
            }
        }
    } else {
        None
    };
    #[cfg(feature = "devtools")]
    if devtools_agent.is_some() && devtools_mode == DevToolsLaunchMode::OpenUi {
        launch_devtools_ui();
    }
    // Patched code is only resolved in builds with debug assertions, so a
    // release build has nothing to listen for.
    #[cfg(feature = "hot-reload")]
    if cfg!(debug_assertions)
        && let Some(server) = hot_reload::DevServer::from_environment()
    {
        let patch_proxy = proxy.clone();
        // Resolve the reference address on the main thread before any patch
        // library is loaded.
        hot_reload::connect(server, incular_runtime::aslr_reference(), move |patch| {
            let _ = patch_proxy.send_event(RuntimeWakeEvent::HotPatch(patch));
        });
    }
    let mut app = DesktopHost {
        first_windows: None,
        suspended: false,
        opened_window: false,
        failed_window: false,
        application,
        windows: HashMap::new(),
        native_ids: HashMap::new(),
        announcements: Rc::default(),
        window_id_scratch: Vec::new(),
        transient_windows: HashMap::new(),
        transient_native_ids: HashMap::new(),
        transient_native_rejections: HashMap::new(),
        ready_transient_partitions: HashSet::new(),
        #[cfg(not(target_arch = "wasm32"))]
        compositor: {
            let proxy = proxy.clone();
            incular_host::Compositor::from_env_coalesced(move || {
                let _ = proxy.send_event(RuntimeWakeEvent::CompositorFrame);
            })
        },
        shared_gpu: None,
        #[cfg(target_os = "linux")]
        gpu_preload,
        gpu_recovery: gpu_recovery::GpuRecovery::default(),
        shared_image_maintenance: SharedImageMaintenance::new(),
        frame_timestamp: Instant::now(),
        event_proxy: proxy,
        displays: DesktopDisplayRegistry::default(),
        displays_read: None,
        pointer_devices: PointerDeviceRegistry::default(),
        mouse_look: mouse_look::MouseLook::default(),
        platform_services: Box::new(platform_services),
        platform_menu_delegate,
        window_system: Some(window_system),
        global_shortcuts: Some(global_shortcuts),
        single_instance,
        _global_shortcut_event_sink: global_shortcut_event_sink,
        pending_native_destructions: HashSet::new(),
        #[cfg(feature = "devtools")]
        devtools_state: crate::devtools_runner::DevToolsState::new(devtools_agent),
    };
    app.application.set_wake_handler(wake);
    #[cfg(not(target_arch = "wasm32"))]
    return event_loop.run_app(&mut app).map_err(RunError::EventLoop);
    // The page owns the event loop. Spawning returns immediately and the
    // host lives on in browser callbacks after this function returns.
    #[cfg(target_arch = "wasm32")]
    {
        use winit::platform::web::EventLoopExtWebSys as _;
        event_loop.spawn_app(app);
        Ok(())
    }
}
/// Winit 0.30 adapter for an [`Application`] with many retained roots. Native
/// IDs stay in these two maps and are never exposed through Incular APIs.
struct DesktopHost {
    suspended: bool,
    /// Whether any window could be shown, and whether one could not. An
    /// application that only failed has not run as it should.
    opened_window: bool,
    failed_window: bool,
    /// Whether windows were visible and focused when first looked at.
    first_windows: Option<(bool, bool)>,
    application: Application,
    windows: HashMap<NativeWindowId, NativeWindowState>,
    native_ids: HashMap<IncularWindowId, NativeWindowId>,
    announcements: Rc<RefCell<Vec<(NativeWindowId, SemanticsAnnouncement)>>>,
    // An owned snapshot keeps registry borrows out of native callbacks.
    window_id_scratch: Vec<IncularWindowId>,
    transient_windows: HashMap<NativeWindowId, NativeTransientState>,
    transient_native_ids: HashMap<TransientHostKey, NativeWindowId>,
    transient_native_rejections: HashMap<TransientHostKey, TransientNativeRejection>,
    /// Scratch set of transient partitions rendered this frame. Reused across
    /// frames so the per-frame path does not allocate.
    ready_transient_partitions: HashSet<incular_rendering::SurfacePartitionId>,
    /// Presents every window off this thread; `None` presents inline
    /// (browsers, or `INCULAR_COMPOSITOR_THREAD=0`).
    #[cfg(not(target_arch = "wasm32"))]
    compositor: Option<incular_host::Compositor>,
    shared_gpu: Option<SharedGpuContext>,
    /// The drivers the first window starts the GPU with.
    #[cfg(target_os = "linux")]
    gpu_preload: Option<incular_wgpu::GpuPreload>,
    gpu_recovery: gpu_recovery::GpuRecovery,
    /// Revision gate for shared image-texture reclamation. Compared against
    /// the device-owned eviction revision once per event-loop pass; only an
    /// advanced revision visits any renderer, so idle passes cost one
    /// integer comparison.
    shared_image_maintenance: SharedImageMaintenance,
    frame_timestamp: Instant,
    event_proxy: winit::event_loop::EventLoopProxy<RuntimeWakeEvent>,
    displays: DesktopDisplayRegistry,
    /// When the displays were last read from the system.
    displays_read: Option<Instant>,
    pointer_devices: PointerDeviceRegistry,
    mouse_look: mouse_look::MouseLook,
    platform_services: Box<dyn DesktopPlatformServices>,
    platform_menu_delegate: Rc<dyn PlatformMenuDelegate>,
    window_system: Option<NativeWindowSystem>,
    global_shortcuts: Option<DesktopGlobalShortcuts>,
    single_instance: Option<SingleInstancePrimary>,
    _global_shortcut_event_sink: GlobalShortcutEventSinkGuard,
    /// Native windows whose platform service requires a post-drop
    /// `WindowEvent::Destroyed` acknowledgement. Empty on synchronous-drop
    /// backends. Keeping this portable leaves the lifecycle quirk in the OS
    /// service rather than scattering target conditionals through the shell.
    pending_native_destructions: HashSet<NativeWindowId>,
    /// Debug overlays, Select Widget mode, and the DevTools agent pump.
    #[cfg(feature = "devtools")]
    devtools_state: crate::devtools_runner::DevToolsState,
}

/// Focuses the window. Flutter's `activate` restores it first.
fn bring_to_front(window: &Window) {
    if window.is_minimized().unwrap_or(false) {
        window.set_minimized(false);
    }
    window.focus_window();
}

impl DesktopHost {
    /// Wraps a new window renderer, presenting on the compositor thread
    /// when there is one.
    fn host_surface(
        &self,
        id: IncularWindowId,
        renderer: incular_wgpu::WgpuRenderer,
        metrics: WindowMetrics,
    ) -> incular_host::HostSurface {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(compositor) = &self.compositor {
            return incular_host::HostSurface::threaded(id, renderer, metrics, compositor);
        }
        incular_host::HostSurface::new(id, renderer, metrics)
    }

    /// Drain through `None` to rearm the shared compositor wake, even
    /// when a completion belongs to a closed window.
    #[cfg(not(target_arch = "wasm32"))]
    fn settle_compositor_frames(&mut self) {
        while let Some(completion) = self
            .compositor
            .as_mut()
            .and_then(incular_host::Compositor::take_completion)
        {
            self.settle_completion(completion);
        }
    }

    /// Return true only when the frame actually reached this window's current surface.
    #[cfg(not(target_arch = "wasm32"))]
    fn settle_completion(&mut self, completion: incular_host::Completion) -> bool {
        let id = completion.window();
        // A closed window, or one with a replacement GPU, has nothing to settle.
        let Some(state) = self
            .native_ids
            .get(&id)
            .and_then(|native_id| self.windows.get_mut(native_id))
        else {
            return false;
        };
        if !state.surface.awaits(&completion) {
            return false;
        }
        let outcome = presentation::settle_compositor_frame(
            &mut self.application,
            state,
            completion,
            #[cfg(feature = "devtools")]
            &mut self.devtools_state,
        );
        self.reveal_window(id, false);
        self.request_frame_if_needed(id);
        outcome == presentation::Presentation::Presented
    }

    fn publish_outdated_states(&mut self) {
        while let Some(id) = self
            .windows
            .values_mut()
            .find_map(|state| std::mem::take(&mut state.state_outdated).then(|| state.surface.id()))
        {
            self.publish_window_state(id);
        }
    }

    /// Shows windows whose first frame is ready or took too long.
    fn show_waiting_windows(&mut self) {
        let now = Instant::now();
        let waiting: Vec<_> = self
            .windows
            .values()
            .filter_map(|state| Some((state.surface.id(), state.reveal_deadline? <= now)))
            .collect();
        for (id, waited_long_enough) in waiting {
            self.reveal_window(id, waited_long_enough);
        }
    }

    fn transient_context(&mut self) -> crate::transients::TransientContext<'_> {
        crate::transients::TransientContext {
            application: &mut self.application,
            event_proxy: &self.event_proxy,
            windows: &mut self.windows,
            native_ids: &self.native_ids,
            transient_windows: &mut self.transient_windows,
            transient_native_ids: &mut self.transient_native_ids,
            transient_native_rejections: &mut self.transient_native_rejections,
            shared_gpu: &self.shared_gpu,
            pointer_devices: &mut self.pointer_devices,
            platform_services: self.platform_services.as_ref(),
            window_system: self.window_system,
            pending_native_destructions: &mut self.pending_native_destructions,
        }
    }

    fn publish_window_environment(&mut self, id: NativeWindowId) {
        host_environment::publish(&mut self.application, &self.windows, id);
    }

    fn refresh_system_environment(&mut self, force: bool) {
        if !force && !self.platform_services.take_system_environment_change() {
            return;
        }
        let preferences = self.platform_services.system_environment_preferences();
        let changed = self
            .windows
            .iter_mut()
            .filter_map(|(native_id, state)| {
                state
                    .environment
                    .replace_preferences(preferences.clone())
                    .then_some(*native_id)
            })
            .collect::<Vec<_>>();
        for native_id in changed {
            self.publish_window_environment(native_id);
        }
    }

    /// Releases the GPU caches of windows minimized or covered for a while,
    /// and the shared ones once no window or popup can be seen. Returns when
    /// to look again. A window that the application itself hides may still be
    /// drawn, so it keeps its caches.
    fn trim_hidden_windows(
        &mut self,
        now: incular_core::time::Instant,
    ) -> Option<incular_core::time::Instant> {
        use incular_host::HiddenTrimStep;
        let mut wake: Option<incular_core::time::Instant> = None;
        let mut due = false;
        for state in self.windows.values_mut() {
            match state
                .hidden_trim
                .poll(state.environment.is_out_of_sight(), now)
            {
                HiddenTrimStep::Wait(at) => wake = Some(wake.map_or(at, |wake| wake.min(at))),
                // A frame still on its way settles on a later turn.
                HiddenTrimStep::Due => due |= state.surface.idle_renderer().is_some(),
                HiddenTrimStep::Visible | HiddenTrimStep::Trimmed => {}
            }
        }
        if due && let Some(shared) = &self.shared_gpu {
            // Windows trimmed earlier come along: the shared caches only go
            // when every renderer of the device is here.
            let (mut trims, mut renderers): (Vec<_>, Vec<_>) = self
                .windows
                .values_mut()
                .filter_map(|state| {
                    let step = state
                        .hidden_trim
                        .poll(state.environment.is_out_of_sight(), now);
                    if !matches!(step, HiddenTrimStep::Due | HiddenTrimStep::Trimmed) {
                        return None;
                    }
                    Some((&mut state.hidden_trim, state.surface.idle_renderer()?))
                })
                .unzip();
            shared.trim_hidden(renderers.iter_mut().map(|renderer| &mut **renderer));
            for trim in &mut trims {
                trim.note_trimmed();
            }
        }
        wake
    }

    fn drain_application_lifecycle(&mut self) {
        for lifecycle in self.platform_services.take_application_lifecycle_events() {
            self.application.handle_application_lifecycle(lifecycle);
        }
    }

    /// Reports whether the application is in use, once per turn of the event
    /// loop: moving the focus between two of its windows is not leaving it.
    fn update_app_lifecycle(&mut self) {
        let ask = !self.application.app_lifecycle().exit_observers().is_empty();
        if self.platform_services.take_exit_request(ask) {
            self.application.request_exit();
        }
        let occlusion_hides = self.window_system == Some(NativeWindowSystem::AppKit);
        let (mut visible, mut focused, mut shown) = (false, false, false);
        for state in self.windows.values() {
            let environment = &state.environment;
            visible |= state.presentation_visible
                && !environment.is_minimized()
                && !(occlusion_hides && environment.is_occluded());
            focused |= environment.is_focused();
            shown |= state.presentation_visible && state.reveal_deadline.is_none();
        }
        if self.application.app_lifecycle().state().is_none() {
            // An application that has shown nothing yet has not been left.
            if !shown {
                return;
            }
            // Flutter's Linux host reports changes only. A window manager
            // that never focuses windows must not make one look left.
            if matches!(
                self.window_system,
                Some(NativeWindowSystem::X11 | NativeWindowSystem::Wayland)
            ) && *self.first_windows.get_or_insert((visible, focused)) == (visible, focused)
            {
                return;
            }
        }
        if let Some(state) = self.platform_services.app_lifecycle_state(visible, focused) {
            self.application.handle_app_lifecycle(state);
        }
    }

    fn drain_single_instance_activations(&mut self) {
        let Some(primary) = self.single_instance.as_ref() else {
            return;
        };
        let mut opened_link = false;
        for activation in primary.take_activations() {
            opened_link |= !activation.urls().is_empty();
            self.application.handle_application_activation(activation);
        }
        if opened_link {
            self.show_primary_window();
        }
    }

    /// The user clicked a link or a notification and expects this app now.
    fn show_primary_window(&self) {
        let primary = self.native_ids.get(&self.application.primary_window());
        let window = primary
            .and_then(|native_id| self.windows.get(native_id))
            .or_else(|| self.windows.values().next());
        if let Some(state) = window {
            bring_to_front(&state.window);
            // Wayland lets no app come forward by itself. The desktop marks the
            // window, so that the user finds it.
            if self.window_system == Some(NativeWindowSystem::Wayland) {
                state
                    .window
                    .request_user_attention(Some(winit::window::UserAttentionType::Informational));
            }
        }
    }

    fn process_pending_global_shortcuts(&mut self) {
        native_requests::drain_shortcuts(&mut self.application, self.global_shortcuts.as_mut());
    }
    fn process_pending_application_shell(&mut self) {
        native_requests::drain_shell(
            &mut self.application,
            self.platform_services.application_shell(),
            self.window_system,
            &self.native_ids,
            &self.windows,
        );
    }

    fn handle_global_shortcut_event(&mut self, event: NativeGlobalShortcutEvent) {
        let Some(id) = self
            .global_shortcuts
            .as_ref()
            .and_then(|shortcuts| shortcuts.stable_id(event.native_id))
        else {
            return;
        };
        self.application
            .handle_application_activation(ApplicationActivation::GlobalShortcutInvoked(id));
    }

    /// Those of the focused window, or of any if another app has the focus.
    #[cfg(not(target_arch = "wasm32"))]
    fn front_file_dialogs(&self) -> Option<incular_runtime::FileDialogService> {
        let focused = |id: &IncularWindowId| {
            self.native_ids
                .get(id)
                .and_then(|native| self.windows.get(native))
                .is_some_and(|state| state.environment.is_focused())
        };
        let ids = self.application.active_window_ids();
        let front = ids.iter().find(|id| focused(id)).or(ids.first())?;
        Some(self.application.window_handle(*front)?.file_dialogs())
    }

    fn start_pending_file_dialogs(&mut self) {
        let requests = self.application.take_native_file_dialog_requests();
        if requests.is_empty() {
            return;
        }
        let tokio = crate::file_dialogs::dialog_runtime(&self.application);
        for request in requests {
            let parent = self
                .native_ids
                .get(&request.window_id)
                .and_then(|native_id| self.windows.get(native_id))
                .map(|state| &state.window);
            if let Some(parent) = parent {
                crate::file_dialogs::start_native_file_dialog(
                    request,
                    parent,
                    tokio.clone(),
                    self.event_proxy.clone(),
                );
            } else {
                let _ = self.application.complete_file_dialog(
                    incular_runtime::NativeFileDialogCompletion {
                        request_id: request.request_id,
                        window_id: request.window_id,
                        result: Err(incular_platform::FileDialogError::ParentClosed),
                    },
                );
            }
        }
    }

    fn native_external_drag_position(&self, native_id: NativeWindowId) -> Option<Offset> {
        let system = self.window_system?;
        let state = self.windows.get(&native_id)?;
        self.platform_services
            .external_drag_position(system, &state.window)
            .map(|position| logical_cursor_position(position, state.surface.metrics()))
    }

    fn flush_external_file_drops(&mut self) {
        for state in self.windows.values_mut() {
            if let Some(event) = state.external_file_drag.take_drop() {
                let _ = self
                    .application
                    .handle_external_drag_event(state.surface.id(), event);
            }
        }
    }

    fn sync_platform_menus(&mut self) {
        self.application
            .active_window_ids_into(&mut self.window_id_scratch);
        for &id in &self.window_id_scratch {
            for binding in self.application.platform_menu_bindings(id) {
                let _ = binding.connect(self.platform_menu_delegate.clone());
            }
        }
    }

    /// Refreshes the displays when the backend reports a change, or when
    /// they were last read a while ago, in case it missed one.
    fn poll_displays(&mut self, target: &ActiveEventLoop) {
        const RECHECK: std::time::Duration = std::time::Duration::from_secs(2);
        let stale = self
            .displays_read
            .is_none_or(|read| self.frame_timestamp.saturating_duration_since(read) >= RECHECK);
        if self.platform_services.take_display_change() || stale {
            self.refresh_displays(target);
        }
    }

    fn refresh_displays(&mut self, target: &ActiveEventLoop) {
        let Some(system) = self.window_system else {
            return;
        };
        self.displays_read = Some(self.frame_timestamp);
        let monitors = target.available_monitors().collect::<Vec<_>>();
        let sync = self.displays.synchronize(
            &monitors,
            target.primary_monitor().as_ref(),
            system,
            self.platform_services.as_ref(),
        );
        if !sync.changed {
            return;
        }
        self.application
            .publish_displays(sync.snapshots, sync.primary);
        // Current-monitor association and the available work area can both
        // change without a movement event for the window.
        let ids = self.application.active_window_ids();
        for id in ids {
            self.publish_window_state(id);
            self.reposition_native_auxiliary(id);
        }
    }

    fn apply_window_commands(&mut self, target: &ActiveEventLoop) {
        // Simulation requests arrive through the same event-loop wake as
        // runtime work. They are serviced before native operations so a
        // simulated callback can enqueue a title/visibility/redraw command in
        // this same turn.
        self.application.process_simulation_requests();
        for command in self.application.take_native_window_commands() {
            match command {
                NativeWindowCommand::Create { window_id, options } => {
                    self.create_window(target, window_id, options);
                }
                NativeWindowCommand::Operate(command) => self.operate_window(command),
            }
        }
        if self.application.should_exit() {
            if !self.pending_native_destructions.is_empty() {
                return;
            }
            target.exit();
        }
    }

    fn track_native_window_drop(&mut self, native_id: NativeWindowId) {
        let Some(system) = self.window_system else {
            return;
        };
        if self
            .platform_services
            .wait_for_destroyed_event_after_window_drop(system)
        {
            self.pending_native_destructions.insert(native_id);
        }
    }

    /// Gives up a window that the system or the graphics driver refused.
    fn fail_window(&mut self, id: IncularWindowId) {
        self.failed_window = true;
        let _ = self.application.close_window(id);
    }

    fn create_window(
        &mut self,
        target: &ActiveEventLoop,
        id: IncularWindowId,
        options: WindowOptions,
    ) {
        if self.native_ids.contains_key(&id) || !self.application.contains_window(id) {
            return;
        }
        // The runtime refuses these once it knows the window system, which it
        // does not while the application starts.
        if options.kind.needs_parent()
            && matches!(
                self.window_system,
                Some(NativeWindowSystem::Wayland | NativeWindowSystem::Web)
            )
        {
            let _ = self
                .application
                .record_platform_operation_error(id, PlatformOperationError::unsupported());
            self.fail_window(id);
            return;
        }
        let attributes = match window_attributes(&options, &self.displays) {
            Ok(attributes) => {
                let attributes = self
                    .platform_services
                    .configure_window_attributes(attributes.with_visible(false));
                match self.window_system {
                    Some(system) if options.kind != WindowKind::Regular => {
                        self.platform_services.configure_owned_attributes(
                            system,
                            self.native_parent(id)
                                .and_then(|parent| self.windows.get(&parent))
                                .map(|parent| &*parent.window),
                            options.kind,
                            attributes,
                        )
                    }
                    _ => attributes,
                }
            }
            Err(error) => {
                let _ = self.application.record_platform_operation_error(id, error);
                self.fail_window(id);
                return;
            }
        };
        let window = match target.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                incular_core::FlutterError::report_unhandled(
                    "incular-desktop",
                    format!("Incular window error: {error}"),
                );
                #[cfg(target_arch = "wasm32")]
                self.platform_services.window_failed();
                self.fail_window(id);
                return;
            }
        };
        debug_assert_eq!(self.window_system, Some(native_window_system(&window)));
        // Position an opted-in side view while its native surface is hidden.
        let _ = self.place_native_auxiliary(id, &window);
        let metrics = WindowMetrics::new(
            PhysicalSize::new(window.inner_size().width, window.inner_size().height),
            window.scale_factor(),
        );
        let pending = PendingWindow {
            id,
            options,
            window,
            metrics,
        };
        if self.gpu_recovery.is_pending() {
            self.gpu_recovery.defer_window(pending);
        } else {
            self.start_renderer(target, pending);
        }
    }

    /// Makes a renderer for `pending`. A browser takes a while for it.
    fn start_renderer(&mut self, target: &ActiveEventLoop, pending: PendingWindow) {
        let surface_target = incular_wgpu::WindowSurfaceTarget::new(pending.window.clone());
        let shared = self.shared_gpu.clone();
        #[cfg(target_os = "linux")]
        let shared = match self.gpu_preload.take() {
            // After an error, starting over below reports it or recovers.
            Some(preload) if shared.is_none() => {
                pollster::block_on(incular_wgpu::SharedGpuContext::new_preloaded(
                    preload,
                    surface_target.clone(),
                    pending.options.transparency_mode,
                ))
                .ok()
            }
            _ => shared,
        };
        let create = incular_host::create_renderer(
            shared,
            surface_target,
            pending.metrics.physical_size,
            pending.options.transparency_mode,
            pending.options.background_color,
        );
        #[cfg(not(target_arch = "wasm32"))]
        {
            let renderer = pollster::block_on(create);
            self.finish_window(target, pending, renderer);
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = target;
            let proxy = self.event_proxy.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let renderer = create.await;
                let _ = proxy.send_event(RuntimeWakeEvent::WindowRendererReady(Box::new((
                    pending, renderer,
                ))));
            });
        }
    }

    /// Completes a native window once its renderer exists. A window closed
    /// while a browser renderer was initializing is released here instead.
    fn finish_window(
        &mut self,
        target: &ActiveEventLoop,
        pending: PendingWindow,
        renderer: NewRenderer,
    ) {
        let Some((pending, renderer)) = self.take_renderer(target, pending, renderer) else {
            return;
        };
        let PendingWindow {
            id,
            options,
            window,
            metrics,
        } = pending;
        if self.native_ids.contains_key(&id) || !self.application.contains_window(id) {
            self.track_native_window_drop(window.id());
            return;
        }
        let renderer = match renderer {
            Ok((renderer, shared)) => {
                // The first context that produced a renderer becomes the
                // application's shared device.
                if self.shared_gpu.is_none() {
                    self.share_gpu(shared);
                }
                renderer
            }
            Err(error) => {
                incular_core::FlutterError::report_unhandled(
                    "incular-desktop",
                    format!("Incular renderer initialization failed: {error}"),
                );
                #[cfg(target_arch = "wasm32")]
                self.platform_services.window_failed();
                self.track_native_window_drop(window.id());
                self.fail_window(id);
                return;
            }
        };
        let system = native_window_system(&window);
        self.refresh_displays(target);
        let mut accessibility = NativeAccessibilityState {
            adapter: AccessKitAdapter::with_event_loop_proxy(
                target,
                &window,
                self.event_proxy.clone(),
            ),
            projection: AccessKitProjection::new(),
            active: false,
            service: Default::default(),
        };
        accessibility.projection.note_adapter_created();
        // Semantics are collected only while an assistive technology listens
        // (AccessKit then requests the initial tree), as in Flutter.
        if !cfg!(feature = "devtools") {
            self.application.set_semantics_enabled(id, false);
        }
        let clipboard = self
            .platform_services
            .window_clipboard()
            .unwrap_or_else(|| {
                Box::new(DesktopClipboard::new()) as Box<dyn incular_platform::Clipboard>
            });
        let clipboard_capabilities = clipboard.capabilities();
        let mut capabilities = refine_window_capabilities(
            desktop_platform_capabilities(),
            system,
            self.platform_services.as_ref(),
        );
        let content_sensitivity = self.platform_services.content_sensitivity_backend(&window);
        capabilities.window.content_sensitivity = content_sensitivity.capability().into();
        let protection = content_protection::ContentProtection::new(content_sensitivity);
        capabilities.data_transfer.clipboard_text = clipboard_format_bidirectional_support(
            clipboard_capabilities,
            &incular_platform::TransferFormat::PlainText,
        );
        capabilities.data_transfer.clipboard_rich = if [
            incular_platform::TransferFormat::Html,
            incular_platform::TransferFormat::Files,
            incular_platform::TransferFormat::Rgba8Image,
        ]
        .iter()
        .all(|format| {
            clipboard_format_bidirectional_support(clipboard_capabilities, format)
                == CapabilitySupport::Supported
        }) {
            CapabilitySupport::Supported
        } else {
            CapabilitySupport::Unsupported
        };
        capabilities.data_transfer.clipboard_custom = CapabilitySupport::Unsupported;
        if let Some(support) = self.platform_services.register_native_pen_window(&window) {
            capabilities.advanced_input.stylus = support;
        }
        if let Some(support) = self.platform_services.install_native_trackpad(
            &window,
            native_trackpad_sink(&self.event_proxy, window.id(), id),
        ) {
            capabilities.advanced_input.trackpad_gestures = support;
        }
        let _ = self.application.set_window_capabilities(id, capabilities);
        if let Some(error) = unsupported_initial_window_policy(&options, &capabilities) {
            let _ = self.application.record_platform_operation_error(id, error);
        }
        self.application.set_window_clipboard(id, clipboard);
        #[cfg(all(feature = "spell-check", not(target_arch = "wasm32")))]
        {
            let services = &self.platform_services;
            let provider = self
                .application
                .with_window_runtime(id, |runtime| {
                    services.default_spell_check_provider(runtime.spawner())
                })
                .flatten();
            self.application
                .set_window_default_spell_check_provider(id, provider);
        }
        if let (Some(sound), Some(alert)) = (
            self.application.window_system_sound(id),
            self.platform_services.window_system_alert(&window),
        ) {
            platform_services::bind_desktop_system_alert(&sound, alert);
        }
        self.platform_services.install_keyboard_traversal(&window);
        if let Some(browser) = self.platform_services.window_browser_selection(&window) {
            self.application.set_window_browser_selection(id, browser);
        }
        self.application
            .handle_window_event(IncularWindowEvent::platform(
                id,
                PlatformEvent::Metrics(metrics),
            ));
        self.application
            .handle_window_event(IncularWindowEvent::lifecycle(
                id,
                if options.visible {
                    WindowLifecycle::Visible
                } else {
                    WindowLifecycle::Hidden
                },
            ));
        // The retained roots already exist before the native runner starts.
        // Bind their deferred menu bridges before registering this window so a
        // backend can attach the current application menu before first show.
        self.sync_platform_menus();
        if let Err(error) = self
            .platform_services
            .register_platform_menu_window(system, &window)
        {
            let _ = self.application.record_platform_operation_error(id, error);
        }
        let native_id = window.id();
        let announcements = Rc::downgrade(&self.announcements);
        self.application
            .set_window_semantics_event_handler(id, move |_, event| {
                if let SemanticsEvent::Announce(announcement) = event
                    && let Some(announcements) = announcements.upgrade()
                {
                    announcements.borrow_mut().push((native_id, announcement));
                }
            });
        let environment = DesktopEnvironmentProvider::new(
            &window,
            self.platform_services.system_environment_preferences(),
        );
        self.application
            .handle_window_event(IncularWindowEvent::platform(
                id,
                PlatformEvent::Environment(environment.snapshot(metrics)),
            ));
        // Flutter's Windows and Linux runners show the window once its
        // first frame is drawn, so it never appears empty. macOS shows it at
        // once, as Flutter's runner does; Wayland maps a window with its
        // first buffer anyway.
        // A window that belongs to another, or takes its content's size,
        // waits there too: only its first frame tells where it goes.
        let settles_first = options.kind != WindowKind::Regular
            || options.size_policy == incular_config::WindowSizePolicy::ShrinkWrap;
        let reveal_after_first_frame = options.visible
            && match system {
                NativeWindowSystem::Win32 | NativeWindowSystem::X11 => true,
                NativeWindowSystem::AppKit => settles_first,
                _ => false,
            };
        if !reveal_after_first_frame {
            window.set_visible(options.visible);
        }
        self.platform_services
            .window_created(&window, &options.title);
        let mut observed_state = observed_window_state(&window, &self.displays, system);
        if reveal_after_first_frame {
            observed_state.visible = Some(true);
        }
        let mut surface = self.host_surface(id, renderer, metrics);
        surface.set_refresh_rate_millihertz(
            window
                .current_monitor()
                .and_then(|m| m.refresh_rate_millihertz()),
        );
        self.platform_services
            .align_resizes(&window, surface.present_gate());
        self.opened_window = true;
        self.native_ids.insert(id, native_id);
        let frame_rate = if options.frame_rate.supported(false) {
            options.frame_rate
        } else {
            let _ = self.application.record_platform_operation_error(
                id,
                PlatformOperationError::with_context(
                    incular_platform::PlatformOperationErrorKind::Unsupported,
                    "this host cannot request an exact display frame rate",
                ),
            );
            incular_platform::FrameRatePreference::Automatic
        };
        self.windows.insert(
            native_id,
            NativeWindowState {
                last_frame_error: None,
                presentation_visible: options.visible,
                transparency_mode: options.transparency_mode,
                background_color: options.background_color,
                transient_bounds_published: false,
                scene_beside_popups: incular_rendering::DisplayList::default(),
                surface,
                hidden_trim: incular_host::HiddenTrim::default(),
                frame_pacer: incular_host::FramePacer::new(frame_rate),
                window,
                input: WindowInputState::default(),
                native_cursor: NativeCursorCoordinator::default(),
                environment,
                external_file_drag: ExternalFileDragState::default(),
                accessibility,
                protection,
                #[cfg(feature = "devtools")]
                pending_frames: std::collections::VecDeque::new(),
                reveal_deadline: reveal_after_first_frame
                    .then(|| Instant::now() + FIRST_FRAME_REVEAL_TIMEOUT),
                first_frame_ready: false,
                state_outdated: false,
                ownership: owned_windows::Ownership::default(),
            },
        );
        if let Err(error) = self.attach_to_parent(id) {
            let _ = self.application.record_platform_operation_error(id, error);
        }
        if self.application.is_window_blocked(id)
            && let Some(window) = self.native_window(id)
        {
            self.platform_services.set_window_enabled(window, false);
        }
        self.process_pending_global_shortcuts();
        self.process_pending_application_shell();
        self.application
            .handle_window_event(IncularWindowEvent::state_changed(id, observed_state));
        // A browser renderer arrives on a later page task, and `Resized`
        // events delivered meanwhile found no registered window. Apply the
        // window's current size through the ordinary resize path.
        if let Some(state) = self.windows.get(&native_id) {
            let size = state.window.inner_size();
            let scale_factor = state.window.scale_factor();
            self.resize_window(id, PhysicalSize::new(size.width, size.height), scale_factor);
        }
        self.request_frame_if_needed(id);
    }

    fn operate_window(&mut self, command: WindowCommand) {
        let window_id = command.window_id;
        let request_id = command.request_id;
        if matches!(command.operation, WindowOperation::RequestRedraw) {
            self.reposition_native_auxiliary(window_id);
        }
        let Some(native_id) = self.native_ids.get(&command.window_id).copied() else {
            if let Some(request_id) = request_id {
                let error = if self.application.contains_window(window_id) {
                    PlatformOperationError::unavailable()
                } else {
                    PlatformOperationError::stale_resource()
                };
                let _ = self
                    .application
                    .complete_native_operation(NativeOperationCompletion::new(
                        window_id,
                        request_id,
                        Err(error),
                    ));
            }
            return;
        };
        if let WindowOperation::SetCursorGrab(mode) = command.operation {
            self.operate_cursor_grab(native_id, window_id, request_id, mode);
            return;
        }
        if matches!(
            command.operation,
            WindowOperation::Close
                | WindowOperation::SetVisible(false)
                | WindowOperation::SetMinimized(true)
                | WindowOperation::SetEnabled(false)
        ) {
            self.cancel_mouse_look(native_id);
        }
        if matches!(command.operation, WindowOperation::Close) {
            #[cfg(feature = "devtools")]
            self.devtools_state
                .abandon_window_inspection(command.window_id);
            let external_position = self.native_external_drag_position(native_id).or_else(|| {
                self.windows
                    .get(&native_id)
                    .and_then(|state| state.external_file_drag.current_position())
            });
            let external_cancel = external_position.and_then(|position| {
                self.windows
                    .get_mut(&native_id)
                    .and_then(|state| state.external_file_drag.cancel(position))
            });
            if let Some(event) = external_cancel {
                let _ = self
                    .application
                    .handle_external_drag_event(command.window_id, event);
            }
            self.transient_context()
                .destroy_transient_hosts_for_owner(command.window_id);
            self.detach_from_parent(command.window_id);
            self.native_ids.remove(&command.window_id);
            if let Some(mut state) = self.windows.remove(&native_id) {
                if let Some(system) = self.window_system {
                    self.platform_services
                        .unregister_platform_menu_window(system, &state.window);
                }
                self.platform_services
                    .unregister_native_pen_window(&state.window);
                self.platform_services
                    .uninstall_native_trackpad(&state.window);
                self.platform_services.window_destroyed(&state.window);
                self.track_native_window_drop(native_id);
                state.accessibility.projection.note_adapter_destroyed();
            }
            return;
        }
        let publishes_state = matches!(
            command.operation,
            WindowOperation::SetVisible(_)
                | WindowOperation::SetOuterPosition(_)
                | WindowOperation::SetMinimized(_)
                | WindowOperation::SetMaximized(_)
                | WindowOperation::SetFullscreen(_)
                | WindowOperation::SetResizable(_)
                | WindowOperation::SetDecorations(_)
                | WindowOperation::SetParent(_)
        );
        let mut synchronous_resize = None;
        let mut operation_result = Ok(());
        // What involves the window's parent, once its own state is free.
        let mut relation = None;
        {
            let Some(state) = self.windows.get_mut(&native_id) else {
                if let Some(request_id) = request_id {
                    let _ =
                        self.application
                            .complete_native_operation(NativeOperationCompletion::new(
                                window_id,
                                request_id,
                                Err(PlatformOperationError::unavailable()),
                            ));
                }
                return;
            };
            let capabilities = self
                .application
                .window_capabilities(window_id)
                .unwrap_or_default();
            if operation_support(&capabilities, &command.operation)
                == CapabilitySupport::Unsupported
            {
                operation_result = Err(PlatformOperationError::unsupported());
            } else {
                match command.operation {
                    WindowOperation::SetTitle(title) => {
                        state.window.set_title(&title);
                        self.platform_services
                            .window_title_changed(&state.window, &title);
                    }
                    WindowOperation::SetVisible(visible) => {
                        // An explicit request overrides a pending reveal.
                        state.reveal_deadline = None;
                        state.presentation_visible = visible;
                        state.surface.suspend_animations(true);
                        relation = Some(RelationChange::Visible(visible));
                    }
                    WindowOperation::SetLogicalSize(size) => {
                        synchronous_resize = state
                            .window
                            .request_inner_size(winit::dpi::LogicalSize::new(
                                size.width,
                                size.height,
                            ))
                            .map(|physical| {
                                (
                                    PhysicalSize::new(physical.width, physical.height),
                                    state.window.scale_factor(),
                                )
                            });
                    }
                    WindowOperation::SetOuterPosition(position) => {
                        state
                            .window
                            .set_outer_position(PhysicalPosition::new(position.x, position.y));
                    }
                    WindowOperation::BeginMoveDrag => {
                        operation_result = state.window.drag_window().map_err(map_external_error);
                    }
                    WindowOperation::BeginResizeDrag(direction) => {
                        operation_result = state
                            .window
                            .drag_resize_window(native_resize_direction(direction))
                            .map_err(map_external_error);
                    }
                    WindowOperation::SetMinimized(minimized) => {
                        if minimized {
                            state.surface.suspend_animations(true);
                        }
                        state.window.set_minimized(minimized);
                    }
                    WindowOperation::SetMaximized(maximized) => {
                        state.window.set_maximized(maximized);
                    }
                    WindowOperation::SetFullscreen(fullscreen) => {
                        state.window.set_fullscreen(
                            fullscreen.map(|target| native_fullscreen(target, &self.displays)),
                        );
                    }
                    WindowOperation::SetResizable(resizable) => {
                        state.window.set_resizable(resizable);
                    }
                    WindowOperation::SetDecorations(decorations) => {
                        state.window.set_decorations(decorations);
                        relation = Some(RelationChange::Decorations);
                    }
                    WindowOperation::SetLogicalSizeLimits(limits) => {
                        state
                            .window
                            .set_min_inner_size(limits.minimum().map(|size| {
                                winit::dpi::LogicalSize::new(
                                    f64::from(size.width),
                                    f64::from(size.height),
                                )
                            }));
                        state
                            .window
                            .set_max_inner_size(limits.maximum().map(|size| {
                                winit::dpi::LogicalSize::new(
                                    f64::from(size.width),
                                    f64::from(size.height),
                                )
                            }));
                    }
                    WindowOperation::SetWindowLevel(level) => {
                        state.window.set_window_level(native_window_level(level));
                    }
                    WindowOperation::SetWindowIcon(icon) => {
                        match icon.as_ref().map(native_window_icon).transpose() {
                            Ok(icon) => state.window.set_window_icon(icon),
                            Err(error) => operation_result = Err(error),
                        }
                    }
                    WindowOperation::RequestUserAttention(attention) => {
                        state
                            .window
                            .request_user_attention(attention.map(native_attention_type));
                    }
                    WindowOperation::SetCursorGrab(_) => {
                        unreachable!("handled before borrowing window")
                    }
                    WindowOperation::SetCursorVisible(visible) => {
                        state.native_cursor.set_visible(visible);
                        state
                            .window
                            .set_cursor_visible(state.native_cursor.is_visible());
                    }
                    WindowOperation::SetCursorPosition(position) => {
                        operation_result = state
                            .window
                            .set_cursor_position(LogicalPosition::new(position.x(), position.y()))
                            .map_err(map_external_error);
                    }
                    WindowOperation::SetFrameRate(preference) => {
                        state.frame_pacer.set_preference(preference);
                        // Timed-scene replay would otherwise compete with the
                        // explicitly capped UI frame stream. Revoke its lease.
                        if matches!(preference, incular_platform::FrameRatePreference::AtMost(_)) {
                            state.surface.suspend_animations(true);
                        }
                    }
                    WindowOperation::SetContentSensitivity(sensitivity) => {
                        relation = Some(RelationChange::ContentSensitivity(sensitivity));
                    }
                    WindowOperation::SetParent(_) => relation = Some(RelationChange::Parent),
                    WindowOperation::SetPlacement(_) => relation = Some(RelationChange::Placement),
                    WindowOperation::SetEnabled(enabled) => {
                        relation = Some(RelationChange::Enabled(enabled));
                    }
                    WindowOperation::RequestFocus => {
                        bring_to_front(&state.window);
                    }
                    WindowOperation::RequestRedraw => {
                        state.frame_pacer.reset();
                        state.window.request_redraw();
                    }
                    // Desktops have neither rotations nor system bars.
                    WindowOperation::SetPreferredOrientations(_)
                    | WindowOperation::SetSystemUiMode(_)
                    | WindowOperation::SetSystemUiOverlays(_)
                    | WindowOperation::RestoreSystemUiOverlays
                    | WindowOperation::SetSwitcherDescription(_) => {
                        operation_result = Err(PlatformOperationError::unsupported());
                    }
                    WindowOperation::Close => unreachable!(),
                }
            }
        }
        match relation {
            Some(RelationChange::Visible(visible)) => {
                if visible {
                    self.place_before_first_show(window_id);
                }
                self.set_native_visible(window_id, visible);
                if visible && let Some(window) = self.native_window(window_id) {
                    window.request_redraw();
                }
            }
            Some(RelationChange::Parent) => operation_result = self.attach_to_parent(window_id),
            Some(RelationChange::Decorations) => operation_result = self.style_if_dialog(window_id),
            Some(RelationChange::ContentSensitivity(sensitivity)) => {
                operation_result = self.set_content_sensitivity(native_id, sensitivity);
            }
            Some(RelationChange::Placement) => self.reposition_native_auxiliary(window_id),
            Some(RelationChange::Enabled(enabled)) => {
                if !enabled {
                    self.cancel_window_mouse_pointer(native_id, window_id);
                }
                if let Some(window) = self.native_window(window_id) {
                    self.platform_services.set_window_enabled(window, enabled);
                }
            }
            None => {}
        }
        // Some native backends, notably Wayland, can acknowledge a requested
        // inner size synchronously and are then not required to emit a later
        // `WindowEvent::Resized`. Treat that acknowledgment exactly like the
        // native event so metrics, WGPU, runtime viewport state, and capture
        // dimensions advance atomically while preserving this window's native
        // identity and compositor placement. Backends returning `None` remain
        // asynchronous and are handled by the ordinary `Resized` event path.
        if let Some((physical_size, scale_factor)) = synchronous_resize {
            self.resize_window(command.window_id, physical_size, scale_factor);
        }
        if publishes_state {
            self.publish_window_state(window_id);
        }
        if let Some(request_id) = request_id {
            let _ = self
                .application
                .complete_native_operation(NativeOperationCompletion::new(
                    window_id,
                    request_id,
                    operation_result,
                ));
        } else if let Err(error) = operation_result {
            let _ = self
                .application
                .record_platform_operation_error(window_id, error);
        }
    }

    fn complete_cursor_grab(
        &mut self,
        id: IncularWindowId,
        request: Option<incular_platform::NativeRequestId>,
        result: incular_platform::PlatformOperationResult,
    ) {
        if let Some(request) = request {
            let _ = self
                .application
                .complete_native_operation(NativeOperationCompletion::new(id, request, result));
        } else if let Err(error) = result {
            let _ = self.application.record_platform_operation_error(id, error);
        }
    }

    fn operate_cursor_grab(
        &mut self,
        native_id: NativeWindowId,
        id: IncularWindowId,
        request: Option<incular_platform::NativeRequestId>,
        mode: CursorGrabMode,
    ) {
        use mouse_look::LockPhase;
        let Some(state) = self.windows.get(&native_id) else {
            self.complete_cursor_grab(id, request, Err(PlatformOperationError::unavailable()));
            return;
        };
        let capabilities = self.application.window_capabilities(id).unwrap_or_default();
        if operation_support(&capabilities, &WindowOperation::SetCursorGrab(mode))
            == CapabilitySupport::Unsupported
        {
            self.complete_cursor_grab(id, request, Err(PlatformOperationError::unsupported()));
            return;
        }
        if let Some(owner) = self.mouse_look.session {
            if owner.window != native_id {
                // One physical cursor. Releasing an unrelated window cannot
                // release our actual lock; do not let its confinement steal it.
                let result = if mode == CursorGrabMode::None {
                    Ok(())
                } else {
                    Err(PlatformOperationError::new(
                        PlatformOperationErrorKind::InvalidState,
                    ))
                };
                self.complete_cursor_grab(id, request, result);
                return;
            }
            if mode == CursorGrabMode::Locked {
                if owner.phase == LockPhase::Unverified
                    || (owner.phase == LockPhase::Active
                        && self.platform_services.mouse_look_active(&state.window)
                        && state.window.has_focus())
                {
                    self.complete_cursor_grab(id, request, Ok(()));
                    return;
                }
                if owner.phase == LockPhase::Pending {
                    self.complete_cursor_grab(
                        id,
                        request,
                        Err(PlatformOperationError::new(
                            PlatformOperationErrorKind::InvalidState,
                        )),
                    );
                    return;
                }
                // Native loss may precede its queued notification. Retire
                // the stale generation before a new explicit lock request.
            }
            let result = self.release_mouse_look(native_id);
            if mode == CursorGrabMode::None || result.is_err() {
                self.complete_cursor_grab(id, request, result);
                return;
            }
        }
        let state = &self.windows[&native_id];
        if mode == CursorGrabMode::None
            && self.window_system == Some(NativeWindowSystem::Web)
            && let Some(result) = self.platform_services.end_mouse_look(&state.window)
        {
            // A document can contain a lock belonging to another component.
            // Winit's web None would unconditionally exit that foreign lock.
            self.complete_cursor_grab(id, request, result);
            return;
        }
        if mode != CursorGrabMode::Locked {
            let result = state
                .window
                .set_cursor_grab(native_cursor_grab_mode(mode))
                .map_err(map_external_error);
            self.complete_cursor_grab(id, request, result);
            return;
        }
        if !state.window.has_focus() || self.suspended || self.application.is_window_blocked(id) {
            self.complete_cursor_grab(
                id,
                request,
                Err(PlatformOperationError::new(
                    PlatformOperationErrorKind::InvalidState,
                )),
            );
            return;
        }
        let Some(generation) = self.mouse_look.begin(native_id, request) else {
            self.complete_cursor_grab(id, request, Err(PlatformOperationError::unavailable()));
            return;
        };
        let proxy = self.event_proxy.clone();
        let sink = Arc::new(move |event| {
            let _ = proxy.send_event(RuntimeWakeEvent::MouseLook(Box::new((
                native_id, generation, event,
            ))));
        });
        let start = self.platform_services.begin_mouse_look(&state.window, sink);
        let uses_winit = start.is_none();
        let outcome = match start {
            Some(Ok(NativeMouseLookStart::Pending)) => return,
            Some(Ok(NativeMouseLookStart::Acquired)) => {
                if state.window.has_focus()
                    && self.platform_services.mouse_look_active(&state.window)
                {
                    Ok(LockPhase::Active)
                } else {
                    let _ = self.platform_services.end_mouse_look(&state.window);
                    Err(PlatformOperationError::new(
                        PlatformOperationErrorKind::RejectedByPlatform,
                    ))
                }
            }
            Some(Err(error)) => Err(error),
            None => state
                .window
                .set_cursor_grab(NativeCursorGrabMode::Locked)
                .map_err(map_external_error)
                .and_then(|()| {
                    if capabilities.advanced_input.relative_mouse_motion
                        == CapabilitySupport::Supported
                    {
                        if self.platform_services.mouse_look_active(&state.window) {
                            Ok(LockPhase::Active)
                        } else {
                            Err(PlatformOperationError::new(
                                PlatformOperationErrorKind::RejectedByPlatform,
                            ))
                        }
                    } else {
                        // Wayland's asynchronous protocol acknowledgement is not
                        // exposed by Winit; preserve its original grab request.
                        Ok(LockPhase::Unverified)
                    }
                }),
        };
        match outcome {
            Ok(phase) => {
                let request = self.mouse_look.settle(phase);
                self.complete_cursor_grab(id, request, Ok(()));
            }
            Err(error) => {
                self.mouse_look.take(native_id);
                // A synchronous verification failure must not leave a stale grab.
                if uses_winit {
                    let _ = state.window.set_cursor_grab(NativeCursorGrabMode::None);
                }
                self.complete_cursor_grab(id, request, Err(error));
            }
        }
    }

    fn release_mouse_look(
        &mut self,
        native_id: NativeWindowId,
    ) -> incular_platform::PlatformOperationResult {
        let Some(session) = self.mouse_look.take(native_id) else {
            return Ok(());
        };
        let Some(state) = self.windows.get(&native_id) else {
            return Ok(());
        };
        let id = state.surface.id();
        let result = self
            .platform_services
            .end_mouse_look(&state.window)
            .unwrap_or_else(|| {
                state
                    .window
                    .set_cursor_grab(NativeCursorGrabMode::None)
                    .map_err(map_external_error)
            });
        if let Some(pending) = session.request {
            self.complete_cursor_grab(
                id,
                Some(pending),
                Err(PlatformOperationError::new(
                    PlatformOperationErrorKind::RejectedByPlatform,
                )),
            );
        }
        result
    }

    fn cancel_mouse_look(&mut self, native_id: NativeWindowId) {
        if let Err(error) = self.release_mouse_look(native_id)
            && let Some(state) = self.windows.get(&native_id)
        {
            let _ = self
                .application
                .record_platform_operation_error(state.surface.id(), error);
        }
    }

    fn confirmed_mouse_look(&mut self, native_id: NativeWindowId) -> bool {
        if !self.mouse_look.active(native_id) {
            return false;
        }
        let confirmed = self.windows.get(&native_id).is_some_and(|state| {
            state.window.has_focus()
                && self.platform_services.mouse_look_active(&state.window)
                && !self.application.is_window_blocked(state.surface.id())
        }) && !self.suspended;
        if !confirmed {
            self.cancel_mouse_look(native_id);
        }
        confirmed
    }

    fn deliver_relative_mouse(&mut self, native_id: NativeWindowId, device: u64, dx: f64, dy: f64) {
        if !self.confirmed_mouse_look(native_id) {
            return;
        }
        let Some(motion) = incular_platform::RelativeMouseMotionEvent::new(device, dx, dy) else {
            return;
        };
        let id = self.windows[&native_id].surface.id();
        self.note_window_input(native_id, InputKind::Mouse);
        self.route_window_event(
            native_id,
            IncularWindowEvent::platform(id, PlatformEvent::RelativeMouseMotion(motion)),
        );
    }

    fn native_mouse_look_event(
        &mut self,
        native_id: NativeWindowId,
        generation: u64,
        event: NativeMouseLookEvent,
    ) {
        if !self.mouse_look.matches(native_id, generation) {
            return;
        }
        let Some(state) = self.windows.get(&native_id) else {
            return;
        };
        let id = state.surface.id();
        match event {
            NativeMouseLookEvent::Acquired => {
                if self.mouse_look.active(native_id) {
                    return;
                }
                if self
                    .mouse_look
                    .session
                    .is_some_and(|s| s.phase == mouse_look::LockPhase::Pending)
                    && state.window.has_focus()
                    && self.platform_services.mouse_look_active(&state.window)
                    && !self.suspended
                    && !self.application.is_window_blocked(id)
                {
                    let request = self.mouse_look.settle(mouse_look::LockPhase::Active);
                    self.complete_cursor_grab(id, request, Ok(()));
                } else {
                    self.cancel_mouse_look(native_id);
                }
            }
            NativeMouseLookEvent::Rejected | NativeMouseLookEvent::Lost => {
                self.cancel_mouse_look(native_id);
            }
            NativeMouseLookEvent::Motion { delta_x, delta_y } => {
                // Web pointer IDs and AppKit's aggregate mouse events are
                // not trustworthy persistent physical-device identities.
                self.deliver_relative_mouse(native_id, 0, delta_x, delta_y);
            }
        }
    }

    fn publish_window_state(&mut self, id: IncularWindowId) {
        self.settle_if_new(id);
        let Some(native_id) = self.native_ids.get(&id).copied() else {
            return;
        };
        let Some(state) = self.windows.get(&native_id) else {
            return;
        };
        let Some(system) = self.window_system else {
            return;
        };
        let mut observed = observed_window_state(&state.window, &self.displays, system);
        (
            observed.offset_from_parent,
            observed.client_offset_from_parent,
        ) = self.offsets_from_parent(id, &state.window).unzip();
        if state.reveal_deadline.is_some() {
            // Hidden only until its first frame: report what it will be.
            observed.visible = Some(true);
        }
        self.application
            .handle_window_event(IncularWindowEvent::state_changed(id, observed));
        self.transient_context().publish_native_transient_bounds(id);
    }

    fn request_frame_if_needed(&mut self, id: IncularWindowId) {
        self.apply_editing_commands(id);
        let demand = self.application.frame_requested(id);
        let Some(native_id) = self.native_ids.get(&id) else {
            return;
        };
        let Some(state) = self.windows.get_mut(native_id) else {
            return;
        };
        if !demand || state.environment.is_occluded() || !state.presentation_visible {
            state.frame_pacer.reset();
        }
        if !demand
            || (!state.presentation_visible
                && matches!(
                    state.frame_pacer.preference(),
                    incular_platform::FrameRatePreference::AtMost(_)
                ))
        {
            return;
        }
        let now = Instant::now();
        // In the browser requestAnimationFrame is itself the clock.
        // Check admission there, not through a timeout followed by a
        // second rAF (which would unnecessarily lose another refresh).
        if !cfg!(target_arch = "wasm32")
            && state.frame_pacer.wait_until(now, demand, false).is_some()
            && !self.application.window_has_urgent_frame_work(id, now)
        {
            return;
        }
        // Ordinary demand funnels through the same retry gate as paced
        // retries: demand during backoff waits for the armed deadline
        // instead of bypassing it, and dormant windows wait for recovery
        // events. The armed deadline (or the recovery repaint) still
        // carries the demand promptly.
        // The runtime skips zero-size frames but keeps their demand, so
        // requesting one would spin (a browser canvas has no size until
        // the page lays it out). Resized re-requests the frame.
        if !state.surface.metrics().physical_size.is_zero()
            && !state.environment.is_occluded()
            && state.window.is_minimized().is_none_or(|minimized| !minimized)
            && state.surface.retry().attempt_due(now)
            // An animation wants its next frame while earlier ones still
            // wait for the display. Asking now would only be turned away and
            // asked again, turning the loop without rest; settling a frame
            // asks for this one.
            && state.surface.ready_for_frame()
            // Without a GPU device, the next one asks for the frame.
            && state.surface.is_attached()
        {
            state.window.request_redraw();
            self.application.note_frame_requested(id);
        }
    }

    fn resize_window(&mut self, id: IncularWindowId, size: PhysicalSize, scale_factor: f64) {
        let Some(native_id) = self.native_ids.get(&id).copied() else {
            return;
        };
        if self.update_metrics(id, native_id, size, scale_factor) {
            self.windows[&native_id].window.request_redraw();
        }
    }

    fn update_metrics(
        &mut self,
        id: IncularWindowId,
        native_id: NativeWindowId,
        size: PhysicalSize,
        scale_factor: f64,
    ) -> bool {
        let Some(state) = self.windows.get_mut(&native_id) else {
            return false;
        };
        let resized = if self.window_system == Some(NativeWindowSystem::Win32) {
            state.surface.resize_on_present(size, scale_factor)
        } else {
            state.surface.resize(size, scale_factor)
        };
        if resized.metrics_changed {
            self.application
                .handle_window_event(IncularWindowEvent::platform(
                    id,
                    PlatformEvent::Metrics(state.surface.metrics()),
                ));
        }
        if resized.redraw {
            state.frame_pacer.reset();
            self.application.note_frame_requested(id);
        }
        if resized.metrics_changed && size.is_zero() {
            // A collapsed native surface may not receive a redraw event.
            // Withdraw accessibility children without scheduling GPU work.
            self.sync_window_accessibility(id, native_id);
        }
        resized.redraw
    }

    fn sync_window_accessibility(&mut self, id: IncularWindowId, native_id: NativeWindowId) {
        let Some(state) = self.windows.get_mut(&native_id) else {
            return;
        };
        if state.accessibility.active
            && let Some(update) = self
                .application
                .sync_accessibility(id, &mut state.accessibility.projection)
        {
            state
                .accessibility
                .adapter
                .update_if_active(|| update.into_accesskit());
        }
        if let Some(projection) = state.accessibility.service.projection()
            && let Some(update) = self.application.sync_semantics_projection(id, projection)
        {
            self.platform_services
                .publish_semantics(&state.window, update);
        }
        self.application
            .set_accessibility_diagnostics(id, state.accessibility.projection.diagnostics());
    }

    /// Releases shared-evicted image textures held by idle renderers.
    ///
    /// Runs at the end of every event-loop pass (`about_to_wait`), which is
    /// what makes eviction-caused maintenance runnable without any extra
    /// wakeup: an eviction always happens while handling an event, and this
    /// pass always follows before the loop sleeps. Passes with no evictions
    /// cost one revision comparison and visit no renderer; no redraws are
    /// requested and no polling timer exists. Every renderer is reclaimed
    /// on this (owning) thread, the revision is read before any renderer
    /// runs, and no shared lock is held across renderer calls — the same
    /// lock order the frame path uses.
    fn reclaim_stale_shared_images(&mut self) {
        let Some(shared) = self.shared_gpu.as_ref() else {
            return;
        };
        // One combined revision gates both texture families: while neither
        // evicts, no renderer is visited at all.
        self.shared_image_maintenance.maintain(
            shared.texture_eviction_revision(),
            self.windows
                .values_mut()
                .map(|state| &mut state.surface as &mut dyn ReclaimStaleTextures),
        );
    }

    /// Fulfills pending GPU-resource queries from current state without
    /// presenting any frame. Runs on the maintenance path (after
    /// reclamation above), so observed local bindings already reflect the
    /// latest host maintenance. Windows without a native renderer fail
    /// their waiters instead of hanging them.
    fn fulfill_gpu_resource_queries(&mut self) {
        for id in self.application.take_gpu_resource_queries() {
            let summary = self
                .native_ids
                .get(&id)
                .copied()
                .and_then(|native_id| self.windows.get(&native_id))
                .and_then(|state| state.surface.attached_renderer())
                .map(|renderer| {
                    incular_host::gpu_resource_summary(&renderer, self.shared_gpu.as_ref())
                });
            // A live runtime window without a native renderer yet (native
            // creation still in flight) keeps its waiters; the query
            // resolves on a later turn once the renderer exists. Nothing
            // is retained after terminal failure: renderer-creation
            // failure and window close both remove the runtime window,
            // and shutdown fails every waiter, so the runtime side fails
            // those waiters (WindowNotFound/WindowClosed) on its existing
            // close/shutdown paths instead of leaving them for another
            // maintenance pass.
            if let Some(summary) = summary {
                self.application.complete_gpu_resource_query(id, summary);
            }
        }
    }

    fn redraw_window(&mut self, target: &ActiveEventLoop, id: IncularWindowId) -> bool {
        let mut presented = false;
        let Some(native_id) = self.native_ids.get(&id).copied() else {
            return false;
        };
        if let Some(state) = self.windows.get_mut(&native_id) {
            let suppressed = state.environment.is_occluded()
                || state
                    .window
                    .is_minimized()
                    .is_some_and(|minimized| minimized);
            state.surface.suspend_animations(
                suppressed
                    || self.suspended
                    || !state.presentation_visible
                    || matches!(
                        state.frame_pacer.preference(),
                        incular_platform::FrameRatePreference::AtMost(_)
                    ),
            );
            if suppressed {
                // Preserve Runtime::frame_requested while native presentation is
                // suppressed. The first unoccluded/restored event-loop turn will
                // request one frame containing every retained invalidation queued
                // while the window could not contribute visible pixels.
                return false;
            }
        }
        if self.windows.get(&native_id).is_some_and(|state| {
            !state
                .surface
                .retry()
                .attempt_due(incular_core::time::Instant::now())
        }) {
            // Paced backoff or dormant parking: demand flags stay set and
            // the armed deadline (or a recovery event) re-fires the attempt.
            // This gate covers every RedrawRequested path, so ordinary
            // demand cannot bypass the retry pacing and recreate a loop.
            return false;
        }
        if self
            .windows
            .get(&native_id)
            .is_some_and(|state| !state.surface.ready_for_frame() || !state.surface.is_attached())
        {
            // Both pipeline slots are taken: presentation paces the
            // application. Demand stays set, and settling a frame asks
            // for this one again. So does a new GPU device after a loss.
            return false;
        }
        let Some(metrics) = self
            .windows
            .get(&native_id)
            .map(|state| state.surface.metrics())
        else {
            return false;
        };
        let started = Instant::now();
        if let Some(state) = self.windows.get_mut(&native_id) {
            // On web a skipped rAF does no frame work. The existing
            // about_to_wait pass asks for the next callback, only on demand.
            if cfg!(target_arch = "wasm32")
                && matches!(
                    state.frame_pacer.preference(),
                    incular_platform::FrameRatePreference::AtMost(_)
                )
                && state
                    .frame_pacer
                    .wait_until(started, self.application.frame_requested(id), false)
                    .is_some()
                && !self.application.window_has_urgent_frame_work(id, started)
            {
                return false;
            }
            state.frame_pacer.admitted(started);
        }
        self.windows[&native_id].surface.begin_visible_work();
        if self.application.simulation_capture_pending(id)
            && let Some(state) = self.windows.get_mut(&native_id)
        {
            state.surface.request_capture();
        }
        if !self.windows[&native_id].transient_bounds_published {
            self.transient_context().publish_native_transient_bounds(id);
        }
        #[cfg(feature = "devtools")]
        self.devtools_state
            .begin_deep_frame(&mut self.application, id);
        let result = self.application.run_window_frame_at(
            id,
            Constraints::tight(metrics.logical_size()),
            self.frame_timestamp,
        );
        match result {
            Ok(Some((list, frame))) => {
                #[cfg(feature = "devtools")]
                let mut list = list;
                #[cfg(feature = "devtools")]
                let devtools_frame = frame;
                #[cfg(not(feature = "devtools"))]
                let _ = frame;
                #[cfg(feature = "devtools")]
                {
                    self.devtools_state.frame_update(&self.application, id);
                    let (windows, shared) = (&self.windows, self.shared_gpu.as_ref());
                    self.devtools_state.log_memory(&self.application, &|| {
                        let renderers = windows
                            .values()
                            .filter_map(|state| state.surface.attached_renderer())
                            .collect::<Vec<_>>();
                        devtools_runner::RendererMemory::gather(
                            shared,
                            renderers.iter().map(|renderer| &**renderer),
                        )
                    });
                    self.devtools_state
                        .paint_overlay(id, metrics.logical_size(), &mut list);
                }

                let snapshots = self.application.transient_surfaces(id);
                let selected = self
                    .transient_context()
                    .synchronize_transient_hosts(target, id, &snapshots);
                let (parent_list, detached) = list.detach_surface_partitions(&selected);
                let mut failed = Vec::new();
                let mut ready = std::mem::take(&mut self.ready_transient_partitions);
                ready.clear();
                for snapshot in snapshots.iter().copied() {
                    let partition = snapshot.id.surface_partition();
                    if !selected.contains(&partition) {
                        continue;
                    }
                    let Some(transient_list) = detached.get(&partition) else {
                        failed.push((snapshot, TransientFallbackReason::NativeHostUnavailable));
                        continue;
                    };
                    let key = TransientHostKey {
                        owner: id,
                        transient: snapshot.id,
                    };
                    match self
                        .transient_context()
                        .render_transient_partition(key, transient_list)
                    {
                        Ok(true) => {
                            ready.insert(partition);
                        }
                        Ok(false) => {}
                        Err(reason) => failed.push((snapshot, reason)),
                    }
                }
                for (snapshot, reason) in &failed {
                    let key = TransientHostKey {
                        owner: id,
                        transient: snapshot.id,
                    };
                    self.transient_context().destroy_transient_host(key);
                    self.transient_native_rejections.insert(
                        key,
                        TransientNativeRejection {
                            role: snapshot.role,
                            reason: *reason,
                        },
                    );
                }
                self.transient_context()
                    .publish_transient_presentations(id, &snapshots);
                // Without a failed host the first split is already the answer.
                let parent_list = if ready == selected {
                    parent_list
                } else {
                    list.detach_surface_partitions(&ready).0
                };
                let shows_popups = !ready.is_empty();
                self.ready_transient_partitions = ready;

                let Some(state) = self.windows.get_mut(&native_id) else {
                    return false;
                };
                state.last_frame_error = None;
                // Nor is an unchanged owner drawn again with its popups.
                let parent_list = if shows_popups {
                    let scene = parent_list.published_after(&state.scene_beside_popups);
                    state.scene_beside_popups = scene.clone();
                    scene
                } else {
                    state.scene_beside_popups = incular_rendering::DisplayList::default();
                    parent_list
                };
                let outcome = presentation::present_window(
                    &mut self.application,
                    state,
                    parent_list,
                    started,
                    #[cfg(feature = "devtools")]
                    devtools_frame,
                    #[cfg(feature = "devtools")]
                    &mut self.devtools_state,
                );
                #[cfg(target_arch = "wasm32")]
                if outcome != presentation::Presentation::Pending {
                    self.platform_services.window_render_settled(&state.window);
                }
                presented = outcome == presentation::Presentation::Presented;
                // Flashes fade over time, so keep the window redrawing until
                // they finish even when the application itself went idle.
                #[cfg(feature = "devtools")]
                if self.devtools_state.wants_redraw(id)
                    && let Some(state) = self.windows.get(&native_id)
                {
                    state.window.request_redraw();
                }
            }
            Ok(None) => self.application.note_presented(id, false),
            Err(error) => {
                let message = error.to_string();
                self.application.fail_simulation_frame(id, message.clone());
                // The frame is tried again and fails the same way until the
                // application changes, so say so once. The first line names
                // the problem; the limits below it change with the window.
                let summary = message.lines().next().unwrap_or_default().to_owned();
                let repeated = self.windows.get_mut(&native_id).is_some_and(|state| {
                    state.last_frame_error.replace(summary.clone()) == Some(summary)
                });
                if !repeated {
                    incular_core::FlutterError::report_unhandled(
                        "incular-desktop",
                        format!("Incular runtime error: {message}"),
                    );
                    #[cfg(feature = "devtools")]
                    let _ = self.devtools_state.push_frame(
                        incular_devtools_protocol::TargetEvent::Log {
                            level: "error".into(),
                            target: "incular::runtime".into(),
                            message,
                        },
                    );
                }
            }
        }
        self.sync_window_accessibility(id, native_id);
        let Some(state) = self.windows.get_mut(&native_id) else {
            return false;
        };
        if let Some(cursor) = self.application.window_mouse_cursor(id) {
            show_cursor(&mut state.native_cursor, cursor, &state.window);
        }
        self.apply_editing_commands(id);
        self.reveal_window(id, false);
        #[cfg(feature = "devtools")]
        self.devtools_state.stream_tree_updates(&self.application);
        presented
    }

    fn apply_editing_commands(&mut self, id: IncularWindowId) {
        let Some(native_id) = self.native_ids.get(&id).copied() else {
            return;
        };
        self.apply_text_input_commands(id);
        let Some(state) = self.windows.get(&native_id) else {
            return;
        };
        for command in self.application.take_window_undo_manager_commands(id) {
            self.platform_services
                .apply_undo_manager_command(&state.window, &command);
        }
        for command in self.application.take_window_platform_view_commands(id) {
            if let Some(event) = self
                .platform_services
                .apply_platform_view_command_with_reply(&state.window, &command)
            {
                self.application
                    .handle_window_event(IncularWindowEvent::platform(
                        id,
                        PlatformEvent::PlatformView(event),
                    ));
            }
        }
    }

    fn deliver_announcements(&mut self) {
        let announcements = std::mem::take(&mut *self.announcements.borrow_mut());
        for (native_id, announcement) in announcements {
            let Some(state) = self.windows.get_mut(&native_id) else {
                continue;
            };
            self.platform_services
                .announce(&state.window, &announcement);
            if state.accessibility.active {
                let id = state.surface.id();
                state.accessibility.projection.announce(
                    announcement.message,
                    announcement.assertiveness == Assertiveness::Assertive,
                );
                self.sync_window_accessibility(id, native_id);
            }
        }
    }

    fn drain_platform_semantics(&mut self) {
        self.deliver_announcements();
        for (native_id, event) in self.platform_services.take_semantics_events() {
            let Some(state) = self.windows.get_mut(&native_id) else {
                continue;
            };
            let id = state.surface.id();
            match event {
                DesktopSemanticsEvent::Enable => {
                    if state
                        .accessibility
                        .service
                        .activate(&mut self.application, id)
                    {
                        // The tree may already be up to date for AccessKit;
                        // the new platform consumer still needs its snapshot.
                        state.window.request_redraw();
                    }
                }
                DesktopSemanticsEvent::Action { native_id, action } => {
                    let request = state
                        .accessibility
                        .service
                        .projection()
                        .and_then(|projection| projection.translate_action(native_id, action));
                    if let Some(request) = request {
                        let _ = self.application.dispatch_accessibility_action(id, request);
                    }
                }
            }
            self.request_frame_if_needed(id);
        }
    }

    fn drain_platform_scroll_input(&mut self) {
        for (native_id, scroll) in self.platform_services.take_pointer_scroll_events() {
            let Some(id) = self.windows.get(&native_id).map(|state| state.surface.id()) else {
                continue;
            };
            self.note_window_input(
                native_id,
                if scroll.kind == incular_core::PointerDeviceKind::Trackpad {
                    InputKind::Trackpad
                } else {
                    InputKind::Mouse
                },
            );
            let event = PlatformEvent::Input(incular_core::InputEvent::PointerScroll(scroll));
            #[cfg(feature = "devtools")]
            if self.devtools_state.inspect_platform_input(
                &self.application,
                id,
                scroll.position,
                false,
                std::iter::once(&event),
            ) {
                if let Some(state) = self.windows.get(&native_id) {
                    state.window.request_redraw();
                }
                continue;
            }
            self.route_window_event(native_id, IncularWindowEvent::platform(id, event));
            self.request_frame_if_needed(id);
        }
    }

    fn drain_platform_text_input(&mut self) {
        self.drain_platform_scroll_input();
        let routed = self.platform_services.take_routed_text_input_events();
        let legacy = self
            .platform_services
            .take_text_input_events()
            .into_iter()
            .map(|(window, input)| (window, PlatformEvent::Input(input)));
        for (native_id, event) in routed.into_iter().chain(legacy) {
            let Some(id) = self.windows.get(&native_id).map(|state| state.surface.id()) else {
                continue;
            };
            self.route_window_event(native_id, IncularWindowEvent::platform(id, event));
            self.request_frame_if_needed(id);
        }
    }

    fn route_window_event(&mut self, native_id: NativeWindowId, event: IncularWindowEvent) {
        if let Some(state) = self.windows.get(&native_id)
            && self.application.handle_window_event_for_host(event)
        {
            self.platform_services
                .release_keyboard_traversal(&state.window);
        }
    }

    fn sync_window_cursor(&mut self, id: IncularWindowId) {
        let Some(cursor) = self.application.window_mouse_cursor(id) else {
            return;
        };
        let Some(native_id) = self.native_ids.get(&id).copied() else {
            return;
        };
        let Some(state) = self.windows.get_mut(&native_id) else {
            return;
        };
        show_cursor(&mut state.native_cursor, cursor, &state.window);
    }

    fn cancel_window_mouse_pointer(&mut self, native_id: NativeWindowId, id: IncularWindowId) {
        let Some(state) = self.windows.get_mut(&native_id) else {
            return;
        };
        self.platform_services
            .reset_native_pen_window(&state.window);
        let metrics = state.surface.metrics();
        let pen_events = state.input.pens.cancel(metrics);
        let events = state.input.cancel(metrics);
        for event in pen_events.into_iter().chain(events.into_iter().flatten()) {
            self.route_window_event(native_id, IncularWindowEvent::platform(id, event));
        }
        self.sync_window_cursor(id);
    }

    fn handle_native_pen(&mut self, native_id: NativeWindowId, event: NativePenEvent) {
        let Some(state) = self.windows.get_mut(&native_id) else {
            self.transient_context().handle_native_pen(native_id, event);
            return;
        };
        let id = state.surface.id();
        let metrics = state.surface.metrics();
        let events = state
            .input
            .pens
            .translate(event, metrics, &mut self.pointer_devices);
        if events.iter().all(Option::is_none) {
            return;
        }
        self.note_window_input(native_id, InputKind::Stylus);
        #[cfg(feature = "devtools")]
        if self.devtools_state.inspect_platform_input(
            &self.application,
            id,
            logical_cursor_position(event.position, metrics),
            matches!(
                event.change,
                NativePenChange::Begin | NativePenChange::Sample
            ),
            events.iter().flatten(),
        ) {
            if let Some(state) = self.windows.get(&native_id) {
                state.window.request_redraw();
            }
            return;
        }
        for event in events.into_iter().flatten() {
            self.route_window_event(native_id, IncularWindowEvent::platform(id, event));
        }
        self.sync_window_cursor(id);
    }

    fn note_window_input(&mut self, id: NativeWindowId, kind: InputKind) {
        if let Some(state) = self.windows.get_mut(&id) {
            state.frame_pacer.reset();
        }
        host_environment::note_input(&mut self.application, &mut self.windows, id, kind);
    }

    fn handle_native_trackpad(
        &mut self,
        native_id: NativeWindowId,
        owner: IncularWindowId,
        input: NativeTrackpadInput,
    ) {
        if let NativeTrackpadInput::Cancel { device, pointer } = input {
            self.application
                .cancel_window_pointer_pan_zoom(owner, device, pointer);
            return;
        }
        if let Some(state) = self.windows.get(&native_id)
            && state.surface.id() == owner
        {
            match input {
                NativeTrackpadInput::Motion { event, valid }
                    if valid.load(std::sync::atomic::Ordering::Acquire) =>
                {
                    self.note_window_input(native_id, InputKind::Trackpad);
                    self.route_window_event(
                        native_id,
                        IncularWindowEvent::platform(
                            owner,
                            PlatformEvent::Input(incular_core::InputEvent::PointerPanZoom(event)),
                        ),
                    );
                }
                NativeTrackpadInput::StopInertia(position) => {
                    self.application
                        .cancel_window_scroll_inertia(owner, position);
                }
                NativeTrackpadInput::Unavailable => {
                    if let Some(mut caps) = self.application.window_capabilities(owner) {
                        caps.advanced_input.trackpad_gestures = CapabilitySupport::Unsupported;
                        let _ = self.application.set_window_capabilities(owner, caps);
                    }
                }
                _ => {}
            }
        } else {
            self.transient_context()
                .handle_transient_trackpad(native_id, owner, input);
        }
    }

    fn handle_native_input(
        &mut self,
        native_id: NativeWindowId,
        id: IncularWindowId,
        event: &WindowEvent,
    ) {
        if let WindowEvent::KeyboardInput { event, .. } = event {
            self.note_window_input(native_id, InputKind::Keyboard);
            let modifiers = self.windows[&native_id].input.modifiers;
            let global_handled = self
                .global_shortcuts
                .as_ref()
                .is_some_and(|shortcuts| shortcuts.suppress_local_key_event(event, modifiers));
            let menu_handled = event.state.is_pressed()
                && platform_menu_key(event).is_some_and(|key| {
                    self.platform_menu_delegate
                        .handle_shortcut(&key, platform_menu_modifiers(modifiers))
                });
            if global_handled || menu_handled {
                return;
            }
        }
        let native = if let WindowEvent::Touch(touch) = event {
            self.platform_services.take_native_pointer_sample(touch.id)
        } else {
            None
        };
        let key_modifiers = matches!(event, WindowEvent::KeyboardInput { .. })
            .then(|| self.platform_services.keyboard_event_modifiers())
            .flatten();
        let state = self
            .windows
            .get_mut(&native_id)
            .expect("known native window");
        if let Some(modifiers) = key_modifiers {
            state.input.modifiers = modifiers;
        }
        #[cfg(feature = "devtools")]
        if matches!(event, WindowEvent::CursorLeft { .. })
            && self.devtools_state.leave_inspection_hover(id)
        {
            state.window.request_redraw();
        }
        let Some(input) = state.input.translate(
            event,
            state.surface.metrics(),
            &mut self.pointer_devices,
            native,
        ) else {
            return;
        };
        let position = logical_cursor_position(state.input.cursor, state.surface.metrics());
        let external_over = if matches!(event, WindowEvent::CursorMoved { .. }) {
            state.external_file_drag.over(position)
        } else {
            None
        };
        self.note_window_input(native_id, input.kind);
        #[cfg(feature = "devtools")]
        {
            let cancel_inspection = input.events.iter().flatten().any(|event| {
                matches!(event, PlatformEvent::Input(InputEvent::Key(key)) if key.code == incular_core::Code::Escape && key.state.is_down())
            });
            if cancel_inspection && self.devtools_state.cancel_inspection(id) {
                if self.application.debug_show_widget_inspector() {
                    self.application.set_debug_show_widget_inspector(false);
                }
                if let Some(state) = self.windows.get(&native_id) {
                    state.window.request_redraw();
                }
                return;
            }
            if self.devtools_state.inspect_platform_input(
                &self.application,
                id,
                position,
                matches!(event, WindowEvent::CursorMoved { .. }),
                input.events.iter().flatten(),
            ) {
                if let Some(state) = self.windows.get(&native_id) {
                    state.window.request_redraw();
                }
                return;
            }
        }
        for event in input.events.into_iter().flatten() {
            if input::is_text_of_handled_key(&self.application, id, &event) {
                continue;
            }
            self.route_window_event(native_id, IncularWindowEvent::platform(id, event));
        }
        if let Some(event) = external_over {
            let _ = self.application.handle_external_drag_event(id, event);
        }
        self.sync_window_cursor(id);
    }

    fn route_accesskit_event(&mut self, event: AccessKitEvent) {
        let Some(state) = self.windows.get_mut(&event.window_id) else {
            return;
        };
        let id = state.surface.id();
        match event.window_event {
            AccessKitWindowEvent::InitialTreeRequested => {
                state.accessibility.active = true;
                state.accessibility.projection.activate();
                self.application.set_semantics_enabled(id, true);
                state.window.request_redraw();
            }
            AccessKitWindowEvent::ActionRequested(request) => {
                if let Some(request) = state.accessibility.projection.translate_action(&request) {
                    if self.application.dispatch_accessibility_action(id, request) {
                        state.window.request_redraw();
                    } else {
                        state.accessibility.projection.note_runtime_stale_action();
                    }
                }
            }
            AccessKitWindowEvent::AccessibilityDeactivated => {
                state.accessibility.active = false;
                state.accessibility.projection.deactivate();
                // DevTools inspects the semantic graph independently.
                if !cfg!(feature = "devtools") {
                    self.application.set_semantics_enabled(id, false);
                }
            }
        }
        self.application
            .set_accessibility_diagnostics(id, state.accessibility.projection.diagnostics());
    }
}

#[cfg(target_os = "windows")]
fn event_loop_window_system<T: 'static>(_: &EventLoop<T>) -> NativeWindowSystem {
    NativeWindowSystem::Win32
}

#[cfg(target_os = "macos")]
fn event_loop_window_system<T: 'static>(_: &EventLoop<T>) -> NativeWindowSystem {
    NativeWindowSystem::AppKit
}

#[cfg(target_os = "linux")]
fn event_loop_window_system<T: 'static>(event_loop: &EventLoop<T>) -> NativeWindowSystem {
    use winit::platform::{wayland::EventLoopExtWayland as _, x11::EventLoopExtX11 as _};

    if event_loop.is_wayland() {
        NativeWindowSystem::Wayland
    } else if event_loop.is_x11() {
        NativeWindowSystem::X11
    } else {
        NativeWindowSystem::Other
    }
}

#[cfg(target_arch = "wasm32")]
fn event_loop_window_system<T: 'static>(_: &EventLoop<T>) -> NativeWindowSystem {
    NativeWindowSystem::Web
}

#[cfg(not(any(
    target_os = "windows",
    target_os = "macos",
    target_os = "linux",
    target_arch = "wasm32"
)))]
fn event_loop_window_system<T: 'static>(_: &EventLoop<T>) -> NativeWindowSystem {
    NativeWindowSystem::Other
}

fn desktop_platform_capabilities() -> PlatformCapabilities {
    let mut capabilities = PlatformCapabilities::unsupported();
    capabilities.window.set_title = CapabilitySupport::Supported;
    capabilities.window.set_visibility = CapabilitySupport::Supported;
    capabilities.window.set_logical_size = CapabilitySupport::Supported;
    capabilities.window.begin_move_drag = CapabilitySupport::Supported;
    capabilities.window.begin_resize_drag = if cfg!(target_os = "macos") {
        CapabilitySupport::Unsupported
    } else {
        CapabilitySupport::Supported
    };
    capabilities.window.minimize = CapabilitySupport::Supported;
    capabilities.window.maximize = CapabilitySupport::Supported;
    capabilities.window.fullscreen = CapabilitySupport::Supported;
    capabilities.window.set_resizable = CapabilitySupport::Supported;
    capabilities.window.set_decorations = CapabilitySupport::Supported;
    capabilities.window.set_size_limits = CapabilitySupport::Supported;
    capabilities.window.set_window_level = if cfg!(target_os = "linux") {
        CapabilitySupport::Unknown
    } else {
        CapabilitySupport::Supported
    };
    capabilities.window.set_window_icon = if cfg!(target_os = "windows") {
        CapabilitySupport::Supported
    } else if cfg!(target_os = "macos") {
        CapabilitySupport::Unsupported
    } else {
        CapabilitySupport::Unknown
    };
    capabilities.window.request_user_attention = if cfg!(target_os = "linux") {
        CapabilitySupport::Unknown
    } else {
        CapabilitySupport::Supported
    };
    capabilities.window.request_focus = CapabilitySupport::Supported;
    capabilities.window.request_redraw = CapabilitySupport::Supported;
    capabilities.window.close = CapabilitySupport::Supported;
    // Each window asks the backend that the platform made for it.
    capabilities.window.content_sensitivity = CapabilitySupport::Unsupported;
    capabilities.display.enumerate_displays = CapabilitySupport::Supported;
    capabilities.display.query_current_display = CapabilitySupport::Supported;
    // These depend on the concrete window system and are refined after the
    // first native window reveals whether this is Win32/AppKit/X11/Wayland.
    capabilities.display.display_bounds = CapabilitySupport::Unknown;
    capabilities.display.work_area = CapabilitySupport::Unknown;
    capabilities.display.query_window_position = CapabilitySupport::Unknown;
    capabilities.display.set_window_position = CapabilitySupport::Unknown;
    capabilities.transients.native_surface = CapabilitySupport::Unknown;
    capabilities.transients.popover = CapabilitySupport::Unknown;
    capabilities.transients.menu = CapabilitySupport::Unknown;
    capabilities.transients.context_menu = CapabilitySupport::Unknown;
    capabilities.transients.combo_box = CapabilitySupport::Unknown;
    capabilities.transients.tooltip = CapabilitySupport::Unknown;
    capabilities.advanced_input.pointer_metadata = CapabilitySupport::Supported;
    capabilities.advanced_input.cursor_icons = CapabilitySupport::Supported;
    capabilities.advanced_input.cursor_visibility = CapabilitySupport::Supported;
    capabilities.advanced_input.cursor_position = CapabilitySupport::Unknown;
    capabilities.advanced_input.cursor_confine = CapabilitySupport::Unknown;
    capabilities.advanced_input.cursor_lock = CapabilitySupport::Unknown;
    // Clipboard availability depends on whether the native clipboard service
    // can be opened for the concrete session/window, so creation refines it.
    capabilities.data_transfer.clipboard_text = CapabilitySupport::Unknown;
    capabilities.data_transfer.clipboard_rich = CapabilitySupport::Unknown;
    capabilities.data_transfer.clipboard_custom = CapabilitySupport::Unsupported;
    capabilities.data_transfer.external_drag_drop = CapabilitySupport::Unknown;
    capabilities.data_transfer.external_drag_drop_files = CapabilitySupport::Unknown;
    capabilities.data_transfer.external_drag_drop_rich = CapabilitySupport::Unsupported;
    capabilities.application_services.file_dialogs =
        crate::file_dialogs::desktop_file_dialog_capabilities(None);
    capabilities.application_services.global_shortcuts = CapabilitySupport::Unknown;
    capabilities.application_services.single_instance_activation = CapabilitySupport::Supported;
    capabilities
}

fn refine_window_capabilities(
    mut capabilities: PlatformCapabilities,
    system: NativeWindowSystem,
    services: &dyn DesktopPlatformServices,
) -> PlatformCapabilities {
    capabilities.display.enumerate_displays = CapabilitySupport::Supported;
    capabilities.display.query_current_display = CapabilitySupport::Supported;
    capabilities.display.work_area = services.work_area_support(system);
    capabilities.transients.popover =
        services.transient_support(system, incular_config::TransientRole::Popover);
    capabilities.transients.menu =
        services.transient_support(system, incular_config::TransientRole::Menu);
    capabilities.transients.context_menu =
        services.transient_support(system, incular_config::TransientRole::ContextMenu);
    capabilities.transients.combo_box =
        services.transient_support(system, incular_config::TransientRole::ComboBox);
    capabilities.transients.tooltip =
        services.transient_support(system, incular_config::TransientRole::Tooltip);
    let transient_support = [
        capabilities.transients.popover,
        capabilities.transients.menu,
        capabilities.transients.context_menu,
        capabilities.transients.combo_box,
        capabilities.transients.tooltip,
    ];
    capabilities.transients.native_surface =
        if transient_support.contains(&CapabilitySupport::Supported) {
            CapabilitySupport::Supported
        } else if transient_support.contains(&CapabilitySupport::Unknown) {
            CapabilitySupport::Unknown
        } else {
            CapabilitySupport::Unsupported
        };
    match system {
        NativeWindowSystem::Win32 => {
            capabilities.window.begin_resize_drag = CapabilitySupport::Supported;
            capabilities.window.set_window_level = CapabilitySupport::Supported;
            capabilities.window.set_window_icon = CapabilitySupport::Supported;
            capabilities.window.request_user_attention = CapabilitySupport::Supported;
            capabilities.display.display_bounds = CapabilitySupport::Supported;
            capabilities.display.query_window_position = CapabilitySupport::Supported;
            capabilities.display.set_window_position = CapabilitySupport::Supported;
            capabilities.advanced_input.cursor_position = CapabilitySupport::Supported;
            capabilities.advanced_input.cursor_confine = CapabilitySupport::Supported;
            capabilities.advanced_input.cursor_lock = CapabilitySupport::Supported;
            // The Windows facade augments Winit's WM_POINTER touch surface with
            // GetPointerPenInfo, so pen kind/pressure/tilt/eraser metadata is
            // authoritative. Winit exposes no native aggregate trackpad gesture
            // events on Win32.
            capabilities.advanced_input.stylus = CapabilitySupport::Unsupported;
            capabilities.advanced_input.trackpad_gestures = CapabilitySupport::Unsupported;
        }
        NativeWindowSystem::AppKit => {
            capabilities.window.begin_resize_drag = CapabilitySupport::Unsupported;
            capabilities.window.set_window_level = CapabilitySupport::Supported;
            capabilities.window.set_window_icon = CapabilitySupport::Unsupported;
            capabilities.window.request_user_attention = CapabilitySupport::Supported;
            capabilities.display.display_bounds = CapabilitySupport::Supported;
            capabilities.display.query_window_position = CapabilitySupport::Supported;
            capabilities.display.set_window_position = CapabilitySupport::Supported;
            capabilities.advanced_input.cursor_position = CapabilitySupport::Supported;
            capabilities.advanced_input.cursor_confine = CapabilitySupport::Unsupported;
            capabilities.advanced_input.cursor_lock = CapabilitySupport::Supported;
            capabilities.advanced_input.stylus = CapabilitySupport::Unsupported;
            capabilities.advanced_input.trackpad_gestures = CapabilitySupport::Supported;
        }
        NativeWindowSystem::X11 => {
            capabilities.window.begin_resize_drag = CapabilitySupport::Supported;
            capabilities.window.set_window_level = CapabilitySupport::Supported;
            capabilities.window.set_window_icon = CapabilitySupport::Supported;
            capabilities.window.request_user_attention = CapabilitySupport::Supported;
            capabilities.display.display_bounds = CapabilitySupport::Supported;
            capabilities.display.query_window_position = CapabilitySupport::Supported;
            capabilities.display.set_window_position = CapabilitySupport::Supported;
            capabilities.advanced_input.cursor_position = CapabilitySupport::Supported;
            capabilities.advanced_input.cursor_confine = CapabilitySupport::Supported;
            capabilities.advanced_input.cursor_lock = CapabilitySupport::Unsupported;
            capabilities.advanced_input.stylus = CapabilitySupport::Unsupported;
            capabilities.advanced_input.trackpad_gestures = CapabilitySupport::Unsupported;
        }
        NativeWindowSystem::Wayland => {
            capabilities.window.begin_resize_drag = CapabilitySupport::Supported;
            capabilities.window.set_window_level = CapabilitySupport::Unsupported;
            capabilities.window.set_window_icon = CapabilitySupport::Unsupported;
            // Winit can issue an xdg-activation request, but protocol availability
            // is compositor/session dependent and is not queryable here.
            capabilities.window.request_user_attention = CapabilitySupport::Unknown;
            // A Wayland compositor owns top-level placement. Winit's output
            // metadata must not be repurposed into a fake desktop-global
            // coordinate system for application windows.
            capabilities.display.display_bounds = CapabilitySupport::Unsupported;
            capabilities.display.work_area = CapabilitySupport::Unsupported;
            capabilities.display.query_window_position = CapabilitySupport::Unsupported;
            capabilities.display.set_window_position = CapabilitySupport::Unsupported;
            // Pointer-constraints is an optional compositor protocol. Let the
            // actual Winit operation decide and return a typed native result.
            capabilities.advanced_input.cursor_position = CapabilitySupport::Unknown;
            capabilities.advanced_input.cursor_confine = CapabilitySupport::Unknown;
            capabilities.advanced_input.cursor_lock = CapabilitySupport::Unknown;
            capabilities.advanced_input.stylus = CapabilitySupport::Unsupported;
            capabilities.advanced_input.trackpad_gestures = CapabilitySupport::Unsupported;
        }
        NativeWindowSystem::Web => {
            // A page canvas is not an OS window: it has no frame, stacking
            // level, icon, position, or desktop-global display geometry.
            capabilities.window.set_title = CapabilitySupport::Unknown;
            capabilities.window.set_visibility = CapabilitySupport::Unsupported;
            capabilities.window.begin_move_drag = CapabilitySupport::Unsupported;
            capabilities.window.begin_resize_drag = CapabilitySupport::Unsupported;
            capabilities.window.minimize = CapabilitySupport::Unsupported;
            capabilities.window.maximize = CapabilitySupport::Unsupported;
            capabilities.window.set_resizable = CapabilitySupport::Unsupported;
            capabilities.window.set_decorations = CapabilitySupport::Unsupported;
            capabilities.window.set_size_limits = CapabilitySupport::Unsupported;
            capabilities.window.set_window_level = CapabilitySupport::Unsupported;
            capabilities.window.set_window_icon = CapabilitySupport::Unsupported;
            capabilities.window.request_user_attention = CapabilitySupport::Unsupported;
            // Fullscreen goes through the page's Fullscreen API, which the
            // browser may refuse outside a user gesture.
            capabilities.window.fullscreen = CapabilitySupport::Unknown;
            capabilities.display.enumerate_displays = CapabilitySupport::Unknown;
            capabilities.display.query_current_display = CapabilitySupport::Unknown;
            capabilities.display.display_bounds = CapabilitySupport::Unsupported;
            capabilities.display.work_area = CapabilitySupport::Unsupported;
            capabilities.display.query_window_position = CapabilitySupport::Unsupported;
            capabilities.display.set_window_position = CapabilitySupport::Unsupported;
            capabilities.advanced_input.cursor_position = CapabilitySupport::Unsupported;
            capabilities.advanced_input.cursor_confine = CapabilitySupport::Unsupported;
            // Pointer Lock requires a user gesture and page permission.
            capabilities.advanced_input.cursor_lock = CapabilitySupport::Unknown;
            capabilities.advanced_input.stylus = CapabilitySupport::Unsupported;
            capabilities.advanced_input.trackpad_gestures = CapabilitySupport::Unsupported;
        }
        NativeWindowSystem::Other => {}
    }
    capabilities.advanced_input.relative_mouse_motion = CapabilitySupport::Unsupported;
    services.refine_advanced_input_capabilities(system, &mut capabilities);
    let external_file_drag = services.external_file_drag_support(system);
    capabilities.data_transfer.external_drag_drop = external_file_drag;
    capabilities.data_transfer.external_drag_drop_files = external_file_drag;
    capabilities.data_transfer.external_drag_drop_rich = CapabilitySupport::Unsupported;
    capabilities.data_transfer.clipboard_custom = CapabilitySupport::Unsupported;
    capabilities.application_services.file_dialogs =
        crate::file_dialogs::desktop_file_dialog_capabilities(Some(system));
    capabilities.application_services.global_shortcuts =
        crate::global_shortcuts::support_for(system);
    capabilities.application_services.single_instance_activation =
        if system == NativeWindowSystem::Web {
            CapabilitySupport::Unsupported
        } else {
            CapabilitySupport::Supported
        };
    capabilities
}

/// Static advanced-input matrix for the shared Winit desktop layer. OS facade
/// crates may refine this further (notably Win32 pen metadata).
#[doc(hidden)]
#[must_use]
pub fn desktop_advanced_input_capabilities(
    system: NativeWindowSystem,
) -> incular_platform::AdvancedInputCapabilities {
    refine_window_capabilities(
        desktop_platform_capabilities(),
        system,
        &DefaultDesktopPlatformServices,
    )
    .advanced_input
}

fn clipboard_format_bidirectional_support(
    capabilities: incular_platform::ClipboardCapabilities,
    format: &incular_platform::TransferFormat,
) -> CapabilitySupport {
    if capabilities.read.support(format) == CapabilitySupport::Supported
        && capabilities.write.support(format) == CapabilitySupport::Supported
    {
        CapabilitySupport::Supported
    } else {
        CapabilitySupport::Unsupported
    }
}

fn operation_support(
    capabilities: &PlatformCapabilities,
    operation: &WindowOperation,
) -> CapabilitySupport {
    match operation {
        WindowOperation::SetTitle(_) => capabilities.window.set_title,
        WindowOperation::SetVisible(_) => capabilities.window.set_visibility,
        WindowOperation::SetLogicalSize(_) => capabilities.window.set_logical_size,
        WindowOperation::SetOuterPosition(_) => capabilities.display.set_window_position,
        WindowOperation::BeginMoveDrag => capabilities.window.begin_move_drag,
        WindowOperation::BeginResizeDrag(_) => capabilities.window.begin_resize_drag,
        WindowOperation::SetMinimized(_) => capabilities.window.minimize,
        WindowOperation::SetMaximized(_) => capabilities.window.maximize,
        WindowOperation::SetFullscreen(_) => capabilities.window.fullscreen,
        WindowOperation::SetResizable(_) => capabilities.window.set_resizable,
        WindowOperation::SetDecorations(_) => capabilities.window.set_decorations,
        WindowOperation::SetLogicalSizeLimits(_) => capabilities.window.set_size_limits,
        WindowOperation::SetWindowLevel(_) => capabilities.window.set_window_level,
        WindowOperation::SetWindowIcon(_) => capabilities.window.set_window_icon,
        WindowOperation::RequestUserAttention(_) => capabilities.window.request_user_attention,
        WindowOperation::SetCursorGrab(CursorGrabMode::None) => CapabilitySupport::Supported,
        WindowOperation::SetCursorGrab(CursorGrabMode::Confined) => {
            capabilities.advanced_input.cursor_confine
        }
        WindowOperation::SetCursorGrab(CursorGrabMode::Locked) => {
            capabilities.advanced_input.cursor_lock
        }
        WindowOperation::SetCursorVisible(_) => capabilities.advanced_input.cursor_visibility,
        WindowOperation::SetCursorPosition(_) => capabilities.advanced_input.cursor_position,
        WindowOperation::SetContentSensitivity(_) => capabilities.window.content_sensitivity,
        WindowOperation::SetFrameRate(preference) => CapabilitySupport::from_supported(
            preference.supported(capabilities.window.exact_frame_rate.is_supported()),
        ),

        WindowOperation::SetParent(_) | WindowOperation::SetPlacement(_) => {
            capabilities.display.set_window_position
        }
        WindowOperation::SetEnabled(_) => CapabilitySupport::Supported,
        WindowOperation::SetPreferredOrientations(_) => capabilities.window.preferred_orientations,
        WindowOperation::SetSystemUiMode(_)
        | WindowOperation::SetSystemUiOverlays(_)
        | WindowOperation::RestoreSystemUiOverlays => capabilities.window.system_ui_mode,
        WindowOperation::SetSwitcherDescription(_) => capabilities.window.switcher_description,
        WindowOperation::RequestFocus => capabilities.window.request_focus,
        WindowOperation::RequestRedraw => capabilities.window.request_redraw,
        WindowOperation::Close => capabilities.window.close,
    }
}

fn unsupported_initial_window_policy(
    options: &WindowOptions,
    capabilities: &PlatformCapabilities,
) -> Option<PlatformOperationError> {
    let mut unsupported = Vec::new();
    if options.window_icon.is_some()
        && capabilities.window.set_window_icon == CapabilitySupport::Unsupported
    {
        unsupported.push("window icon");
    }
    if options.window_level != WindowLevel::Normal
        && capabilities.window.set_window_level == CapabilitySupport::Unsupported
    {
        unsupported.push("window level");
    }
    (!unsupported.is_empty()).then(|| {
        PlatformOperationError::with_context(
            PlatformOperationErrorKind::Unsupported,
            format!(
                "initial native window policy is unsupported on this window system: {}",
                unsupported.join(", ")
            ),
        )
    })
}

/// How long a window waits hidden for its first frame before it is shown
/// anyway. Flutter's runners wait without a limit; this only keeps a
/// renderer that never presents from leaving the window invisible.
const FIRST_FRAME_REVEAL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

fn observed_window_state(
    window: &Window,
    displays: &DesktopDisplayRegistry,
    system: NativeWindowSystem,
) -> WindowObservedState {
    let outer_position = if matches!(system, NativeWindowSystem::Wayland) {
        None
    } else {
        window
            .outer_position()
            .ok()
            .map(|position| PhysicalScreenPosition::new(position.x, position.y))
    };
    let outer_size = window.outer_size();
    let decorations = window.is_decorated();
    let resizable = window.is_resizable();
    // On AppKit, winit temporarily adds a title bar and enables resizing to
    // query isZoomed. Changing the style emits more window events and can
    // invalidate the content view while we are observing those events.
    let maximized = (system != NativeWindowSystem::AppKit || (decorations && resizable))
        .then(|| window.is_maximized());
    WindowObservedState {
        visible: window.is_visible(),
        minimized: window.is_minimized(),
        maximized,
        fullscreen: Some(window.fullscreen().is_some()),
        resizable: Some(resizable),
        decorations: Some(decorations),
        outer_position,
        outer_size: Some(PhysicalSize::new(outer_size.width, outer_size.height)),
        offset_from_parent: None,
        client_offset_from_parent: None,
        current_display: window
            .current_monitor()
            .as_ref()
            .and_then(|monitor| displays.id_for(monitor)),
    }
}

fn native_resize_direction(direction: WindowResizeDirection) -> NativeResizeDirection {
    match direction {
        WindowResizeDirection::East => NativeResizeDirection::East,
        WindowResizeDirection::North => NativeResizeDirection::North,
        WindowResizeDirection::NorthEast => NativeResizeDirection::NorthEast,
        WindowResizeDirection::NorthWest => NativeResizeDirection::NorthWest,
        WindowResizeDirection::South => NativeResizeDirection::South,
        WindowResizeDirection::SouthEast => NativeResizeDirection::SouthEast,
        WindowResizeDirection::SouthWest => NativeResizeDirection::SouthWest,
        WindowResizeDirection::West => NativeResizeDirection::West,
    }
}

fn native_window_level(level: WindowLevel) -> NativeWindowLevel {
    match level {
        WindowLevel::Normal => NativeWindowLevel::Normal,
        WindowLevel::AlwaysOnTop => NativeWindowLevel::AlwaysOnTop,
    }
}

fn native_attention_type(attention: UserAttentionType) -> NativeAttentionType {
    match attention {
        UserAttentionType::Informational => NativeAttentionType::Informational,
        UserAttentionType::Critical => NativeAttentionType::Critical,
    }
}

fn native_cursor_grab_mode(mode: CursorGrabMode) -> NativeCursorGrabMode {
    match mode {
        CursorGrabMode::None => NativeCursorGrabMode::None,
        CursorGrabMode::Confined => NativeCursorGrabMode::Confined,
        CursorGrabMode::Locked => NativeCursorGrabMode::Locked,
    }
}

fn native_window_icon(icon: &WindowIcon) -> Result<NativeWindowIcon, PlatformOperationError> {
    NativeWindowIcon::from_rgba(icon.rgba().to_vec(), icon.width(), icon.height()).map_err(
        |error| {
            PlatformOperationError::with_context(
                PlatformOperationErrorKind::NativeFailure,
                error.to_string(),
            )
        },
    )
}

fn map_external_error(error: winit::error::ExternalError) -> PlatformOperationError {
    match error {
        winit::error::ExternalError::NotSupported(_) => PlatformOperationError::unsupported(),
        winit::error::ExternalError::Ignored => {
            PlatformOperationError::new(PlatformOperationErrorKind::RejectedByPlatform)
        }
        winit::error::ExternalError::Os(error) => PlatformOperationError::with_context(
            PlatformOperationErrorKind::NativeFailure,
            error.to_string(),
        ),
    }
}

impl Drop for DesktopHost {
    fn drop(&mut self) {
        if let Some(session) = self.mouse_look.session {
            self.cancel_mouse_look(session.window);
        }
        let Some(system) = self.window_system else {
            return;
        };
        // OS menu backends may subclass or associate state with the native
        // window itself. Detach those resources while the Winit Window values
        // are unquestionably still live; relying on struct field drop order
        // would destroy the windows before `platform_services` can clean up.
        for state in self.windows.values() {
            self.platform_services
                .unregister_platform_menu_window(system, &state.window);
        }
    }
}

impl ApplicationHandler<RuntimeWakeEvent> for DesktopHost {
    fn suspended(&mut self, _: &ActiveEventLoop) {
        self.suspended = true;
        if let Some(session) = self.mouse_look.session {
            self.cancel_mouse_look(session.window);
        }
        for state in self.windows.values_mut() {
            state.surface.suspend_animations(true);
        }
    }

    fn resumed(&mut self, target: &ActiveEventLoop) {
        if std::mem::take(&mut self.suspended) {
            for state in self
                .windows
                .values_mut()
                .filter(|state| state.presentation_visible)
            {
                state.surface.forget_presented_scene();
                state.window.request_redraw();
            }
        }
        self.apply_window_commands(target);
        self.refresh_displays(target);
        self.refresh_system_environment(true);
        self.drain_application_lifecycle();
        self.drain_platform_text_input();
        self.drain_platform_semantics();
        self.drain_single_instance_activations();
        self.process_pending_global_shortcuts();
        self.process_pending_application_shell();
        self.start_pending_file_dialogs();
    }

    fn memory_warning(&mut self, _: &ActiveEventLoop) {
        if let Some(shared) = &self.shared_gpu {
            // The compositor holds at most one slot, only until submission.
            // Lock all slots before touching device caches; queued frames
            // then re-lower after the trim. Never notify observers under lock.
            let mut windows: Vec<_> = self
                .windows
                .values()
                .filter_map(|window| window.surface.attached_renderer())
                .collect();
            let popups = self
                .transient_windows
                .values_mut()
                .map(|window| &mut window.renderer);
            shared.trim_memory_pressure(windows.iter_mut().map(|guard| &mut **guard).chain(popups));
        }
        self.application.handle_memory_pressure();
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        if let Some(session) = self.mouse_look.session {
            self.cancel_mouse_look(session.window);
        }
        if !self.application.should_exit() {
            self.application
                .handle_application_lifecycle(PlatformLifecycle::Stopping);
        }
        // Not after `run_app`, which macOS never returns from when the user
        // quits from the menu or the Dock.
        #[cfg(not(target_arch = "wasm32"))]
        if self.opened_window || !self.failed_window {
            incular_platform::device::run_at_quit();
        }
    }

    fn window_event(
        &mut self,
        target: &ActiveEventLoop,
        native_id: NativeWindowId,
        event: WindowEvent,
    ) {
        // Route already-captured browser wheels before a subsequent native
        // key event can change modifier state.
        self.drain_platform_scroll_input();
        if matches!(event, WindowEvent::Destroyed) {
            self.cancel_mouse_look(native_id);
        }
        if matches!(event, WindowEvent::Destroyed)
            && self.pending_native_destructions.remove(&native_id)
        {
            // The native handle is now actually gone. This acknowledgement is
            // required by services whose Winit `Window::drop` is asynchronous
            // (notably Win32); only now is last-window event-loop exit safe.
            self.apply_window_commands(target);
            return;
        }
        if self
            .transient_context()
            .handle_transient_window_event(native_id, &event)
        {
            self.apply_window_commands(target);
            return;
        }
        let Some(id) = self.windows.get(&native_id).map(|state| state.surface.id()) else {
            return;
        };
        if let Some(state) = self.windows.get_mut(&native_id) {
            state
                .accessibility
                .adapter
                .process_event(&state.window, &event);
        }
        if let WindowEvent::KeyboardInput { event: key, .. } = &event
            && key.state == winit::event::ElementState::Pressed
            && key.logical_key == winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape)
        {
            self.cancel_mouse_look(native_id);
        }
        if matches!(event, WindowEvent::CursorMoved { .. }) && self.confirmed_mouse_look(native_id)
        {
            // The native relative stream is authoritative during lock.
            return;
        }
        match event {
            WindowEvent::CloseRequested => self.route_window_event(
                native_id,
                IncularWindowEvent::platform(id, PlatformEvent::CloseRequested),
            ),
            WindowEvent::Resized(size) => {
                let scale = self
                    .windows
                    .get(&native_id)
                    .expect("known native window")
                    .surface
                    .metrics()
                    .scale_factor;
                self.native_resize(
                    target,
                    native_id,
                    id,
                    PhysicalSize::new(size.width, size.height),
                    scale,
                );
                self.publish_window_state(id);
                self.reposition_native_auxiliary(id);
                self.reposition_native_auxiliary_children(id);
            }
            WindowEvent::Moved(_) => {
                if let Some(state) = self.windows.get_mut(&native_id) {
                    state.surface.set_refresh_rate_millihertz(
                        state
                            .window
                            .current_monitor()
                            .and_then(|m| m.refresh_rate_millihertz()),
                    );
                }
                self.refresh_displays(target);
                self.note_satellite_moved(id);
                self.publish_window_state(id);
                self.reposition_native_auxiliary_children(id);
                self.transient_context().reposition_transient_hosts(id);
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                let size = self
                    .windows
                    .get(&native_id)
                    .expect("known native window")
                    .window
                    .inner_size();
                self.native_resize(
                    target,
                    native_id,
                    id,
                    PhysicalSize::new(size.width, size.height),
                    scale_factor,
                );
                self.refresh_displays(target);
                self.publish_window_state(id);
                self.transient_context().reposition_transient_hosts(id);
                self.reposition_native_auxiliary(id);
                self.reposition_native_auxiliary_children(id);
            }
            WindowEvent::Focused(focused) => {
                if focused {
                    // The computer may have slept through the time of a task.
                    incular_platform::background::check();
                }
                let environment_changed = self
                    .windows
                    .get_mut(&native_id)
                    .is_some_and(|state| state.environment.set_focused(focused));
                if !focused {
                    self.cancel_mouse_look(native_id);
                    self.cancel_window_mouse_pointer(native_id, id);
                    // Losing focus ends Select Widget mode so the next click
                    // in this window is never silently captured.
                    #[cfg(feature = "devtools")]
                    if self.devtools_state.abandon_window_inspection(id)
                        && let Some(state) = self.windows.get(&native_id)
                    {
                        state.window.request_redraw();
                    }
                }
                self.route_window_event(
                    native_id,
                    IncularWindowEvent::lifecycle(
                        id,
                        if focused {
                            WindowLifecycle::Focused
                        } else {
                            WindowLifecycle::Unfocused
                        },
                    ),
                );
                if environment_changed {
                    self.publish_window_environment(native_id);
                }
            }
            WindowEvent::ThemeChanged(theme) => {
                if self
                    .windows
                    .get_mut(&native_id)
                    .is_some_and(|state| state.environment.set_theme(theme))
                {
                    self.publish_window_environment(native_id);
                }
            }
            WindowEvent::Occluded(occluded) => {
                if occluded {
                    self.cancel_mouse_look(native_id);
                }
                // On X11 this also confirms that a window is on screen.
                if let Some(state) = self.windows.get_mut(&native_id) {
                    state.state_outdated = true;
                }
                if occluded && let Some(state) = self.windows.get_mut(&native_id) {
                    state.surface.suspend_animations(true);
                }
                if self
                    .windows
                    .get_mut(&native_id)
                    .is_some_and(|state| state.environment.set_occluded(occluded))
                {
                    self.publish_window_environment(native_id);
                }
                if !occluded && let Some(state) = self.windows.get_mut(&native_id) {
                    // Visibility restored: the host never schedules occluded
                    // windows (occlusion parks without deadlines), so clear
                    // any parking/backoff and repaint explicitly instead of
                    // waiting for demand.
                    state.frame_pacer.reset();
                    state.surface.retry_mut().note_recovered();
                    // The platform may have dropped the hidden window's
                    // pixels: present the scene again even if unchanged.
                    state.surface.forget_presented_scene();
                    state.window.request_redraw();
                }
            }
            WindowEvent::HoveredFile(path) => {
                if let Some(position) = self.native_external_drag_position(native_id) {
                    let event = self
                        .windows
                        .get_mut(&native_id)
                        .expect("known native window")
                        .external_file_drag
                        .hover(path, position);
                    let _ = self.application.handle_external_drag_event(id, event);
                }
            }
            WindowEvent::DroppedFile(path) => {
                let position = self.native_external_drag_position(native_id).or_else(|| {
                    self.windows
                        .get(&native_id)
                        .and_then(|state| state.external_file_drag.current_position())
                });
                if let Some(position) = position {
                    self.windows
                        .get_mut(&native_id)
                        .expect("known native window")
                        .external_file_drag
                        .queue_drop(path, position);
                }
            }
            WindowEvent::HoveredFileCancelled => {
                let position = self.native_external_drag_position(native_id).or_else(|| {
                    self.windows
                        .get(&native_id)
                        .and_then(|state| state.external_file_drag.current_position())
                });
                let event = position.and_then(|position| {
                    self.windows
                        .get_mut(&native_id)
                        .and_then(|state| state.external_file_drag.cancel(position))
                });
                if let Some(event) = event {
                    let _ = self.application.handle_external_drag_event(id, event);
                }
            }
            WindowEvent::RedrawRequested => {
                // An uncomposited X11 display reports exposed (erased)
                // regions only as redraw requests, indistinguishable from
                // our own, so X11 always presents instead of trusting the
                // surface to still show the previous scene.
                if self.window_system == Some(NativeWindowSystem::X11)
                    && let Some(state) = self.windows.get_mut(&native_id)
                {
                    state.surface.forget_presented_scene();
                }
                self.route_window_event(native_id, IncularWindowEvent::redraw_requested(id));
                self.redraw_window(target, id);
            }
            _ => self.handle_native_input(native_id, id, &event),
        }
        self.refresh_system_environment(false);
        self.drain_application_lifecycle();
        self.drain_platform_text_input();
        self.drain_platform_semantics();
        self.drain_single_instance_activations();
        self.apply_window_commands(target);
        self.process_pending_global_shortcuts();
        self.process_pending_application_shell();
    }

    fn about_to_wait(&mut self, target: &ActiveEventLoop) {
        self.frame_timestamp = Instant::now();
        self.platform_services.flush_platform_menu_events();
        self.sync_platform_menus();
        self.poll_displays(target);
        self.refresh_system_environment(false);
        self.drain_application_lifecycle();
        self.drain_platform_text_input();
        self.drain_platform_semantics();
        self.drain_single_instance_activations();
        self.flush_external_file_drops();
        // The focus has settled: every event of its move is in.
        self.application.settle_window_focus();
        self.show_waiting_windows();
        self.publish_outdated_states();
        let gpu_retry_at = self.recover_lost_gpu(target);
        self.apply_window_commands(target);
        self.process_pending_global_shortcuts();
        self.process_pending_application_shell();
        self.start_pending_file_dialogs();
        let now = incular_core::time::Instant::now();
        // One authoritative scheduling pass: each window's poll decides
        // both its redraw dispatch and its wake-deadline contribution, so
        // the two can never disagree. Hidden or minimized normal windows
        // contribute neither — an expired deadline never wakes the loop
        // for a window that cannot attempt. Transients poll as always
        // runnable: their first render is what shows them, and backoff
        // still bounds repeated failures.
        let mut wake_at = gpu_retry_at;
        let mut take_wake = |wake: Option<incular_core::time::Instant>| {
            wake_at = match (wake_at, wake) {
                (Some(current), Some(next)) => Some(current.min(next)),
                (current, next) => current.or(next),
            };
        };
        #[cfg(feature = "devtools")]
        take_wake(
            self.devtools_state
                .flush_deferred_tree_updates(&self.application, now),
        );
        for state in self.windows.values_mut() {
            let minimized = state.window.is_minimized().unwrap_or(false);
            state.environment.set_minimized(minimized);
            // One past its deadline was shown when this turn began.
            take_wake(state.reveal_deadline.filter(|deadline| *deadline > now));
            let runnable = !state.environment.is_occluded() && !minimized;
            if !runnable {
                state.frame_pacer.reset();
                state.surface.suspend_animations(true);
            }
            let (dispatch, wake) = state.surface.retry_mut().poll(now, runnable);
            take_wake(wake);
            if dispatch {
                state.frame_pacer.reset();
                state.window.request_redraw();
            }
            // A window that stopped rendering gives back what only its next
            // frame would have reused. One wake per burst of frames: the
            // deadline is cleared by the trim and re-armed by a frame.
            // Windows with frames in flight are not idle and skip this.
            if let Some(mut renderer) = state.surface.idle_renderer()
                && let Some(deadline) = renderer.idle_trim_deadline()
            {
                if now >= deadline {
                    renderer.trim_idle();
                } else {
                    take_wake(Some(deadline));
                }
            }
        }
        take_wake(self.trim_hidden_windows(now));
        for state in self.transient_windows.values_mut() {
            let (dispatch, wake) = state.poll_retry(now);
            take_wake(wake);
            if dispatch {
                state.request_retry_redraw();
            }
        }
        // Decides which windows may still ask for frames below.
        self.update_app_lifecycle();
        let mut ids = std::mem::take(&mut self.window_id_scratch);
        self.application.active_window_ids_into(&mut ids);
        for &id in &ids {
            self.request_frame_if_needed(id);
            // Windows sends no paint messages to a hidden window, so a
            // window held hidden for its first frame is drawn from here.
            if self.application.frame_requested(id)
                && self
                    .native_ids
                    .get(&id)
                    .and_then(|native_id| self.windows.get(native_id))
                    .is_some_and(|state| state.reveal_deadline.is_some())
            {
                self.redraw_window(target, id);
            }
            if let Some(state) = self
                .native_ids
                .get(&id)
                .and_then(|native_id| self.windows.get(native_id))
                && !state.surface.metrics().physical_size.is_zero()
                && !state.environment.is_occluded()
                && (state.presentation_visible
                    || !matches!(
                        state.frame_pacer.preference(),
                        incular_platform::FrameRatePreference::AtMost(_)
                    ))
                && state
                    .window
                    .is_minimized()
                    .is_none_or(|minimized| !minimized)
            {
                if !cfg!(target_arch = "wasm32")
                    && matches!(
                        state.frame_pacer.preference(),
                        incular_platform::FrameRatePreference::AtMost(_)
                    )
                    && state.surface.ready_for_frame()
                    && state.surface.is_attached()
                    && state.surface.retry().attempt_due(now)
                    && let Some(at) = state.frame_pacer.wait_until(
                        now,
                        self.application.frame_requested(id),
                        false,
                    )
                    && !self.application.window_has_urgent_frame_work(id, now)
                {
                    take_wake(Some(at));
                }
                take_wake(
                    self.application
                        .frame_deadline(id)
                        .filter(|deadline| *deadline > now),
                );
            }
        }
        self.window_id_scratch = ids;
        self.reclaim_stale_shared_images();
        self.fulfill_gpu_resource_queries();
        // Pace the loop by the earliest contributed deadline instead of
        // polling: with none the loop waits indefinitely, and closed
        // windows simply stop contributing because their policies are
        // dropped with them.
        match wake_at {
            Some(deadline) => {
                target.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(deadline))
            }
            None => target.set_control_flow(winit::event_loop::ControlFlow::Wait),
        }
    }

    fn device_event(
        &mut self,
        target: &ActiveEventLoop,
        device_id: winit::event::DeviceId,
        event: winit::event::DeviceEvent,
    ) {
        if self.window_system == Some(NativeWindowSystem::Win32)
            && let winit::event::DeviceEvent::MouseMotion { delta: (x, y) } = event
            && let Some(session) = self.mouse_look.session
            && self.confirmed_mouse_look(session.window)
        {
            let device = self.pointer_devices.id(device_id);
            self.deliver_relative_mouse(session.window, device, x, y);
            self.apply_window_commands(target);
        }
    }

    fn user_event(&mut self, target: &ActiveEventLoop, event: RuntimeWakeEvent) {
        match event {
            RuntimeWakeEvent::Runtime => self.application.process_runtime_work(),
            #[cfg(not(target_arch = "wasm32"))]
            RuntimeWakeEvent::UiWork(work) => work(),
            #[cfg(not(target_arch = "wasm32"))]
            RuntimeWakeEvent::Files(request) => {
                crate::device_files::start(request, self.front_file_dialogs());
            }
            #[cfg(not(target_arch = "wasm32"))]
            RuntimeWakeEvent::Quit => self.application.request_exit(),
            #[cfg(not(target_arch = "wasm32"))]
            RuntimeWakeEvent::CompositorFrame => self.settle_compositor_frames(),
            #[cfg(feature = "devtools")]
            RuntimeWakeEvent::DevTools => {
                let (windows, shared) = (&self.windows, self.shared_gpu.as_ref());
                let _ = self.devtools_state.drain(&mut self.application, &|| {
                    let renderers = windows
                        .values()
                        .filter_map(|state| state.surface.attached_renderer())
                        .collect::<Vec<_>>();
                    devtools_runner::RendererMemory::gather(
                        shared,
                        renderers.iter().map(|renderer| &**renderer),
                    )
                });
            }
            #[cfg(feature = "hot-reload")]
            RuntimeWakeEvent::HotPatch(patch) => {
                // SAFETY: the devserver client forwards only patches the
                // build driver addressed to this process id and build.
                if let Err(error) = unsafe { self.application.apply_hot_patch(patch) } {
                    incular_core::console_error!("Incular hot reload: {error}");
                }
            }
            RuntimeWakeEvent::Accessibility(event) => self.route_accesskit_event(event),
            RuntimeWakeEvent::FileDialog(completion) => {
                let _ = self.application.complete_file_dialog(completion);
            }
            RuntimeWakeEvent::ApplicationActivation(activation) => {
                self.application.handle_application_activation(activation);
            }
            RuntimeWakeEvent::GlobalShortcut(event) => self.handle_global_shortcut_event(event),
            RuntimeWakeEvent::ApplicationShell(event) => {
                let _ = self.application.handle_application_shell_event(event);
            }
            RuntimeWakeEvent::NotificationOpened(link) => {
                if let Some(link) = link {
                    self.application
                        .handle_application_activation(ApplicationActivation::open_urls([*link]));
                }
                self.show_primary_window();
            }
            RuntimeWakeEvent::SingleInstanceActivation => self.drain_single_instance_activations(),
            RuntimeWakeEvent::SystemEnvironmentChanged => self.refresh_system_environment(true),
            RuntimeWakeEvent::NativePen(input) => {
                let (window, event) = *input;
                self.handle_native_pen(window, event);
            }
            RuntimeWakeEvent::MouseLook(event) => {
                let (window, generation, event) = *event;
                self.native_mouse_look_event(window, generation, event);
            }
            RuntimeWakeEvent::NativeTrackpad(native, owner, input) => {
                self.handle_native_trackpad(native, owner, input);
            }
            #[cfg(target_arch = "wasm32")]
            RuntimeWakeEvent::WindowRendererReady(ready) => {
                let (window, renderer) = *ready;
                self.finish_window(target, window, renderer);
            }
        }
        self.refresh_system_environment(false);
        self.drain_application_lifecycle();
        self.drain_platform_text_input();
        self.drain_platform_semantics();
        self.drain_single_instance_activations();
        self.platform_services.flush_platform_menu_events();
        self.sync_platform_menus();
        self.apply_window_commands(target);
        self.process_pending_global_shortcuts();
        self.process_pending_application_shell();
        self.start_pending_file_dialogs();
        let mut ids = std::mem::take(&mut self.window_id_scratch);
        self.application.active_window_ids_into(&mut ids);
        for &id in &ids {
            self.request_frame_if_needed(id);
        }
        self.window_id_scratch = ids;
    }
}

fn logical_cursor_position(cursor: PhysicalPosition<f64>, metrics: WindowMetrics) -> Offset {
    if metrics.scale_factor.is_finite() && metrics.scale_factor > 0.0 {
        winit_adapter::normalize_cursor(cursor, metrics)
    } else {
        Offset::new(cursor.x as f32, cursor.y as f32)
    }
}

fn platform_menu_key(event: &winit::event::KeyEvent) -> Option<std::borrow::Cow<'_, str>> {
    match &event.logical_key {
        // A Cyrillic keyboard types no letter that a menu shortcut names.
        winit::keyboard::Key::Character(value) if !value.is_empty() => {
            Some(match winit_adapter::shortcut_letter(event) {
                Some(letter) => std::borrow::Cow::Owned(letter.to_string()),
                None => std::borrow::Cow::Borrowed(value.as_str()),
            })
        }
        winit::keyboard::Key::Named(value) => Some(std::borrow::Cow::Owned(format!("{value:?}"))),
        _ => None,
    }
}

fn platform_menu_modifiers(modifiers: winit::keyboard::ModifiersState) -> ShortcutModifiers {
    let mut result = ShortcutModifiers::empty();
    if modifiers.alt_key() {
        result = result.union(ShortcutModifiers::ALT);
    }
    if modifiers.control_key() {
        result = result.union(ShortcutModifiers::CONTROL);
    }
    if modifiers.super_key() {
        result = result.union(ShortcutModifiers::META);
    }
    if modifiers.shift_key() {
        result = result.union(ShortcutModifiers::SHIFT);
    }
    result
}

/// A change that needs the window's parent or the whole host.
enum RelationChange {
    ContentSensitivity(incular_config::ContentSensitivity),
    Decorations,
    Visible(bool),
    Parent,
    Placement,
    Enabled(bool),
}

fn native_fullscreen(
    fullscreen: Fullscreen,
    displays: &DesktopDisplayRegistry,
) -> winit::window::Fullscreen {
    winit::window::Fullscreen::Borderless(match fullscreen {
        Fullscreen::Borderless => None,
        Fullscreen::BorderlessOn(display) => displays.monitor(display),
    })
}

fn window_attributes(
    options: &WindowOptions,
    displays: &DesktopDisplayRegistry,
) -> Result<WindowAttributes, PlatformOperationError> {
    let initial = winit::dpi::LogicalSize::new(
        f64::from(options.initial_logical_size.width),
        f64::from(options.initial_logical_size.height),
    );
    let minimum = options
        .minimum_logical_size
        .map(|size| winit::dpi::LogicalSize::new(f64::from(size.width), f64::from(size.height)));
    let maximum = options
        .maximum_logical_size
        .map(|size| winit::dpi::LogicalSize::new(f64::from(size.width), f64::from(size.height)));
    let icon = options
        .window_icon
        .as_ref()
        .map(native_window_icon)
        .transpose()?;
    let mut attributes = WindowAttributes::default()
        .with_title(options.title.clone())
        .with_inner_size(initial)
        .with_resizable(options.resizable)
        .with_visible(options.visible)
        .with_decorations(options.decorations)
        .with_transparent(options.transparency_mode.is_transparent())
        .with_maximized(options.maximized)
        .with_window_level(native_window_level(options.window_level))
        .with_window_icon(icon)
        .with_fullscreen(
            options
                .fullscreen
                .map(|fullscreen| native_fullscreen(fullscreen, displays)),
        );
    attributes.min_inner_size = minimum.map(Into::into);
    attributes.max_inner_size = maximum.map(Into::into);
    #[cfg(target_os = "linux")]
    if let Some(id) = application_id() {
        use winit::platform::wayland::WindowAttributesExtWayland as _;
        // X11 takes the same name as the window's class.
        attributes = attributes.with_name(id, id);
    }
    Ok(styled_for_kind(attributes, options.kind))
}

/// The id of an app that `cargo incular package` made, from the file it puts
/// beside the executable. The app's desktop entry has the same name, by which
/// desktops give its windows their icon.
#[cfg(target_os = "linux")]
fn application_id() -> Option<&'static str> {
    #[derive(serde::Deserialize)]
    struct Package {
        id: String,
    }
    static ID: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        let file = std::env::current_exe()
            .ok()?
            .with_file_name("incular-package.json");
        let package: Package = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        Some(package.id)
    })
    .as_deref()
}

/// Native styling for what a window is for. Popups and tooltips are
/// borderless and fixed-size; a tooltip also floats above its owner and
/// opens without taking focus.
fn styled_for_kind(attributes: WindowAttributes, kind: WindowKind) -> WindowAttributes {
    match kind {
        WindowKind::Regular | WindowKind::Dialog | WindowKind::Satellite => attributes,
        WindowKind::Popup => attributes.with_decorations(false).with_resizable(false),
        WindowKind::Tooltip => attributes
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(NativeWindowLevel::AlwaysOnTop)
            .with_active(false),
    }
}

/// Shows the cursor of the region under the mouse.
fn show_cursor(
    coordinator: &mut NativeCursorCoordinator,
    cursor: incular_runtime::MouseCursor,
    window: &winit::window::Window,
) {
    let was_visible = coordinator.is_visible();
    if let Some(icon) = coordinator.update(cursor) {
        window.set_cursor(icon);
    }
    if coordinator.is_visible() != was_visible {
        window.set_cursor_visible(!was_visible);
    }
}
