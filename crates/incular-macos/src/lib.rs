//! macOS desktop adapter for Incular's shared desktop shell.

#[cfg(all(feature = "spell-check", target_os = "macos"))]
mod spell_check;

#[cfg(target_os = "macos")]
mod activation;
#[cfg(target_os = "macos")]
mod application_shell;
#[cfg(target_os = "macos")]
mod background;
#[cfg(target_os = "macos")]
mod clipboard;
#[cfg(target_os = "macos")]
mod content_protection;
#[cfg(target_os = "macos")]
mod environment;
#[cfg(target_os = "macos")]
mod haptics;
#[cfg(target_os = "macos")]
mod icon;
#[cfg(target_os = "macos")]
mod inserted_text;
#[cfg(target_os = "macos")]
mod links;
#[cfg(target_os = "macos")]
mod mouse_look;
#[cfg(target_os = "macos")]
pub mod native_views;
#[cfg(target_os = "macos")]
mod owned_windows;
#[cfg(target_os = "macos")]
mod pen;
#[cfg(target_os = "macos")]
mod permissions;
#[cfg(target_os = "macos")]
mod platform_menus;
#[cfg(target_os = "macos")]
mod screen;
#[cfg(target_os = "macos")]
mod share;
#[cfg(target_os = "macos")]
mod termination;
#[cfg(target_os = "macos")]
mod text_input;

pub use incular_desktop::RunError;

/// Returns the static application-shell capability matrix advertised by the
/// macOS adapter for a concrete native window system.
#[doc(hidden)]
#[must_use]
#[cfg(target_os = "macos")]
pub fn application_shell_capabilities(
    system: incular_platform::NativeWindowSystem,
) -> incular_platform::ApplicationServiceCapabilities {
    let shell = application_shell::MacosApplicationShell::default();
    let mut capabilities = incular_platform::PlatformCapabilities::default();
    shell.refine_capabilities(system, &mut capabilities);
    capabilities.application_services
}

#[cfg(target_os = "macos")]
#[derive(Clone, Default)]
struct MacosDesktopPlatformServices {
    application_shell: application_shell::MacosApplicationShell,
    activation: activation::MacosActivationState,
    menus: std::rc::Rc<platform_menus::MacosPlatformMenuDelegate>,
    environment: environment::MacosEnvironmentState,
    native_views: native_views::WindowViews,
    pens: pen::Pens,
    mouse_look: mouse_look::MouseLook,
}

#[cfg(target_os = "macos")]
impl incular_desktop::DesktopPlatformServices for MacosDesktopPlatformServices {
    #[cfg(feature = "spell-check")]
    fn default_spell_check_provider(
        &self,
        spawner: incular_runtime::RuntimeSpawner,
    ) -> Option<incular_widgets::DefaultSpellCheckProvider> {
        Some(spell_check::provider(spawner))
    }

    fn refine_advanced_input_capabilities(
        &self,
        system: incular_platform::NativeWindowSystem,
        capabilities: &mut incular_platform::PlatformCapabilities,
    ) {
        if system == incular_platform::NativeWindowSystem::AppKit {
            capabilities.advanced_input.stylus = self.pens.support();
            capabilities.advanced_input.relative_mouse_motion =
                incular_platform::CapabilitySupport::Supported;
        }
    }

    fn start_native_pen_input(&self, deliver: incular_desktop::NativePenSink) {
        self.pens.start(deliver);
    }

    fn register_native_pen_window(
        &self,
        window: &winit::window::Window,
    ) -> Option<incular_platform::CapabilitySupport> {
        Some(self.pens.register(window))
    }

    fn unregister_native_pen_window(&self, window: &winit::window::Window) {
        self.pens.unregister(window.id());
    }

    fn reset_native_pen_window(&self, window: &winit::window::Window) {
        self.pens.reset(window.id());
    }

    fn begin_mouse_look(
        &self,
        window: &winit::window::Window,
        sink: incular_desktop::NativeMouseLookSink,
    ) -> Option<
        Result<incular_desktop::NativeMouseLookStart, incular_platform::PlatformOperationError>,
    > {
        Some(self.mouse_look.begin(window, sink))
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
        Some(Box::new(|| {
            objc2_app_kit::NSBeep();
        }))
    }

