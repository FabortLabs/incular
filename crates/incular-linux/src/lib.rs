//! Linux desktop adapter for Incular's shared desktop shell.

#[cfg(all(feature = "spell-check", target_os = "linux"))]
mod spell_check;

#[cfg(target_os = "linux")]
mod application_shell;
#[cfg(target_os = "linux")]
mod badge;
#[cfg(target_os = "linux")]
mod clipboard;
#[cfg(target_os = "linux")]
mod environment;
#[cfg(target_os = "linux")]
mod links;
#[cfg(all(feature = "media", target_os = "linux"))]
mod media;
#[cfg(target_os = "linux")]
mod network;
#[cfg(target_os = "linux")]
mod notifications;
#[cfg(target_os = "linux")]
mod owned_windows;
#[cfg(target_os = "linux")]
mod screen;

#[doc(hidden)]
pub mod power;

pub use incular_desktop::RunError;
#[doc(hidden)]
#[cfg(all(feature = "media", target_os = "linux"))]
pub use media::install as install_media_player;

/// Returns the static application-shell capability matrix advertised by the
/// Linux adapter for a concrete native window system.
#[doc(hidden)]
#[must_use]
#[cfg(target_os = "linux")]
pub fn application_shell_capabilities(
    system: incular_platform::NativeWindowSystem,
) -> incular_platform::ApplicationServiceCapabilities {
    let shell = application_shell::LinuxApplicationShell::default();
    let mut capabilities = incular_platform::PlatformCapabilities::default();
    shell.refine_capabilities(system, &mut capabilities);
    capabilities.application_services
}

#[cfg(target_os = "linux")]
struct LinuxDesktopPlatformServices {
    application_shell: application_shell::LinuxApplicationShell,
    xlib: Option<std::rc::Rc<x11_dl::xlib::Xlib>>,
    environment: environment::LinuxEnvironmentState,
}

#[cfg(target_os = "linux")]
impl Default for LinuxDesktopPlatformServices {
    fn default() -> Self {
        Self {
            application_shell: application_shell::LinuxApplicationShell::default(),
            xlib: x11_dl::xlib::Xlib::open().ok().map(std::rc::Rc::new),
            environment: environment::LinuxEnvironmentState::default(),
        }
    }
}

#[cfg(target_os = "linux")]
impl incular_desktop::DesktopPlatformServices for LinuxDesktopPlatformServices {
    #[cfg(feature = "spell-check")]
    fn default_spell_check_provider(
        &self,
        spawner: incular_runtime::RuntimeSpawner,
    ) -> Option<incular_widgets::DefaultSpellCheckProvider> {
        Some(spell_check::provider(spawner))
    }

    fn application_shell(&self) -> &dyn incular_desktop::DesktopApplicationShellServices {
        self
    }

    fn install_clipboard(&self) {
        clipboard::install();
    }

    fn system_environment_preferences(&self) -> incular_platform::SystemEnvironmentPreferences {
        self.environment.preferences()
    }

    fn start_system_environment_watch(
        &self,
        tokio: &dyn Fn() -> incular_runtime::TokioHandle,
        wake: std::sync::Arc<dyn Fn() + Send + Sync>,
    ) {
        self.environment.start_watch(tokio(), wake);
    }

    #[cfg(feature = "media")]
    fn install_media_player(&self, dispatcher: incular_runtime::UiDispatcher) {
        media::install(dispatcher);
    }

    fn install_links(&self, _declared: Option<&incular_platform::links::DeclaredLinks>) {
        links::install();
        incular_platform::web_auth::install_host(incular_platform::web_auth::loopback::open);
    }

    fn install_screen(&self) {
        screen::install();
    }

    fn install_network(&self) {
        network::install();
    }

    fn install_icon_services(&self, application: &incular_runtime::Application) {
        badge::install(application.declared_id());
        incular_platform::icon_shortcuts::install_unsupported();
        incular_platform::store_review::install_unsupported();
    }

    fn install_notifications(&self, app: Option<&incular_platform::notifications::DeclaredApp>) {
        notifications::install(app);
    }

    fn install_background(&self, id: Option<&str>) {
        incular_desktop::install_background_host(id, Some(power::is_charging));
    }

    fn take_system_environment_change(&self) -> bool {
        self.environment.take_change()
    }

