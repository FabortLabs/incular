use incular_config::TransientRole;
use incular_host::PresentGate;
use incular_platform::{
    AppLifecycleState, ApplicationActivation, ApplicationShellError, CapabilitySupport,
    ContentSensitivityBackend, NativePointerSample, NativeWindowSystem,
    NoopContentSensitivityBackend, PhysicalScreenRect, PlatformCapabilities, PlatformLifecycle,
    PlatformOperationError, PlatformOperationResult, SemanticsAnnouncement,
    SystemEnvironmentPreferences, WindowKind, badge,
    device::{DeviceError, DeviceReply},
    haptics, icon_shortcuts,
    links::{self, Capabilities, DeclaredLinks},
    network,
    notifications::{self, DeclaredApp, Notification, NotificationHost},
    permissions::{PermissionRequest, PermissionStatus, install_host},
    screen, share, store_review,
};
#[cfg(not(target_arch = "wasm32"))]
use incular_runtime::TokioHandle;
use incular_runtime::{Application, NativeApplicationShellRequest, UiDispatcher};
use incular_widgets::{NoopPlatformMenuDelegate, PlatformMenuDelegate};
use std::{rc::Rc, sync::Arc};
use winit::{
    dpi::PhysicalPosition,
    monitor::MonitorHandle,
    window::{Window, WindowAttributes},
};

/// Native trackpad data queued back into the desktop event loop. A cancelled
/// generation cannot deliver motion that was already queued before focus loss.
#[doc(hidden)]
pub enum NativeTrackpadInput {
    Motion {
        event: incular_core::PointerPanZoomEvent,
        valid: Arc<std::sync::atomic::AtomicBool>,
    },
    Cancel {
        device: u64,
        pointer: u64,
    },
    StopInertia(incular_core::Offset),
    Unavailable,
}

#[doc(hidden)]
pub type NativeTrackpadSink = Arc<dyn Fn(NativeTrackpadInput) + Send + Sync>;

/// Narrow seam for desktop semantics Winit intentionally does not expose as a
/// portable contract.
///
/// The shared shell still owns window/event/GPU lifecycle. OS facade crates use
/// this trait only for information or native relationship semantics that would
/// otherwise require leaking HWND/NSWindow/X11 details into `incular-desktop`.
pub trait DesktopPlatformServices {
    /// Lazy field-specific native dictionary provider. No work until the editor opts in.
    #[cfg(all(feature = "spell-check", not(target_arch = "wasm32")))]
    fn default_spell_check_provider(
        &self,
        _spawner: incular_runtime::RuntimeSpawner,
    ) -> Option<incular_widgets::DefaultSpellCheckProvider> {
        None
    }

    /// Let the window manager consume a newly presented resize frame.
    /// Never block the event loop past the resize's original deadline.
    fn flush_resize(&self, _deadline: incular_core::time::Instant) {}

    /// Lets the size changes of a new window reach the screen together with
    /// the frame drawn for them. A backend that is told of a size before it
    /// applies reports it to Winit right away; the host draws it behind
    /// `gate`, which the backend opens once the size applies. Without a gate
    /// the frame is drawn after the change, as soon as it applies.
    fn align_resizes(&self, _window: &Window, _gate: Option<&Arc<PresentGate>>) {}

    /// Refines advanced-input capabilities owned by an OS facade rather than
    /// Winit itself (for example Win32 pen metadata captured from WM_POINTER).
    fn refine_advanced_input_capabilities(
        &self,
        _system: NativeWindowSystem,
        _capabilities: &mut PlatformCapabilities,
    ) {
    }

    /// Complete application-scoped OS preference snapshot. Unsupported fields
    /// remain `None`; the desktop environment provider resets those fields to
    /// stable defaults instead of carrying stale values forward.
    fn system_environment_preferences(&self) -> SystemEnvironmentPreferences {
        SystemEnvironmentPreferences::default()
    }

