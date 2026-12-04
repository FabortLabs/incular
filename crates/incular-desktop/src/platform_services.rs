use incular_config::TransientRole;
use incular_platform::{
    ApplicationActivation, ApplicationShellError, CapabilitySupport, NativePointerSample,
    NativeWindowSystem, PhysicalScreenRect, PlatformCapabilities, PlatformLifecycle,
    PlatformOperationResult, SystemEnvironmentPreferences,
};
#[cfg(not(target_arch = "wasm32"))]
use incular_runtime::TokioHandle;
use incular_runtime::{
    NativeApplicationShellApplyResult, NativeApplicationShellCompletion,
    NativeApplicationShellRequest,
};
use incular_widgets::{NoopPlatformMenuDelegate, PlatformMenuDelegate};
use std::{rc::Rc, sync::Arc};
use winit::{
    dpi::PhysicalPosition,
    monitor::MonitorHandle,
    window::{Window, WindowAttributes},
};

/// Narrow seam for desktop semantics Winit intentionally does not expose as a
/// portable contract.
///
/// The shared shell still owns window/event/GPU lifecycle. OS facade crates use
/// this trait only for information or native relationship semantics that would
/// otherwise require leaking HWND/NSWindow/X11 details into `incular-desktop`.
pub trait DesktopPlatformServices {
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

    /// Native foreground/application-active state when the OS exposes one.
    /// `None` means unsupported and must not be replaced by a focus heuristic.
    fn application_active(&self) -> Option<bool> {
        None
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

    /// Adjusts attributes for an application window before it is created,
    /// for example to bind a browser canvas. Transient popups use
    /// [`Self::configure_transient_attributes`] instead.
    fn configure_window_attributes(&self, attributes: WindowAttributes) -> WindowAttributes {
        attributes
    }

    /// Drains one coalesced native settings-change notification. A `true`
    /// result means the shell should acquire one new complete preference
    /// snapshot. The snapshot itself is deliberately separate so native
    /// callbacks never mutate Incular runtime state across an FFI stack.
    fn take_system_environment_change(&self) -> bool {
        false
    }

    /// Drains genuine application lifecycle/activity transitions captured by
    /// the OS facade. Per-window focus is intentionally not accepted here.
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

    /// Win32 exposes several relevant preference/lifecycle notifications only
    /// on the application message queue. The facade may install a Winit message
    /// hook that records those events into its own thread-safe provider state.
    /// The shared shell still owns the event loop and never interprets Win32
    /// payloads itself.
    #[cfg(target_os = "windows")]
    fn windows_message_hook(
        &self,
    ) -> Option<Box<dyn FnMut(*const std::ffi::c_void) -> bool + 'static>> {
        None
    }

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

    /// How this host composites platform views. The shared host has no
    /// native view support on any platform, so the default is
    /// [`incular_platform::PlatformViewCompositing::Unsupported`].
    fn platform_view_compositing(&self) -> incular_platform::PlatformViewCompositing {
        incular_platform::PlatformViewCompositing::Unsupported
    }

    /// Applies a platform view command (Flutter's `flutter/platform_views`
    /// channel) for `window`: creates, places, forwards pointers to or
    /// disposes a native view. A WGPU surface cannot composite native views
    /// into its own output, so a host that supports them places them above
    /// it. The default drops every command and the view's area stays empty.
    fn apply_platform_view_command(
        &self,
        _window: &Window,
        _command: &incular_platform::PlatformViewCommand,
    ) {
    }

