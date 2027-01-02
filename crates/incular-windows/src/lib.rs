//! Windows desktop adapter for Incular's shared desktop shell.

#[cfg(target_os = "windows")]
mod application_shell;
#[cfg(target_os = "windows")]
mod badge;
#[doc(hidden)]
pub mod badge_picture;
#[cfg(target_os = "windows")]
mod clipboard;
#[cfg(target_os = "windows")]
mod content_protection;
#[cfg(target_os = "windows")]
mod crash_reporter;
#[cfg(target_os = "windows")]
mod environment;
#[cfg(target_os = "windows")]
mod jump_list;
#[doc(hidden)]
pub mod link_command;
#[cfg(target_os = "windows")]
mod links;
#[cfg(all(feature = "media", target_os = "windows"))]
mod media;
#[cfg(target_os = "windows")]
mod mouse_look;
#[cfg(target_os = "windows")]
mod network;
#[cfg(target_os = "windows")]
mod notifications;
#[cfg(target_os = "windows")]
mod owned_windows;
#[cfg(target_os = "windows")]
mod permissions;
#[cfg(target_os = "windows")]
mod platform_menus;
#[cfg(target_os = "windows")]
mod pointer;
#[cfg(target_os = "windows")]
mod power;
#[cfg(target_os = "windows")]
mod resize;
#[cfg(target_os = "windows")]
mod screen;
#[cfg(target_os = "windows")]
mod share;
#[cfg(all(feature = "spell-check", target_os = "windows"))]
mod spell_check;
#[cfg(target_os = "windows")]
mod store_review;
#[cfg(target_os = "windows")]
mod system_listener;
#[doc(hidden)]
pub mod toast;
#[cfg(target_os = "windows")]
mod trackpad;
#[cfg(target_os = "windows")]
mod trackpad_state;

pub use incular_desktop::RunError;

/// Returns the static application-shell capability matrix advertised by the
/// Windows adapter for a concrete native window system.
#[doc(hidden)]
#[must_use]
#[cfg(target_os = "windows")]
pub fn application_shell_capabilities(
    system: incular_platform::NativeWindowSystem,
) -> incular_platform::ApplicationServiceCapabilities {
    let shell = application_shell::WindowsApplicationShell::default();
    let mut capabilities = incular_platform::PlatformCapabilities::default();
    shell.refine_capabilities(system, &mut capabilities);
    capabilities.application_services
}

/// Returns the advanced-input capability matrix after the Windows facade has
/// refined the shared desktop capabilities.
#[doc(hidden)]
#[must_use]
#[cfg(target_os = "windows")]
pub fn advanced_input_capabilities(
    system: incular_platform::NativeWindowSystem,
) -> incular_platform::AdvancedInputCapabilities {
    use incular_desktop::DesktopPlatformServices as _;

    let services = WindowsDesktopPlatformServices::default();
    let mut capabilities = incular_platform::PlatformCapabilities::unsupported();
    capabilities.advanced_input = incular_desktop::desktop_advanced_input_capabilities(system);
    services.refine_advanced_input_capabilities(system, &mut capabilities);
    capabilities.advanced_input
}

#[cfg(target_os = "windows")]
#[derive(Clone, Default)]
struct WindowsDesktopPlatformServices {
    resize: std::rc::Rc<resize::ResizeFlush>,
    application_shell: application_shell::WindowsApplicationShell,
    menus: std::rc::Rc<platform_menus::WindowsPlatformMenuDelegate>,
    environment: environment::WindowsEnvironmentState,
    pointer: pointer::WindowsPointerState,
    mouse_look: mouse_look::MouseLook,
}

#[cfg(target_os = "windows")]
impl incular_desktop::DesktopPlatformServices for WindowsDesktopPlatformServices {
    #[cfg(feature = "spell-check")]
    fn default_spell_check_provider(
        &self,
        spawner: incular_runtime::RuntimeSpawner,
    ) -> Option<incular_widgets::DefaultSpellCheckProvider> {
        Some(spell_check::provider(spawner))
    }

    fn flush_resize(&self, deadline: incular_core::time::Instant) {
        self.resize.wait_until(deadline);
    }

    fn align_resizes(
        &self,
        window: &winit::window::Window,
        gate: Option<&std::sync::Arc<incular_desktop::PresentGate>>,
    ) {
        resize::align(&self.resize, window, gate);
    }