    /// The application's Flutter lifecycle state, asked once per turn of the
    /// event loop. `visible` and `focused` say whether any window is. The
    /// default is Flutter's rule for desktop windows; platforms that know
    /// better answer for themselves. `None` reports nothing.
    fn app_lifecycle_state(&self, visible: bool, focused: bool) -> Option<AppLifecycleState> {
        Some(AppLifecycleState::for_windows(visible, focused))
    }

    /// Starts event-driven observation for preferences whose OS API is not
    /// naturally surfaced by Winit. Implementations update their snapshot and
    /// invoke `wake` only after a semantic preference change.
    /// `tokio` starts the application's Tokio runtime on demand; watches
    /// that do not need async work leave it unstarted. Browser targets have
    /// no Tokio runtime and omit the parameter.
    fn start_system_environment_watch(
        &self,
        #[cfg(not(target_arch = "wasm32"))] _tokio: &dyn Fn() -> TokioHandle,
        _wake: Arc<dyn Fn() + Send + Sync>,
    ) {
    }

    /// Installs the system's video player, once, before the first window
    /// opens. Players report from their threads through `dispatcher`.
    fn install_media_player(&self, _dispatcher: UiDispatcher) {}

    /// Installs what answers `incular_platform::clipboard`, before the first
    /// window opens. Unless overridden, it reports no changes.
    #[cfg(not(target_arch = "wasm32"))]
    fn install_clipboard(&self) {
        crate::install_device_clipboard(None);
    }

    #[cfg(target_arch = "wasm32")]
    fn install_clipboard(&self) {}

    /// Installs what answers `incular_platform::permissions`, before the first
    /// window opens. Unless overridden, no permission is required.
    fn install_permissions(&self) {
        install_host(|request| match request {
            PermissionRequest::Status { reply, .. } | PermissionRequest::Prompt { reply, .. } => {
                reply.send(Ok(PermissionStatus::NotRequired));
            }
            PermissionRequest::OpenSettings { reply, .. } => {
                reply.send(Err(DeviceError::Unsupported));
            }
        });
    }

    /// Installs the system's notifications, before the first window opens.
    /// `app` is the app as `Incular.toml` declares it, on systems that need to
    /// be told at run time.
    fn install_notifications(&self, _app: Option<&DeclaredApp>) {
        let capabilities = notifications::Capabilities::new(CapabilitySupport::Unsupported);
        notifications::install_host(capabilities, NoNotifications);
    }

    /// Installs what answers `incular_platform::background`, before the first
    /// window opens. Tasks are kept under `id`, the app's in `Incular.toml`, and
    /// run while the application does. Without an id they are forgotten when it
    /// ends.
    fn install_background(&self, id: Option<&str>) {
        #[cfg(not(target_arch = "wasm32"))]
        crate::background::install(id, None);
        // A page has no files. `incular-web` brings its own.
        #[cfg(target_arch = "wasm32")]
        let _ = id;
    }

    /// Installs what answers `incular_platform::links`, before the first window
    /// opens. `declared` holds the schemes of the app on systems that need to
    /// be told at run time.
    fn install_links(&self, _declared: Option<&DeclaredLinks>) {
        let capabilities =
            Capabilities::new(CapabilitySupport::Unsupported, CapabilitySupport::Supported);
        links::install_host(capabilities, |_, reply| {
            reply.send(Err(DeviceError::Unsupported));
        });
        incular_platform::web_auth::install_host(|session| {
            session.finish(Err(DeviceError::Unsupported));
        });
    }

    /// Installs what answers `incular_platform::screen`, before the first
    /// window opens.
    fn install_screen(&self) {
        let capabilities = screen::Capabilities::new(CapabilitySupport::Unsupported);
        screen::install_host(
            capabilities,
            |reply| reply.send(Err(DeviceError::Unsupported)),
            || {},
        );
    }