    /// Applies a platform view command, optionally returning a synchronous
    /// host acknowledgement. Existing adapters can keep the one-way hook.
    fn apply_platform_view_command_with_reply(
        &self,
        window: &Window,
        command: &incular_platform::PlatformViewCommand,
    ) -> Option<incular_platform::PlatformViewHostEvent> {
        self.apply_platform_view_command(window, command);
        None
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

    /// Receives a window's semantics while the services present them
    /// (after [`DesktopSemanticsEvent::Enable`]). Platforms without an
    /// AccessKit adapter, such as a browser page, render these themselves.
    fn publish_semantics(
        &self,
        _window: &Window,
        _update: incular_accessibility::MobileAccessibilityUpdate,
    ) {
    }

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
}

// Flutter ignores Click and Tick on desktop. Keeping this policy in the
// shared runner prevents individual desktop adapters from substituting sounds.
pub(crate) fn bind_desktop_system_alert(
    sound: &incular_platform::SystemSound,
    alert: impl Fn() + 'static,
) {
    sound.bind_host(move |effect| {
        if effect == incular_platform::SystemSoundType::Alert {
            alert();
        }
    });
}

#[cfg(test)]
mod desktop_system_alert_tests {
    use super::bind_desktop_system_alert;
    use incular_platform::{
        SystemSoundType::{Alert, Click, Tick},
        WindowOptions,
    };
    use incular_runtime::Application;
    use incular_widgets::SizedBox;
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn desktop_alerts_are_window_local_and_close_unbinds_only_the_closed_host() {
        let mut application = Application::new(|_| SizedBox::new().into()).unwrap();
        let primary = application.primary_window();
        let other = application
            .open_window(WindowOptions::new("other"), SizedBox::new().into())
            .unwrap();
        let sound = application.window_system_sound(primary).unwrap();
        let other_sound = application.window_system_sound(other.id()).unwrap();
        let alerts = Rc::new(Cell::new(0));
        let other_alerts = Rc::new(Cell::new(0));
        for (sound, count) in [(&sound, &alerts), (&other_sound, &other_alerts)] {
            bind_desktop_system_alert(sound, {
                let count = count.clone();
                move || count.set(count.get() + 1)
            });
            sound.play(Click);
            sound.play(Tick);
            assert_eq!(count.get(), 0);
        }
        sound.play(Alert);
        assert_eq!((alerts.get(), other_alerts.get()), (1, 0));
        assert!(application.close_window(primary));
        sound.play(Alert); // A caller can retain its service after close.
        other_sound.play(Alert);
        assert_eq!((alerts.get(), other_alerts.get()), (1, 1));
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DefaultDesktopPlatformServices;

impl DesktopPlatformServices for DefaultDesktopPlatformServices {}

/// Application-scoped native resources, independent of window/input services.
/// Methods run on the desktop event-loop thread. Implementations own native
/// resource teardown and deliver normalized callbacks through the supplied sinks.
pub trait DesktopApplicationShellServices {
    /// Publishes application-shell capabilities owned by the OS facade.
    ///
    /// The shared desktop runner only coordinates requests. Native tray/status
    /// items, notifications, and taskbar/Dock resources stay in the platform
    /// crate so their lifetime and thread-affinity rules do not leak into
    /// `incular-desktop`.
    fn refine_application_shell_capabilities(
        &self,
        _system: NativeWindowSystem,
        capabilities: &mut PlatformCapabilities,
    ) {
        let unsupported = CapabilitySupport::Unsupported;
        let services = &mut capabilities.application_services;
        services.tray_or_status_item = unsupported;
        services.notifications = unsupported;
        services.notification_actions = unsupported;
        services.notification_update = unsupported;
        services.notification_dismiss = unsupported;
        services.taskbar_progress = unsupported;
        services.application_badge = unsupported;
        services.taskbar_overlay_icon = unsupported;
    }

    /// Installs the normalized native-event delivery path for application-shell
    /// resources. OS callbacks must never call runtime-owned callbacks directly;
    /// they emit stable IDs here and the desktop event loop performs dispatch.
    fn start_application_shell_watch(
        &self,
        _deliver: crate::ShellEventSink,
        _complete: Arc<dyn Fn(NativeApplicationShellCompletion) + Send + Sync>,
    ) {
    }

    /// Supplies any installed application identity required by the platform's
    /// notification system (for example a Windows AppUserModelID).
    fn set_application_shell_notification_identity(&self, _identity: Option<String>) {}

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
    ) -> NativeApplicationShellApplyResult {
        NativeApplicationShellApplyResult::Completed(Err(ApplicationShellError::Unsupported(
            request.operation.required_feature(),
        )))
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