    fn begin_mouse_look(
        &self,
        window: &winit::window::Window,
        _sink: incular_desktop::NativeMouseLookSink,
    ) -> Option<
        Result<incular_desktop::NativeMouseLookStart, incular_platform::PlatformOperationError>,
    > {
        Some(self.mouse_look.begin(window))
    }
    fn end_mouse_look(
        &self,
        window: &winit::window::Window,
    ) -> Option<incular_desktop::NativeMouseLookEnd> {
        Some(self.mouse_look.end(window))
    }
    fn mouse_look_active(&self, window: &winit::window::Window) -> bool {
        self.mouse_look.active(window)
    }
    fn application_shell(&self) -> &dyn incular_desktop::DesktopApplicationShellServices {
        self
    }
    fn content_sensitivity_backend(
        &self,
        window: &std::sync::Arc<winit::window::Window>,
    ) -> Box<dyn incular_platform::ContentSensitivityBackend> {
        content_protection::backend(window)
    }

    fn window_system_alert(
        &self,
        _window: &std::sync::Arc<winit::window::Window>,
    ) -> Option<Box<dyn Fn()>> {
        use windows_sys::Win32::{
            System::Diagnostics::Debug::MessageBeep, UI::WindowsAndMessaging::MB_OK,
        };
        Some(Box::new(|| {
            // SAFETY: MB_OK selects the system default alert without pointers.
            unsafe { MessageBeep(MB_OK) };
        }))
    }

    fn refine_advanced_input_capabilities(
        &self,
        system: incular_platform::NativeWindowSystem,
        capabilities: &mut incular_platform::PlatformCapabilities,
    ) {
        if system == incular_platform::NativeWindowSystem::Win32 {
            capabilities.advanced_input.relative_mouse_motion =
                incular_platform::CapabilitySupport::Supported;
        }
        capabilities.advanced_input.stylus =
            if system == incular_platform::NativeWindowSystem::Win32 {
                incular_platform::CapabilitySupport::Supported
            } else {
                incular_platform::CapabilitySupport::Unsupported
            };
        capabilities.advanced_input.trackpad_gestures = capabilities.advanced_input.stylus;
    }

    fn install_native_trackpad(
        &self,
        window: &winit::window::Window,
        sink: incular_desktop::NativeTrackpadSink,
    ) -> Option<incular_platform::CapabilitySupport> {
        Some(incular_platform::CapabilitySupport::from_supported(
            trackpad::install(window, sink),
        ))
    }

    fn uninstall_native_trackpad(&self, window: &winit::window::Window) {
        trackpad::uninstall(window);
    }

    #[cfg(feature = "media")]
    fn install_media_player(&self, dispatcher: incular_runtime::UiDispatcher) {
        media::install(dispatcher);
    }

    fn install_clipboard(&self) {
        clipboard::install();
    }

    fn install_permissions(&self) {
        permissions::install();
    }

    fn install_links(&self, declared: Option<&incular_platform::links::DeclaredLinks>) {
        links::install(declared);
        incular_platform::web_auth::install_host(incular_platform::web_auth::loopback::open);
    }

    fn install_screen(&self) {
        screen::install();
    }

    fn install_share(&self) {
        share::install();
    }

    fn install_network(&self) {
        network::install();
    }

    fn install_icon_services(&self, application: &incular_runtime::Application) {
        jump_list::install(
            application.declared_links(),
            application.declared_icon_shortcuts(),
        );
        badge::install();
        store_review::install();
    }

    fn install_notifications(&self, app: Option<&incular_platform::notifications::DeclaredApp>) {
        notifications::install(app);
    }

    fn install_background(&self, id: Option<&str>) {
        incular_desktop::install_background_host(id, Some(power::is_charging));
    }

    fn system_environment_preferences(&self) -> incular_platform::SystemEnvironmentPreferences {
        self.environment.preferences()
    }

    fn take_system_environment_change(&self) -> bool {
        self.environment.take_settings_change()
    }

    fn take_display_change(&self) -> bool {
        self.environment.take_display_change()
    }

    fn take_application_lifecycle_events(&self) -> Vec<incular_platform::PlatformLifecycle> {
        self.environment.take_lifecycle_events()
    }