    /// Installs what answers `incular_platform::haptics`, before the first
    /// window opens. Windows and Linux have no such feedback for apps.
    fn install_haptics(&self) {
        let capabilities = haptics::Capabilities::new(CapabilitySupport::Unsupported);
        haptics::install_host(capabilities, |_, reply| {
            reply.send(Err(DeviceError::Unsupported));
        });
    }

    /// Installs what answers `incular_platform::share`, before the first window
    /// opens.
    fn install_share(&self) {
        let unsupported = CapabilitySupport::Unsupported;
        share::install_host(
            share::Capabilities::new(unsupported, unsupported),
            |_, reply| reply.send(Err(DeviceError::Unsupported)),
        );
    }

    /// Installs what answers `incular_platform::network`, before the first
    /// window opens.
    fn install_network(&self) {
        network::install_host(
            network::Capabilities::new(CapabilitySupport::Unsupported),
            || Err(DeviceError::Unsupported),
        );
    }

    /// Installs what answers `incular_platform`'s `icon_shortcuts`, `badge` and
    /// `store_review`, before the first window opens.
    fn install_icon_services(&self, _application: &Application) {
        icon_shortcuts::install_unsupported();
        badge::install_unsupported();
        store_review::install_unsupported();
    }

    /// Adjusts attributes for an application window before it is created,
    /// for example to bind a browser canvas. Transient popups use
    /// [`Self::configure_transient_attributes`] instead.
    fn configure_window_attributes(&self, attributes: WindowAttributes) -> WindowAttributes {
        attributes
    }

    /// What happened last to the drawing context of a window since the
    /// previous call, on platforms that take contexts away and announce it
    /// outside the graphics API: browsers do with WebGL.
    fn take_gpu_context_change(&self) -> Option<crate::GpuContextChange> {
        None
    }

    /// Drains one coalesced native settings-change notification. A `true`
    /// result means the shell should acquire one new complete preference
    /// snapshot. The snapshot itself is deliberately separate so native
    /// callbacks never mutate Incular runtime state across an FFI stack.
    fn take_system_environment_change(&self) -> bool {
        false
    }

    /// Whether the displays, their work areas or their scale may have changed
    /// since the last call. A backend told about such changes returns false
    /// between them, which spares the shell asking the system for every
    /// display each time the event loop turns.
    fn take_display_change(&self) -> bool {
        true
    }

    /// Whether the system wants to end the application, asked once per turn of
    /// the event loop. `ask` says that the application has a say in it, and
    /// must be asked before the system goes ahead.
    fn take_exit_request(&self, ask: bool) -> bool {
        let _ = ask;
        false
    }

    /// Drains transitions Flutter has no state for, such as the computer going
    /// to sleep. Whether the application is in use comes from
    /// [`Self::app_lifecycle_state`].
    fn take_application_lifecycle_events(&self) -> Vec<PlatformLifecycle> {
        Vec::new()
    }

    /// Installs delivery for native application activations which do not
    /// belong to any Winit window input stream (for example AppKit open-URL,
    /// open-file, and reopen callbacks). Implementations must invoke `deliver`
    /// only with normalized, native-handle-free values; the desktop shell then
    /// re-enters runtime state through its Winit user-event queue.
    fn start_application_activation_watch(
        &self,
        _deliver: Arc<dyn Fn(ApplicationActivation) + Send + Sync>,
    ) {
    }

    /// Returns the application-scoped tray, notification and taskbar backend.
    /// The default backend reports these operations as unsupported.
    fn application_shell(&self) -> &dyn DesktopApplicationShellServices {
        &DefaultDesktopPlatformServices
    }