    fn platform_view_compositing(&self) -> incular_platform::PlatformViewCompositing {
        incular_platform::PlatformViewCompositing::AboveSurface
    }

    fn apply_platform_view_command_with_reply(
        &self,
        window: &winit::window::Window,
        command: &incular_platform::PlatformViewCommand,
    ) -> Option<incular_platform::PlatformViewHostEvent> {
        self.native_views.apply(window, command)
    }

    fn window_destroyed(&self, window: &winit::window::Window) {
        self.native_views.window_destroyed(window);
        text_input::window_destroyed(window);
    }

    /// Winit applies every command; this only learns where text can go.
    fn apply_text_input_command(
        &self,
        window: &winit::window::Window,
        command: &incular_platform::TextInputCommand,
    ) -> bool {
        if matches!(
            command,
            incular_platform::TextInputCommand::SetClient { .. }
        ) {
            text_input::observe(window);
        }
        false
    }

    fn take_text_input_events(&self) -> Vec<(winit::window::WindowId, incular_core::InputEvent)> {
        text_input::take_events()
    }

    fn system_environment_preferences(&self) -> incular_platform::SystemEnvironmentPreferences {
        self.environment.preferences()
    }

    fn app_lifecycle_state(
        &self,
        visible: bool,
        focused: bool,
    ) -> Option<incular_platform::AppLifecycleState> {
        let active = self.environment.application_active().unwrap_or(focused);
        Some(incular_platform::AppLifecycleState::for_windows(
            visible, active,
        ))
    }

    fn start_system_environment_watch(
        &self,
        _tokio: &dyn Fn() -> incular_runtime::TokioHandle,
        wake: std::sync::Arc<dyn Fn() + Send + Sync>,
    ) {
        termination::install(wake.clone());
        text_input::start_watch(wake.clone());
        self.environment.start_watch(wake);
    }

    #[cfg(feature = "media")]
    fn install_media_player(&self, dispatcher: incular_runtime::UiDispatcher) {
        incular_host::install_media_player(move || dispatcher.dispatch(|_| ()));
    }

    fn install_clipboard(&self) {
        clipboard::install();
    }

    fn install_permissions(&self) {
        incular_host::install_permissions(permissions::open_settings);
    }

    fn install_links(&self, _declared: Option<&incular_platform::links::DeclaredLinks>) {
        links::install();
        incular_platform::web_auth::install_host(|session| {
            incular_platform::device::post_to_ui_thread(move || {
                let Some(mtm) = objc2_foundation::MainThreadMarker::new() else {
                    session.finish(Err(incular_platform::device::DeviceError::Unavailable));
                    return;
                };
                let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
                if let Some(window) = app.keyWindow().or_else(|| app.mainWindow()) {
                    incular_platform::web_auth::apple::open(
                        session,
                        objc2::rc::Retained::into_super(window).into_super(),
                        mtm,
                    );
                } else {
                    session.finish(Err(incular_platform::device::DeviceError::Unavailable));
                }
            });
        });
    }

    fn install_screen(&self) {
        screen::install();
    }

    fn install_haptics(&self) {
        haptics::install();
    }

    fn install_share(&self) {
        share::install();
    }

    fn install_network(&self) {
        incular_host::install_network();
    }

    fn install_icon_services(&self, application: &incular_runtime::Application) {
        icon::install(application.declared_icon_shortcuts());
    }

    fn install_notifications(&self, _app: Option<&incular_platform::notifications::DeclaredApp>) {
        incular_host::install_notifications();
    }

    fn install_background(&self, id: Option<&str>) {
        background::install(id);
    }

    fn take_exit_request(&self, ask: bool) -> bool {
        termination::take_request(ask)
    }

    fn take_system_environment_change(&self) -> bool {
        self.environment.take_settings_change()
    }

    fn take_application_lifecycle_events(&self) -> Vec<incular_platform::PlatformLifecycle> {
        self.environment.take_lifecycle_events()
    }

    fn start_application_activation_watch(
        &self,
        deliver: std::sync::Arc<dyn Fn(incular_platform::ApplicationActivation) + Send + Sync>,
    ) {
        self.activation.start_watch(deliver);
    }