    fn start_system_environment_watch(
        &self,
        _tokio: &dyn Fn() -> incular_runtime::TokioHandle,
        wake: std::sync::Arc<dyn Fn() + Send + Sync>,
    ) {
        self.environment.start_watch(wake);
    }

    fn windows_message_hook(
        &self,
    ) -> Option<Box<dyn FnMut(*const std::ffi::c_void) -> bool + 'static>> {
        Some(self.pointer.message_hook())
    }

    fn take_native_pointer_sample(
        &self,
        pointer: u64,
    ) -> Option<incular_platform::NativePointerSample> {
        self.pointer.take(pointer)
    }

    fn external_file_drag_support(
        &self,
        system: incular_platform::NativeWindowSystem,
    ) -> incular_platform::CapabilitySupport {
        if system == incular_platform::NativeWindowSystem::Win32 {
            incular_platform::CapabilitySupport::Supported
        } else {
            incular_platform::CapabilitySupport::Unsupported
        }
    }

    fn external_drag_position(
        &self,
        system: incular_platform::NativeWindowSystem,
        window: &winit::window::Window,
    ) -> Option<winit::dpi::PhysicalPosition<f64>> {
        if system != incular_platform::NativeWindowSystem::Win32 {
            return None;
        }
        use raw_window_handle::RawWindowHandle;
        use windows_sys::Win32::{
            Foundation::POINT, Graphics::Gdi::ScreenToClient, UI::WindowsAndMessaging::GetCursorPos,
        };

        let RawWindowHandle::Win32(handle) =
            incular_desktop::winit_adapter::raw_window_handles(window).window
        else {
            return None;
        };
        let mut point = POINT { x: 0, y: 0 };
        // SAFETY: `point` is writable and `handle.hwnd` is the live Winit HWND.
        if unsafe { GetCursorPos(&mut point) } == 0
            || unsafe { ScreenToClient(handle.hwnd.get(), &mut point) } == 0
        {
            return None;
        }
        Some(winit::dpi::PhysicalPosition::new(
            f64::from(point.x),
            f64::from(point.y),
        ))
    }

    fn platform_menu_delegate(&self) -> std::rc::Rc<dyn incular_widgets::PlatformMenuDelegate> {
        self.menus.clone()
    }

    fn register_platform_menu_window(
        &self,
        system: incular_platform::NativeWindowSystem,
        window: &winit::window::Window,
    ) -> incular_platform::PlatformOperationResult {
        if system != incular_platform::NativeWindowSystem::Win32 {
            return Ok(());
        }
        self.menus.register_window(window)
    }

    fn unregister_platform_menu_window(
        &self,
        system: incular_platform::NativeWindowSystem,
        window: &winit::window::Window,
    ) {
        if system == incular_platform::NativeWindowSystem::Win32 {
            self.menus.unregister_window(window);
        }
    }

    fn flush_platform_menu_events(&self) {
        self.menus.flush_events();
    }

    fn wait_for_destroyed_event_after_window_drop(
        &self,
        system: incular_platform::NativeWindowSystem,
    ) -> bool {
        system == incular_platform::NativeWindowSystem::Win32
    }

    fn work_area_support(
        &self,
        system: incular_platform::NativeWindowSystem,
    ) -> incular_platform::CapabilitySupport {
        if system == incular_platform::NativeWindowSystem::Win32 {
            incular_platform::CapabilitySupport::Supported
        } else {
            incular_platform::CapabilitySupport::Unsupported
        }
    }

    fn work_area(
        &self,
        monitor: &winit::monitor::MonitorHandle,
    ) -> Option<incular_platform::PhysicalScreenRect> {
        use windows_sys::Win32::{
            Foundation::RECT,
            Graphics::Gdi::{GetMonitorInfoW, MONITORINFO},
        };
        use winit::platform::windows::MonitorHandleExtWindows;

        let zero = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let mut info = MONITORINFO {
            cbSize: u32::try_from(std::mem::size_of::<MONITORINFO>()).ok()?,
            rcMonitor: zero,
            rcWork: zero,
            dwFlags: 0,
        };
        // SAFETY: `monitor.hmonitor()` is a live HMONITOR borrowed from Winit
        // and `info` is a correctly sized writable MONITORINFO for the duration
        // of the synchronous Win32 call.
        if unsafe { GetMonitorInfoW(monitor.hmonitor(), &mut info) } == 0 {
            return None;
        }
        let width = u32::try_from(info.rcWork.right.checked_sub(info.rcWork.left)?).ok()?;
        let height = u32::try_from(info.rcWork.bottom.checked_sub(info.rcWork.top)?).ok()?;
        Some(incular_platform::PhysicalScreenRect::new(
            info.rcWork.left,
            info.rcWork.top,
            width,
            height,
        ))
    }

    fn transient_support(
        &self,
        system: incular_platform::NativeWindowSystem,
        _role: incular_config::TransientRole,
    ) -> incular_platform::CapabilitySupport {
        if system == incular_platform::NativeWindowSystem::Win32 {
            incular_platform::CapabilitySupport::Supported
        } else {
            incular_platform::CapabilitySupport::Unsupported
        }
    }

    fn configure_transient_attributes(
        &self,
        system: incular_platform::NativeWindowSystem,
        parent: &winit::window::Window,
        _role: incular_config::TransientRole,
        attributes: winit::window::WindowAttributes,
    ) -> winit::window::WindowAttributes {
        if system != incular_platform::NativeWindowSystem::Win32 {
            return attributes;
        }
        use raw_window_handle::RawWindowHandle;
        use winit::platform::windows::WindowAttributesExtWindows;

        let RawWindowHandle::Win32(handle) =
            incular_desktop::winit_adapter::raw_window_handles(parent).window
        else {
            return attributes;
        };
        attributes
            .with_owner_window(handle.hwnd.get())
            .with_skip_taskbar(true)
            .with_active(false)
    }

    fn attach_transient(
        &self,
        system: incular_platform::NativeWindowSystem,
        parent: &winit::window::Window,
        popup: &winit::window::Window,
        _role: incular_config::TransientRole,
    ) -> incular_platform::PlatformOperationResult {
        if system != incular_platform::NativeWindowSystem::Win32 {
            return Ok(());
        }
        use raw_window_handle::RawWindowHandle;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GW_OWNER, GetWindow};

        let RawWindowHandle::Win32(parent_handle) =
            incular_desktop::winit_adapter::raw_window_handles(parent).window
        else {
            return Err(incular_platform::PlatformOperationError::unavailable());
        };
        let RawWindowHandle::Win32(popup_handle) =
            incular_desktop::winit_adapter::raw_window_handles(popup).window
        else {
            return Err(incular_platform::PlatformOperationError::unavailable());
        };
        // SAFETY: both HWNDs are live Winit windows on this event-loop thread.
        // Querying GW_OWNER does not retain or mutate either handle.
        if unsafe { GetWindow(popup_handle.hwnd.get(), GW_OWNER) } != parent_handle.hwnd.get() {
            return Err(incular_platform::PlatformOperationError::with_context(
                incular_platform::PlatformOperationErrorKind::NativeFailure,
                "Win32 transient window was not created with the requested owner",
            ));
        }
        Ok(())
    }

    fn show_transient(
        &self,
        system: incular_platform::NativeWindowSystem,
        popup: &winit::window::Window,
        _role: incular_config::TransientRole,
    ) -> incular_platform::PlatformOperationResult {
        if system != incular_platform::NativeWindowSystem::Win32 {
            popup.set_visible(true);
            return Ok(());
        }
        use raw_window_handle::RawWindowHandle;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, ShowWindow,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        };

        let RawWindowHandle::Win32(handle) =
            incular_desktop::winit_adapter::raw_window_handles(popup).window
        else {
            return Err(incular_platform::PlatformOperationError::unavailable());
        };
        let hwnd = handle.hwnd.get();
        // SAFETY: the HWND is owned by this live Winit window and every call is
        // synchronous on the window's event-loop thread. Showing first with
        // SW_SHOWNOACTIVATE avoids an activation edge; applying the persistent
        // NOACTIVATE/TOOLWINDOW styles afterwards prevents later mouse
        // activation and task-switcher participation. The desktop shell never
        // calls Winit's visibility mutator for this host after this point.
        unsafe {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let required = isize::try_from(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW)
                .expect("Win32 extended style flags fit isize");
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, current | required);
            let flags = SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER;
            if SetWindowPos(hwnd, 0, 0, 0, 0, 0, flags) == 0 {
                return Err(incular_platform::PlatformOperationError::with_context(
                    incular_platform::PlatformOperationErrorKind::NativeFailure,
                    "Win32 could not apply transient extended-window styles",
                ));
            }
            let applied = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            if applied & required != required {
                return Err(incular_platform::PlatformOperationError::with_context(
                    incular_platform::PlatformOperationErrorKind::NativeFailure,
                    "Win32 transient window is missing WS_EX_NOACTIVATE/WS_EX_TOOLWINDOW after native show",
                ));
            }
        }
        Ok(())
    }

    fn configure_owned_attributes(
        &self,
        system: incular_platform::NativeWindowSystem,
        parent: Option<&winit::window::Window>,
        kind: incular_platform::WindowKind,
        attributes: winit::window::WindowAttributes,
    ) -> winit::window::WindowAttributes {
        owned_windows::configure(self, system, parent, kind, attributes)
    }

    fn attach_owned(
        &self,
        system: incular_platform::NativeWindowSystem,
        parent: &winit::window::Window,
        child: &winit::window::Window,
        kind: incular_platform::WindowKind,
    ) -> incular_platform::PlatformOperationResult {
        owned_windows::attach(self, system, parent, child, kind)
    }

    fn style_dialog(
        &self,
        parent: Option<&winit::window::Window>,
        dialog: &winit::window::Window,
    ) -> incular_platform::PlatformOperationResult {
        owned_windows::style_dialog(parent, dialog)
    }

    fn set_owned_visible(
        &self,
        system: incular_platform::NativeWindowSystem,
        _parent: &winit::window::Window,
        child: &winit::window::Window,
        kind: incular_platform::WindowKind,
        visible: bool,
    ) -> incular_platform::PlatformOperationResult {
        owned_windows::set_visible(
            self,
            system,
            child,
            incular_desktop::transient_role(kind),
            visible,
        )
    }

    fn set_window_enabled(&self, window: &winit::window::Window, enabled: bool) {
        owned_windows::set_enabled(window, enabled);
    }
}