    /// Win32 posts some native input details only to the application message
    /// queue. The facade may install a Winit message hook that records them
    /// into its own thread-safe provider state. Messages Windows sends rather
    /// than posts, such as activation and power changes, never reach the hook.
    /// The shared shell still owns the event loop and never interprets Win32
    /// payloads itself.
    #[cfg(target_os = "windows")]
    fn windows_message_hook(
        &self,
    ) -> Option<Box<dyn FnMut(*const std::ffi::c_void) -> bool + 'static>> {
        None
    }

    /// Installs a native pen callback for backends whose Winit version
    /// cannot express pen identity, hover and cancellation. The callback
    /// queues plain data on the host event loop. Other backends continue to
    /// use the per-contact take_native_pointer_sample enrichment hook.
    fn start_native_pen_input(&self, _deliver: crate::NativePenSink) {}

    /// Registers one owned surface. A facade can report an unavailable
    /// native capture here; None preserves its existing capability.
    fn register_native_pen_window(&self, _window: &Window) -> Option<CapabilitySupport> {
        None
    }

    fn unregister_native_pen_window(&self, _window: &Window) {}

    /// Clears backend capture on focus loss/disable before the shared state
    /// sends cancellation and exit for its active pen sessions.
    fn reset_native_pen_window(&self, _window: &Window) {}

    /// Start an owned, verifiable mouse lock. None retains Winit's native
    /// cursor-grab command. Browser/AppKit facades supply scoped motion
    /// callbacks rather than consuming global device motion.
    fn begin_mouse_look(
        &self,
        _window: &Window,
        _sink: crate::NativeMouseLookSink,
    ) -> Option<Result<crate::NativeMouseLookStart, PlatformOperationError>> {
        None
    }

    /// Release only a lock owned by this window. None uses Winit.
    fn end_mouse_look(&self, _window: &Window) -> Option<crate::NativeMouseLookEnd> {
        None
    }

    /// True only while the facade can verify the native lock for this window.
    fn mouse_look_active(&self, _window: &Window) -> bool {
        false
    }

    /// Registers a confirmed native gesture source for this owned window.
    /// None leaves the existing Winit capability unchanged; Some reports
    /// whether the native registration succeeded for this window.
    fn install_native_trackpad(
        &self,
        _window: &Window,
        _sink: NativeTrackpadSink,
    ) -> Option<CapabilitySupport> {
        None
    }

    fn uninstall_native_trackpad(&self, _window: &Window) {}

    /// Drains native metadata captured for one Winit pointer contact. This is
    /// intentionally a pull on the event-loop thread: native message hooks only
    /// record POD data and never mutate runtime/widget state across FFI.
    fn take_native_pointer_sample(&self, _pointer: u64) -> Option<NativePointerSample> {
        None
    }

    /// Whether this facade can pair Winit's file-transfer payload events with a
    /// trustworthy current client-space pointer position for hit testing.
    fn external_file_drag_support(&self, _system: NativeWindowSystem) -> CapabilitySupport {
        CapabilitySupport::Unsupported
    }

    /// Current client-space pointer position in physical pixels while a native
    /// external drag is active. Winit's file events do not carry coordinates,
    /// so supported facades must query their native window system directly.
    fn external_drag_position(
        &self,
        _system: NativeWindowSystem,
        _window: &Window,
    ) -> Option<PhysicalPosition<f64>> {
        None
    }

    /// Returns the application-scoped native menu delegate. The shared desktop
    /// shell captures this once for the runner lifetime and binds retained
    /// `PlatformMenuBar` owners to it as windows mount/rebuild.
    fn platform_menu_delegate(&self) -> Rc<dyn PlatformMenuDelegate> {
        Rc::new(NoopPlatformMenuDelegate)
    }

    /// Registers one native top-level window with the application-menu
    /// backend. Windows may need an HMENU per HWND; macOS ignores this because
    /// its main menu is application-global.
    fn register_platform_menu_window(
        &self,
        _system: NativeWindowSystem,
        _window: &Window,
    ) -> PlatformOperationResult {
        Ok(())
    }

    fn unregister_platform_menu_window(&self, _system: NativeWindowSystem, _window: &Window) {}

    /// What keeps this native window out of screenshots and recordings. Unless
    /// overridden, nothing does.
    fn content_sensitivity_backend(
        &self,
        _window: &Arc<Window>,
    ) -> Box<dyn ContentSensitivityBackend> {
        Box::new(NoopContentSensitivityBackend)
    }

    /// Returns the operating system's alert for this native window, if supported.
    /// This callback runs on the UI thread. Click and Tick are not desktop sounds.
    fn window_system_alert(&self, _window: &Arc<Window>) -> Option<Box<dyn Fn()>> {
        None
    }

    /// Clipboard for a new application window. `None` uses the host's own
    /// clipboard; a browser host supplies the page clipboard.
    fn window_clipboard(&self) -> Option<Box<dyn incular_platform::Clipboard>> {
        None
    }

    /// A browser host can expose canvas selections to its native context menu.
    fn window_browser_selection(
        &self,
        _window: &Arc<Window>,
    ) -> Option<Box<dyn incular_platform::BrowserSelection>> {
        None
    }

    /// Installs a host that can hand Tab traversal back to its embedding UI.
    fn install_keyboard_traversal(&self, _window: &Arc<Window>) {}

    /// A Tab at a retained route edge released focus to the native host.
    fn release_keyboard_traversal(&self, _window: &Window) {}

    /// An application window is live. `title` is its requested title, which
    /// some backends (browsers) cannot report back through Winit.
    fn window_created(&self, _window: &Window, _title: &str) {}

    /// A web surface's render attempt presented or failed terminally.
    /// Deferred scenes and retriable surface skips have not settled yet.
    #[cfg(target_arch = "wasm32")]
    fn window_render_settled(&self, _window: &Window) {}

    /// An application window could not open: the browser gave it no surface or
    /// no renderer. The error is in the page's console already.
    #[cfg(target_arch = "wasm32")]
    fn window_failed(&self) {}

    /// The application changed a window's title.
    fn window_title_changed(&self, _window: &Window, _title: &str) {}

    /// An application window is about to be dropped.
    fn window_destroyed(&self, _window: &Window) {}

    /// Applies a text-input command for `window` and returns `true`, or
    /// returns `false` to let the host use Winit's IME API. Browsers have no
    /// Winit IME and edit through a page element instead.
    fn apply_text_input_command(
        &self,
        _window: &Window,
        _command: &incular_platform::TextInputCommand,
    ) -> bool {
        false
    }

    /// Applies a platform undo manager command (Flutter's `UndoManager`
    /// channel) to the system undo state for `window`. Desktop systems have
    /// none Flutter drives, so the default drops it.
    fn apply_undo_manager_command(
        &self,
        _window: &Window,
        _command: &incular_platform::UndoManagerCommand,
    ) {
    }

    /// How this host composites platform views. The shared host shows none
    /// by itself, so the default is
    /// [`incular_platform::PlatformViewCompositing::Unsupported`].
    fn platform_view_compositing(&self) -> incular_platform::PlatformViewCompositing {
        incular_platform::PlatformViewCompositing::Unsupported
    }

    /// Applies a platform view command (Flutter's `flutter/platform_views`
    /// channel) for `window`: creates, places, forwards pointers to or
    /// disposes a native view. A WGPU surface cannot composite native views
    /// into its own output, so a host that supports them places them above
    /// it. The default drops every command.
    fn apply_platform_view_command(
        &self,
        _window: &Window,
        _command: &incular_platform::PlatformViewCommand,
    ) {
    }

    /// Applies a platform view command, optionally returning a synchronous
    /// host acknowledgement. Existing adapters can keep the one-way hook.
    ///
    /// The default of a host whose [`Self::platform_view_compositing`] is
    /// [`incular_platform::PlatformViewCompositing::Unsupported`] refuses
    /// every creation, so the app learns why the view's area stays empty.
    fn apply_platform_view_command_with_reply(
        &self,
        window: &Window,
        command: &incular_platform::PlatformViewCommand,
    ) -> Option<incular_platform::PlatformViewHostEvent> {
        self.apply_platform_view_command(window, command);
        match self.platform_view_compositing() {
            incular_platform::PlatformViewCompositing::Unsupported => {
                command.unsupported_on(match std::env::consts::OS {
                    "windows" => "Windows",
                    "linux" => "Linux",
                    other => other,
                })
            }
            incular_platform::PlatformViewCompositing::AboveSurface => None,
        }
    }

    /// Text input that arrived outside Winit, in order, for the windows it
    /// targets. The service wakes the host through its environment watch.
    fn take_text_input_events(&self) -> Vec<(winit::window::WindowId, incular_core::InputEvent)> {
        Vec::new()
    }

    /// Text events which retain their platform connection identity through
    /// the event-loop queue. Legacy ownerless input uses the method above.
    fn take_routed_text_input_events(
        &self,
    ) -> Vec<(winit::window::WindowId, incular_platform::PlatformEvent)> {
        Vec::new()
    }

    /// Discrete scroll/scale signals captured outside Winit. The facade
    /// prevents duplicate Winit delivery and wakes the host when it enqueues
    /// samples. Native adapters without such metadata retain their usual
    /// Winit wheel events.
    fn take_pointer_scroll_events(
        &self,
    ) -> Vec<(winit::window::WindowId, incular_core::PointerScrollEvent)> {
        Vec::new()
    }

    /// Receives a window's semantics while the services present them
    /// (after [`DesktopSemanticsEvent::Enable`]). Platforms without an
    /// AccessKit adapter, such as a browser page, render these themselves.
    fn publish_semantics(
        &self,
        _window: &Window,
        _update: incular_accessibility::MobileAccessibilityUpdate,
    ) {
    }

    /// Makes a screen reader say something. AccessKit does it where it has an
    /// adapter.
    fn announce(&self, _window: &Window, _announcement: &SemanticsAnnouncement) {}

    /// Semantics requests that arrived outside Winit, in order, for the
    /// windows they target. The service wakes the host through its
    /// environment watch.
    fn take_semantics_events(&self) -> Vec<(winit::window::WindowId, DesktopSemanticsEvent)> {
        Vec::new()
    }

    /// Modifiers held during the keyboard event being delivered, for
    /// backends whose `ModifiersChanged` arrives after the key it applies to
    /// (browsers). `None` trusts `ModifiersChanged` ordering.
    fn keyboard_event_modifiers(&self) -> Option<winit::keyboard::ModifiersState> {
        None
    }

    /// Drains native menu events captured in OS callbacks. Implementations
    /// queue rather than execute Rust callbacks across an FFI stack frame.
    fn flush_platform_menu_events(&self) {}

    /// Whether dropping a Winit window only schedules native destruction and
    /// therefore requires observing `WindowEvent::Destroyed` before the event
    /// loop may terminate. This is a native lifecycle contract, not a timing
    /// heuristic: Win32 Winit posts an internal destroy message from `Drop`.
    fn wait_for_destroyed_event_after_window_drop(&self, _system: NativeWindowSystem) -> bool {
        false
    }

    fn work_area_support(&self, _system: NativeWindowSystem) -> CapabilitySupport {
        CapabilitySupport::Unsupported
    }

    fn work_area(&self, _monitor: &MonitorHandle) -> Option<PhysicalScreenRect> {
        None
    }

    fn transient_support(
        &self,
        system: NativeWindowSystem,
        _role: TransientRole,
    ) -> CapabilitySupport {
        #[cfg(target_os = "linux")]
        if system == NativeWindowSystem::X11 {
            return CapabilitySupport::Supported;
        }
        let _ = system;
        CapabilitySupport::Unsupported
    }

    fn configure_transient_attributes(
        &self,
        system: NativeWindowSystem,
        _parent: &Window,
        role: TransientRole,
        attributes: WindowAttributes,
    ) -> WindowAttributes {
        #[cfg(target_os = "linux")]
        if system == NativeWindowSystem::X11 {
            use winit::platform::x11::{WindowAttributesExtX11, WindowType};

            let window_type = match role {
                TransientRole::Menu => WindowType::DropdownMenu,
                TransientRole::ContextMenu | TransientRole::Popover => WindowType::PopupMenu,
                TransientRole::ComboBox => WindowType::Combo,
                TransientRole::Tooltip => WindowType::Tooltip,
            };
            return attributes
                .with_override_redirect(true)
                .with_x11_window_type(vec![window_type]);
        }
        let _ = (system, role);
        attributes
    }

    fn attach_transient(
        &self,
        _system: NativeWindowSystem,
        _parent: &Window,
        _popup: &Window,
        _role: TransientRole,
    ) -> PlatformOperationResult {
        Ok(())
    }

    /// Makes an already-created transient visible using the platform's
    /// non-activating popup semantics when available. The shared desktop shell
    /// deliberately creates hosts hidden so native relationship/style setup is
    /// complete before the first visible frame.
    fn show_transient(
        &self,
        _system: NativeWindowSystem,
        popup: &Window,
        _role: TransientRole,
    ) -> PlatformOperationResult {
        popup.set_visible(true);
        Ok(())
    }

    fn detach_transient(
        &self,
        _system: NativeWindowSystem,
        _parent: &Window,
        _popup: &Window,
        _role: TransientRole,
    ) {
    }

    /// Prepares a dialog, satellite, tooltip or popup before its native
    /// window exists. Only a dialog can come without a parent.
    fn configure_owned_attributes(
        &self,
        system: NativeWindowSystem,
        parent: Option<&Window>,
        kind: WindowKind,
        attributes: WindowAttributes,
    ) -> WindowAttributes {
        if let (Some(role), Some(parent)) = (transient_role(kind), parent) {
            return self.configure_transient_attributes(system, parent, role, attributes);
        }
        #[cfg(target_os = "linux")]
        if system == NativeWindowSystem::X11 {
            use winit::platform::x11::{WindowAttributesExtX11, WindowType};

            return match kind {
                WindowKind::Dialog => attributes.with_x11_window_type(vec![WindowType::Dialog]),
                WindowKind::Satellite => attributes.with_x11_window_type(vec![WindowType::Utility]),
                _ => attributes,
            };
        }
        attributes
    }

    /// Finishes the native look of a dialog, whose parent is optional.
    fn style_dialog(&self, _parent: Option<&Window>, _dialog: &Window) -> PlatformOperationResult {
        Ok(())
    }

    /// Ties an existing window to its parent, so that it stays above it.
    fn attach_owned(
        &self,
        system: NativeWindowSystem,
        parent: &Window,
        child: &Window,
        kind: WindowKind,
    ) -> PlatformOperationResult {
        match transient_role(kind) {
            Some(role) => self.attach_transient(system, parent, child, role),
            None => Ok(()),
        }
    }

    fn set_owned_visible(
        &self,
        system: NativeWindowSystem,
        _parent: &Window,
        child: &Window,
        kind: WindowKind,
        visible: bool,
    ) -> PlatformOperationResult {
        match transient_role(kind) {
            Some(role) if visible => self.show_transient(system, child, role),
            _ => {
                child.set_visible(visible);
                Ok(())
            }
        }
    }

    /// Undoes [`Self::attach_owned`], before the window closes or moves to
    /// another parent.
    fn detach_owned(
        &self,
        system: NativeWindowSystem,
        parent: &Window,
        child: &Window,
        kind: WindowKind,
    ) {
        if let Some(role) = transient_role(kind) {
            self.detach_transient(system, parent, child, role);
        }
    }

    /// Whether the system may activate a window. The runtime already drops
    /// a blocked window's input; this makes the system agree, with its own
    /// cue when the user clicks the window.
    fn set_window_enabled(&self, _window: &Window, _enabled: bool) {}
}