    fn external_file_drag_support(
        &self,
        system: incular_platform::NativeWindowSystem,
    ) -> incular_platform::CapabilitySupport {
        if system == incular_platform::NativeWindowSystem::AppKit {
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
        if system != incular_platform::NativeWindowSystem::AppKit {
            return None;
        }
        let native = appkit_window(window)?;
        let view = native.contentView()?;
        let point = native.mouseLocationOutsideOfEventStream();
        // Winit's view is flipped, so this counts from the top already.
        let local = view.convertPoint_fromView(point, None);
        let scale = window.scale_factor();
        if !scale.is_finite() || scale <= 0.0 {
            return None;
        }
        Some(winit::dpi::PhysicalPosition::new(
            local.x * scale,
            local.y * scale,
        ))
    }

    fn platform_menu_delegate(&self) -> std::rc::Rc<dyn incular_widgets::PlatformMenuDelegate> {
        self.menus.clone()
    }

    fn flush_platform_menu_events(&self) {
        self.menus.flush_events();
    }

    fn work_area_support(
        &self,
        system: incular_platform::NativeWindowSystem,
    ) -> incular_platform::CapabilitySupport {
        if system == incular_platform::NativeWindowSystem::AppKit {
            incular_platform::CapabilitySupport::Supported
        } else {
            incular_platform::CapabilitySupport::Unsupported
        }
    }

    fn work_area(
        &self,
        monitor: &winit::monitor::MonitorHandle,
    ) -> Option<incular_platform::PhysicalScreenRect> {
        use winit::platform::macos::MonitorHandleExtMacOS;

        let screen = monitor.ns_screen()?.cast::<objc2_app_kit::NSScreen>();
        // SAFETY: Winit returns a borrowed pointer to the live NSScreen for this
        // monitor. DesktopPlatformServices is queried from the native event-loop
        // thread, satisfying NSScreen's main-thread affinity, and the reference
        // does not outlive this synchronous query.
        let screen = unsafe { &*screen };
        let frame = screen.frame();
        let visible = screen.visibleFrame();
        let scale = monitor.scale_factor();
        if !scale.is_finite() || scale <= 0.0 {
            return None;
        }

        let frame_max_x = frame.origin.x + frame.size.width;
        let frame_max_y = frame.origin.y + frame.size.height;
        let visible_max_x = visible.origin.x + visible.size.width;
        let visible_max_y = visible.origin.y + visible.size.height;
        let left = ((visible.origin.x - frame.origin.x).max(0.0) * scale).round();
        let right = ((frame_max_x - visible_max_x).max(0.0) * scale).round();
        let bottom = ((visible.origin.y - frame.origin.y).max(0.0) * scale).round();
        let top = ((frame_max_y - visible_max_y).max(0.0) * scale).round();
        let to_i64 = |value: f64| {
            (value.is_finite() && value >= 0.0 && value <= i64::MAX as f64).then_some(value as i64)
        };
        let left = to_i64(left)?;
        let right = to_i64(right)?;
        let bottom = to_i64(bottom)?;
        let top = to_i64(top)?;

        let bounds_position = monitor.position();
        let bounds_size = monitor.size();
        let width = i64::from(bounds_size.width)
            .checked_sub(left)?
            .checked_sub(right)?;
        let height = i64::from(bounds_size.height)
            .checked_sub(top)?
            .checked_sub(bottom)?;
        Some(incular_platform::PhysicalScreenRect::new(
            i32::try_from(i64::from(bounds_position.x).checked_add(left)?).ok()?,
            i32::try_from(i64::from(bounds_position.y).checked_add(top)?).ok()?,
            u32::try_from(width).ok()?,
            u32::try_from(height).ok()?,
        ))
    }

    fn transient_support(
        &self,
        system: incular_platform::NativeWindowSystem,
        _role: incular_config::TransientRole,
    ) -> incular_platform::CapabilitySupport {
        if system == incular_platform::NativeWindowSystem::AppKit {
            incular_platform::CapabilitySupport::Supported
        } else {
            incular_platform::CapabilitySupport::Unsupported
        }
    }

    fn configure_transient_attributes(
        &self,
        _system: incular_platform::NativeWindowSystem,
        _parent: &winit::window::Window,
        _role: incular_config::TransientRole,
        attributes: winit::window::WindowAttributes,
    ) -> winit::window::WindowAttributes {
        attributes.with_active(false)
    }

    fn attach_transient(
        &self,
        system: incular_platform::NativeWindowSystem,
        parent: &winit::window::Window,
        popup: &winit::window::Window,
        _role: incular_config::TransientRole,
    ) -> incular_platform::PlatformOperationResult {
        if system != incular_platform::NativeWindowSystem::AppKit {
            return Ok(());
        }
        let Some(parent_window) = appkit_window(parent) else {
            return Err(incular_platform::PlatformOperationError::unavailable());
        };
        let Some(popup_window) = appkit_window(popup) else {
            return Err(incular_platform::PlatformOperationError::unavailable());
        };
        // SAFETY: both NSWindows are retained by their live Winit windows and
        // this call runs on AppKit's event-loop thread. The child relationship
        // is removed explicitly before the popup Winit window is dropped.
        unsafe {
            parent_window
                .addChildWindow_ordered(&popup_window, objc2_app_kit::NSWindowOrderingMode::Above);
        }
        Ok(())
    }

    fn detach_transient(
        &self,
        system: incular_platform::NativeWindowSystem,
        parent: &winit::window::Window,
        popup: &winit::window::Window,
        _role: incular_config::TransientRole,
    ) {
        if system != incular_platform::NativeWindowSystem::AppKit {
            return;
        }
        if let (Some(parent_window), Some(popup_window)) =
            (appkit_window(parent), appkit_window(popup))
        {
            parent_window.removeChildWindow(&popup_window);
        }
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

    fn set_owned_visible(
        &self,
        _system: incular_platform::NativeWindowSystem,
        parent: &winit::window::Window,
        child: &winit::window::Window,
        kind: incular_platform::WindowKind,
        visible: bool,
    ) -> incular_platform::PlatformOperationResult {
        owned_windows::set_visible(parent, child, kind, visible)
    }

    fn detach_owned(
        &self,
        _system: incular_platform::NativeWindowSystem,
        parent: &winit::window::Window,
        child: &winit::window::Window,
        kind: incular_platform::WindowKind,
    ) {
        owned_windows::detach(parent, child, kind);
    }
}

#[cfg(target_os = "macos")]
fn appkit_window(
    window: &winit::window::Window,
) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
    content_view(window)?.window()
}

/// The view Winit made for a window, which Incular draws into.
#[cfg(target_os = "macos")]
fn content_view(
    window: &winit::window::Window,
) -> Option<objc2::rc::Retained<objc2_app_kit::NSView>> {
    use raw_window_handle::RawWindowHandle;

    let RawWindowHandle::AppKit(handle) =
        incular_desktop::winit_adapter::raw_window_handles(window).window
    else {
        return None;
    };
    // SAFETY: raw-window-handle documents this as the live NSView owned by the
    // Winit window, on whose thread this runs. We borrow it only long enough
    // to retain it.
    let view = unsafe { handle.ns_view.cast::<objc2_app_kit::NSView>().as_ref() };
    Some(objc2::Message::retain(view))
}

pub fn run_application(application: incular_runtime::Application) -> Result<(), RunError> {
    #[cfg(target_os = "macos")]
    {
        incular_desktop::run_application_with_services(
            application,
            MacosDesktopPlatformServices::default(),
        )
    }
    #[cfg(not(target_os = "macos"))]
    incular_desktop::run_application(application)
}

pub fn run_window(
    runtime: incular_runtime::Runtime,
    on_action: impl FnMut(incular_widgets::internal::ActionId) + 'static,
) -> Result<(), RunError> {
    #[cfg(target_os = "macos")]
    {
        incular_desktop::run_window_with_services(
            runtime,
            on_action,
            MacosDesktopPlatformServices::default(),
        )
    }
    #[cfg(not(target_os = "macos"))]
    incular_desktop::run_window(runtime, on_action)
}

#[cfg(feature = "devtools")]
pub use incular_desktop::{
    DevToolsLaunchMode, devtools_launch_mode_from, devtools_runner, devtools_ui_candidates,
};

#[cfg(target_os = "macos")]
impl incular_desktop::DesktopApplicationShellServices for MacosDesktopPlatformServices {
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