pub fn run_application(application: incular_runtime::Application) -> Result<(), RunError> {
    #[cfg(target_os = "windows")]
    let _crash_handler = crash_reporter::install();
    #[cfg(target_os = "windows")]
    {
        incular_desktop::run_application_with_services(
            application,
            WindowsDesktopPlatformServices::default(),
        )
    }
    #[cfg(not(target_os = "windows"))]
    incular_desktop::run_application(application)
}

pub fn run_window(
    runtime: incular_runtime::Runtime,
    on_action: impl FnMut(incular_widgets::internal::ActionId) + 'static,
) -> Result<(), RunError> {
    #[cfg(target_os = "windows")]
    let _crash_handler = crash_reporter::install();
    #[cfg(target_os = "windows")]
    {
        incular_desktop::run_window_with_services(
            runtime,
            on_action,
            WindowsDesktopPlatformServices::default(),
        )
    }
    #[cfg(not(target_os = "windows"))]
    incular_desktop::run_window(runtime, on_action)
}

#[cfg(feature = "devtools")]
pub use incular_desktop::{
    DevToolsLaunchMode, devtools_launch_mode_from, devtools_runner, devtools_ui_candidates,
};

#[cfg(target_os = "windows")]
impl incular_desktop::DesktopApplicationShellServices for WindowsDesktopPlatformServices {
    fn refine_application_shell_capabilities(
        &self,
        system: incular_platform::NativeWindowSystem,
        capabilities: &mut incular_platform::PlatformCapabilities,
    ) {
        self.application_shell
            .refine_capabilities(system, capabilities);
    }
    fn start_application_shell_watch(
        &self,
        deliver: std::sync::Arc<dyn Fn(incular_runtime::NativeApplicationShellEvent) + Send + Sync>,
    ) {
        self.application_shell.start_watch(deliver);
    }
    fn apply_application_shell_request(
        &self,
        system: incular_platform::NativeWindowSystem,
        request: incular_runtime::NativeApplicationShellRequest,
        target_window: Option<&winit::window::Window>,
    ) -> Result<(), incular_platform::ApplicationShellError> {
        self.application_shell.apply(system, request, target_window)
    }
}