/// The transient role of a window that never takes the native focus.
#[must_use]
pub fn transient_role(kind: WindowKind) -> Option<TransientRole> {
    match kind {
        WindowKind::Tooltip => Some(TransientRole::Tooltip),
        WindowKind::Popup => Some(TransientRole::ContextMenu),
        WindowKind::Regular | WindowKind::Dialog | WindowKind::Satellite => None,
    }
}

/// Binds a window's system sounds to a desktop alert. Flutter ignores
/// `Click` and `Tick` on desktop, so only `Alert` reaches `alert`; keeping
/// this policy in the shared host prevents individual desktop shells from
/// substituting sounds.
pub fn bind_desktop_system_alert(
    sound: &incular_platform::SystemSound,
    alert: impl Fn() + 'static,
) {
    sound.bind_host(move |effect| {
        if effect == incular_platform::SystemSoundType::Alert {
            alert();
        }
    });
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DefaultDesktopPlatformServices;

impl DesktopPlatformServices for DefaultDesktopPlatformServices {}

struct NoNotifications;

impl NotificationHost for NoNotifications {
    fn show(&self, _notification: Notification, reply: DeviceReply<()>) {
        reply.send(Err(DeviceError::Unsupported));
    }

    fn cancel(&self, _id: Option<String>, reply: DeviceReply<()>) {
        // Nothing shows.
        reply.send(Ok(()));
    }
}

/// Application-scoped native resources, independent of window/input services.
/// Methods run on the desktop event-loop thread. Implementations own native
/// resource teardown and deliver normalized callbacks through the supplied sinks.
pub trait DesktopApplicationShellServices {
    /// Publishes application-shell capabilities owned by the OS facade.
    ///
    /// The shared desktop runner only coordinates requests. Native tray/status
    /// items and taskbar/Dock resources stay in the platform crate so their lifetime and thread-affinity rules do not leak into
    /// `incular-desktop`.
    fn refine_application_shell_capabilities(
        &self,
        _system: NativeWindowSystem,
        capabilities: &mut PlatformCapabilities,
    ) {
        let unsupported = CapabilitySupport::Unsupported;
        let services = &mut capabilities.application_services;
        services.tray_or_status_item = unsupported;
        services.taskbar_progress = unsupported;
        services.application_badge = unsupported;
        services.taskbar_overlay_icon = unsupported;
    }

    /// Installs the normalized native-event delivery path for application-shell
    /// resources. OS callbacks must never call runtime-owned callbacks directly;
    /// they emit stable IDs here and the desktop event loop performs dispatch.
    fn start_application_shell_watch(&self, _deliver: crate::ShellEventSink) {}

    /// Applies one application-shell request on the native event-loop thread.
    ///
    /// OS implementations own all native resources created by this operation.
    /// The default implementation is deliberately strict so a bare
    /// `incular-desktop` runner cannot silently fake a platform integration.
    fn apply_application_shell_request(
        &self,
        _system: NativeWindowSystem,
        request: NativeApplicationShellRequest,
        _target_window: Option<&Window>,
    ) -> Result<(), ApplicationShellError> {
        Err(ApplicationShellError::Unsupported(
            request.operation.required_feature(),
        ))
    }
}

impl DesktopApplicationShellServices for DefaultDesktopPlatformServices {}

/// A semantics request from platform services that present semantics
/// themselves.
#[derive(Clone, Debug, PartialEq)]
pub enum DesktopSemanticsEvent {
    /// An assistive technology wants the window's semantics.
    Enable,
    /// An assistive technology invoked `action` on a published node.
    Action {
        native_id: u64,
        action: incular_accessibility::SemanticAction,
    },
}