    fn window_system_alert(
        &self,
        window: &std::sync::Arc<winit::window::Window>,
    ) -> Option<Box<dyn Fn()>> {
        use raw_window_handle::RawDisplayHandle;
        let xlib = self.xlib.as_ref()?.clone();
        let handles = incular_desktop::winit_adapter::raw_window_handles(window);
        let Some(RawDisplayHandle::Xlib(handle)) = handles.display else {
            return None;
        };
        handle.display?;
        let window = std::sync::Arc::downgrade(window);
        Some(Box::new(move || {
            let Some(window) = window.upgrade() else {
                return;
            };
            let handles = incular_desktop::winit_adapter::raw_window_handles(&window);
            let Some(RawDisplayHandle::Xlib(handle)) = handles.display else {
                return;
            };
            let Some(display) = handle.display else {
                return;
            };
            let display = display.as_ptr().cast::<x11_dl::xlib::Display>();
            // SAFETY: the Winit window keeps its Xlib display live throughout
            // this call. It runs on the owning UI thread. Zero selects the
            // user's configured bell volume.
            unsafe {
                (xlib.XkbBell)(display, 0, 0, 0);
                (xlib.XFlush)(display);
            }
        }))
    }

    fn external_file_drag_support(
        &self,
        system: incular_platform::NativeWindowSystem,
    ) -> incular_platform::CapabilitySupport {
        if system == incular_platform::NativeWindowSystem::X11 && self.xlib.is_some() {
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
        if system != incular_platform::NativeWindowSystem::X11 {
            return None;
        }
        use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
        let xlib = self.xlib.as_ref()?;
        let handles = incular_desktop::winit_adapter::raw_window_handles(window);
        let RawWindowHandle::Xlib(window_handle) = handles.window else {
            return None;
        };
        let Some(RawDisplayHandle::Xlib(display_handle)) = handles.display else {
            return None;
        };
        let display = display_handle
            .display?
            .as_ptr()
            .cast::<x11_dl::xlib::Display>();
        let mut root = 0;
        let mut child = 0;
        let mut root_x = 0;
        let mut root_y = 0;
        let mut window_x = 0;
        let mut window_y = 0;
        let mut mask = 0;
        // SAFETY: the Xlib display/window are borrowed from live Winit handles,
        // all out-pointers reference stack storage, and XQueryPointer is
        // synchronous on the event-loop thread.
        let success = unsafe {
            (xlib.XQueryPointer)(
                display,
                window_handle.window,
                &mut root,
                &mut child,
                &mut root_x,
                &mut root_y,
                &mut window_x,
                &mut window_y,
                &mut mask,
            )
        };
        (success != 0)
            .then(|| winit::dpi::PhysicalPosition::new(f64::from(window_x), f64::from(window_y)))
    }

    fn attach_owned(
        &self,
        system: incular_platform::NativeWindowSystem,
        parent: &winit::window::Window,
        child: &winit::window::Window,
        kind: incular_platform::WindowKind,
    ) -> incular_platform::PlatformOperationResult {
        match self.xlib.as_deref() {
            Some(xlib) if system == incular_platform::NativeWindowSystem::X11 => {
                owned_windows::attach(xlib, parent, child, kind)
            }
            _ => Ok(()),
        }
    }

    fn detach_owned(
        &self,
        system: incular_platform::NativeWindowSystem,
        _parent: &winit::window::Window,
        child: &winit::window::Window,
        _kind: incular_platform::WindowKind,
    ) {
        if let Some(xlib) = self.xlib.as_deref()
            && system == incular_platform::NativeWindowSystem::X11
        {
            owned_windows::detach(xlib, child);
        }
    }
}

pub fn run_application(application: incular_runtime::Application) -> Result<(), RunError> {
    #[cfg(target_os = "linux")]
    {
        incular_desktop::run_application_with_services(
            application,
            LinuxDesktopPlatformServices::default(),
        )
    }
    #[cfg(not(target_os = "linux"))]
    incular_desktop::run_application(application)
}

pub fn run_window(
    runtime: incular_runtime::Runtime,
    on_action: impl FnMut(incular_widgets::internal::ActionId) + 'static,
) -> Result<(), RunError> {
    #[cfg(target_os = "linux")]
    {
        incular_desktop::run_window_with_services(
            runtime,
            on_action,
            LinuxDesktopPlatformServices::default(),
        )
    }
    #[cfg(not(target_os = "linux"))]
    incular_desktop::run_window(runtime, on_action)
}

#[cfg(feature = "devtools")]
pub use incular_desktop::{
    DevToolsLaunchMode, devtools_launch_mode_from, devtools_runner, devtools_ui_candidates,
};

#[cfg(target_os = "linux")]
impl incular_desktop::DesktopApplicationShellServices for LinuxDesktopPlatformServices {
    fn refine_application_shell_capabilities(
        &self,
        system: incular_platform::NativeWindowSystem,
        capabilities: &mut incular_platform::PlatformCapabilities,
    ) {
        // The shell names the window system here, before it starts the watch.
        self.environment.set_window_system(system);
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
