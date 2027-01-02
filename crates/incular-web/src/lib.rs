//! Browser adapter for Incular's shared Winit host.
//!
//! A browser page is one more Winit platform: `incular-desktop` owns the
//! event loop, input, renderer, accessibility and teardown paths here exactly
//! as it does on native targets. This crate only binds windows to page
//! canvases and reports page-level environment and lifecycle state. Native
//! services a page cannot offer (window-owned file dialogs, global shortcuts, trays,
//! single-instance ownership, native popups) are reported unsupported by the
//! shared host.
//!
//! Every entry point returns immediately on `wasm32`: the page owns the event
//! loop and the application keeps running in browser callbacks.

// The CLI enables this only for a local debug run; do not accidentally ship
// a browser agent even if someone explicitly turns the feature on in release.
#[cfg(all(feature = "devtools", target_arch = "wasm32", not(debug_assertions)))]
compile_error!("Browser DevTools requires a debug build");

#[cfg(target_arch = "wasm32")]
mod announcements;
#[cfg(target_arch = "wasm32")]
mod background;
#[cfg(target_arch = "wasm32")]
mod badge;
#[cfg(target_arch = "wasm32")]
mod child_order;
#[cfg(target_arch = "wasm32")]
mod clipboard;
#[cfg(target_arch = "wasm32")]
mod dom_view_placement;
#[cfg(target_arch = "wasm32")]
mod dom_views;
#[cfg(target_arch = "wasm32")]
mod environment;
#[cfg(target_arch = "wasm32")]
mod files;
mod fonts;
#[cfg(target_arch = "wasm32")]
mod gpu_context;
#[cfg(target_arch = "wasm32")]
mod haptics;
mod history;
mod html_element_view;
#[cfg(target_arch = "wasm32")]
mod links;
#[cfg(all(feature = "media", target_arch = "wasm32"))]
mod media;
#[cfg(target_arch = "wasm32")]
mod mouse_look;
#[cfg(target_arch = "wasm32")]
mod network;
#[cfg(target_arch = "wasm32")]
mod notifications;
#[cfg(target_arch = "wasm32")]
mod package_files;
#[cfg(target_arch = "wasm32")]
mod page_events;
#[cfg(target_arch = "wasm32")]
mod pen;
#[cfg(target_arch = "wasm32")]
mod permissions;
#[cfg(target_arch = "wasm32")]
mod screen;
#[cfg(target_arch = "wasm32")]
mod segmentation;
#[cfg(target_arch = "wasm32")]
mod semantic_values;
#[cfg(target_arch = "wasm32")]
mod semantics;
#[cfg(target_arch = "wasm32")]
mod share;
#[cfg(target_arch = "wasm32")]
mod text_input;
#[cfg(target_arch = "wasm32")]
mod web_auth;
#[cfg(target_arch = "wasm32")]
mod wheel;
#[cfg(target_arch = "wasm32")]
mod wheel_sample;

pub use fonts::{FALLBACK_FONT_FILES, FontFallback, fallback_font_file, set_font_fallback};
pub use history::{BrowserRouteInformationProvider, UrlStrategy};
pub use html_element_view::HtmlElementView;
#[cfg(target_arch = "wasm32")]
pub use html_element_view::register_view_factory;

/// DOM event dispatched on `window` on the animation frame after the
/// first browser render settles. The name is compatible with Flutter
/// web loading-screen listeners; native hosts do not dispatch it.
pub const FIRST_FRAME_EVENT: &str = "flutter-first-frame";

/// DOM event dispatched on `window` when the application cannot start: its
/// host refused to run, or its first window got no renderer. The reason is in
/// the page's console. Loading screens show their message on it.
pub const START_FAILED_EVENT: &str = "incular-start-failed";

/// Where the first application window draws. Its `initial_logical_size`
/// and size limits do not apply: the page decides how large it is, and the
/// window follows the canvas's CSS size.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum CanvasTarget {
    /// A canvas appended to the document body that fills the viewport.
    #[default]
    Page,
    /// Draw into the existing `<canvas>` element with this `id`. Page CSS
    /// sizes it.
    Element(String),
}

/// Failure to start the browser host.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error(transparent)]
    Host(#[from] incular_desktop::RunError),
    #[error("no element with id `{0}` exists in the document")]
    CanvasNotFound(String),
    #[error("element `{0}` is not a <canvas>")]
    NotACanvas(String),
    #[error("the browser host requires a wasm32 target")]
    UnsupportedTarget,
}

/// Runs an application whose first window fills the page.
pub fn run_application(application: incular_runtime::Application) -> Result<(), RunError> {
    run_application_in(application, CanvasTarget::Page)
}

/// Runs an application whose first window draws into `canvas`. Later
/// windows keep their logical size in canvases floating over the page.
///
/// In a service worker, which has no page, nothing is drawn: the browser
/// started the application for its background tasks.
///
/// A page with the app's files names their directory:
/// `<meta name="incular-assets" content="incular_assets/">`. The application
/// then starts once its fonts and preloaded files have arrived, after this
/// function returned, so a failure to start is logged to the console instead.
pub fn run_application_in(
    application: incular_runtime::Application,
    canvas: CanvasTarget,
) -> Result<(), RunError> {
    #[cfg(target_arch = "wasm32")]
    {
        if background::is_in_worker() {
            application.install_background_work();
            incular_platform::device::install_ui_thread(|work| work());
            permissions::install_in_worker();
            notifications::install_in_worker();
            background::install_in_worker();
            return Ok(());
        }
        let page_owned = matches!(canvas, CanvasTarget::Element(_));
        let started = resolve_canvas(canvas).and_then(|canvas| {
            let services = WebPlatformServices::new(canvas, page_owned);
            // An app inside someone else's page leaves its address alone.
            if !page_owned {
                incular_widgets::internal::connect_host_history(|| {
                    std::rc::Rc::new(BrowserRouteInformationProvider::new())
                });
            }
            let run = move || {
                Ok(incular_desktop::run_application_with_services(
                    application,
                    services,
                )?)
            };
            let Some(directory) = package_files::directory() else {
                register_default_font();
                return run();
            };
            wasm_bindgen_futures::spawn_local(async move {
                package_files::load(directory).await;
                if let Err(error) = run() {
                    report_failed_start(&error);
                }
            });
            Ok(())
        });
        if let Err(error) = &started {
            report_failed_start(error);
        }
        started
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (application, canvas);
        Err(RunError::UnsupportedTarget)
    }
}

/// Says in the console and to the page why the app is not there. `main` usually
/// returns the error, and nothing prints it in a page.
#[cfg(target_arch = "wasm32")]
fn report_failed_start(error: &RunError) {
    incular_core::console_error!("Incular could not start: {error}");
    dispatch_window_event(START_FAILED_EVENT);
}

/// Runs a standalone retained runtime in a canvas that fills the page.
pub fn run_window(
    runtime: incular_runtime::Runtime,
    on_action: impl FnMut(incular_widgets::internal::ActionId) + 'static,
) -> Result<(), RunError> {
    #[cfg(target_arch = "wasm32")]
    {
        let services = WebPlatformServices::new(resolve_canvas(CanvasTarget::Page)?, false);
        register_default_font();
        incular_desktop::run_window_with_services(runtime, on_action, services)?;
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (runtime, on_action);
        Err(RunError::UnsupportedTarget)
    }
}

/// Touches reach the application's gesture recognizers instead of panning
/// or zooming the page, and long presses select nothing.
#[cfg(target_arch = "wasm32")]
const INTERACTIVE_CANVAS_STYLE: &str = "touch-action:none;user-select:none;\
     -webkit-user-select:none;-webkit-tap-highlight-color:transparent;";

/// Fills the viewport without affecting the page's flow or scrolling.
#[cfg(target_arch = "wasm32")]
const PAGE_CANVAS_STYLE: &str =
    "display:block;position:fixed;inset:0;width:100%;height:100%;outline:none;";

/// Later windows float over the page in a cascade from the bottom-right
/// corner, away from where most layouts start. Winit adds their logical size
/// as inline `width`/`height`.
#[cfg(target_arch = "wasm32")]
fn floating_canvas_style(index: u32) -> String {
    let offset = 24 + 32 * (index % 8);
    format!(
        "display:block;position:fixed;right:{offset}px;bottom:{offset}px;outline:none;\
         box-shadow:0 8px 32px rgba(0,0,0,0.45);"
    )
}

#[cfg(target_arch = "wasm32")]
fn dispatch_window_event(name: &str) {
    if let (Some(window), Ok(event)) = (web_sys::window(), web_sys::Event::new(name)) {
        let _ = window.dispatch_event(&event);
    }
}

#[cfg(target_arch = "wasm32")]
fn document() -> Option<web_sys::Document> {
    web_sys::window().and_then(|window| window.document())
}

/// Creates a styled canvas appended to the document body.
#[cfg(target_arch = "wasm32")]
fn append_canvas(style: &str) -> Option<web_sys::HtmlCanvasElement> {
    use wasm_bindgen::JsCast as _;

    let document = document()?;
    let canvas = document
        .create_element("canvas")
        .ok()?
        .dyn_into::<web_sys::HtmlCanvasElement>()
        .ok()?;
    canvas
        .set_attribute("style", &format!("{style}{INTERACTIVE_CANVAS_STYLE}"))
        .ok()?;
    document.body()?.append_child(&canvas).ok()?;
    Some(canvas)
}

#[cfg(target_arch = "wasm32")]
fn resolve_canvas(target: CanvasTarget) -> Result<Option<web_sys::HtmlCanvasElement>, RunError> {
    use wasm_bindgen::JsCast as _;

    let id = match target {
        // Without a document body, Winit appends a plain canvas itself.
        CanvasTarget::Page => return Ok(append_canvas(PAGE_CANVAS_STYLE)),
        CanvasTarget::Element(id) => id,
    };
    let element = document()
        .and_then(|document| document.get_element_by_id(&id))
        .ok_or_else(|| RunError::CanvasNotFound(id.clone()))?;
    let canvas = element
        .dyn_into::<web_sys::HtmlCanvasElement>()
        .map_err(|_| RunError::NotACanvas(id))?;
    // Page CSS owns layout, but touch panning would steal every gesture.
    let _ = canvas.style().set_property("touch-action", "none");
    Ok(Some(canvas))
}

/// The family of the font this crate brings.
#[cfg(target_arch = "wasm32")]
const DEFAULT_FONT_FAMILY: &str = if cfg!(feature = "default-font") {
    "Inter"
} else {
    ""
};

/// Registers the bundled Inter faces with every text engine on this thread.
/// Engines pick them up at their next layout, so text measured before launch
/// is re-laid out with them.
#[cfg(target_arch = "wasm32")]
fn register_default_font() {
    #[cfg(feature = "default-font")]
    incular_text::register_default_font(DEFAULT_FONT_FAMILY, incular_assets::INTER);
}

#[cfg(target_arch = "wasm32")]
struct WebPlatformServices {
    /// Taken by the first application window.
    canvas: std::cell::Cell<Option<web_sys::HtmlCanvasElement>>,
    /// The first window's canvas; its title is the document title.
    primary_canvas: Option<web_sys::HtmlCanvasElement>,
    /// A canvas the page provided, which outlives its window.
    page_canvas: Option<web_sys::HtmlCanvasElement>,
    /// Application windows created so far; the first one is page-sized.
    windows: std::cell::Cell<u32>,
    first_frame_event_queued: std::cell::Cell<bool>,
    dom_views: dom_views::DomViews,
    environment: environment::WebEnvironment,
    pens: pen::Pens,
    mouse_look: mouse_look::MouseLook,
}

#[cfg(target_arch = "wasm32")]
impl WebPlatformServices {
    fn new(canvas: Option<web_sys::HtmlCanvasElement>, page_owned: bool) -> Self {
        page_events::install();
        wheel::install();
        fonts::install();
        segmentation::install();
        text_input::install();
        clipboard::install();
        files::install();
        Self {
            primary_canvas: canvas.clone(),
            page_canvas: canvas.clone().filter(|_| page_owned),
            canvas: std::cell::Cell::new(canvas),
            windows: std::cell::Cell::new(0),
            first_frame_event_queued: std::cell::Cell::new(false),
            dom_views: dom_views::DomViews::default(),
            environment: environment::WebEnvironment::default(),
            pens: pen::Pens::default(),
            mouse_look: mouse_look::MouseLook::default(),
        }
    }

    fn is_primary(&self, window: &winit::window::Window) -> bool {
        use winit::platform::web::WindowExtWebSys as _;

        self.primary_canvas.is_some() && window.canvas() == self.primary_canvas
    }
}

#[cfg(target_arch = "wasm32")]
impl incular_desktop::DesktopPlatformServices for WebPlatformServices {
    fn application_shell(&self) -> &dyn incular_desktop::DesktopApplicationShellServices {
        self
    }

    fn refine_advanced_input_capabilities(
        &self,
        system: incular_platform::NativeWindowSystem,
        capabilities: &mut incular_platform::PlatformCapabilities,
    ) {
        if system == incular_platform::NativeWindowSystem::Web {
            capabilities.advanced_input.stylus =
                incular_platform::CapabilitySupport::from_supported(pen::supported());
            capabilities.advanced_input.relative_mouse_motion =
                incular_platform::CapabilitySupport::from_supported(mouse_look::supported());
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

    fn configure_window_attributes(
        &self,
        attributes: winit::window::WindowAttributes,
    ) -> winit::window::WindowAttributes {
        use winit::platform::web::WindowAttributesExtWebSys as _;

        let index = self.windows.get();
        self.windows.set(index + 1);
        if index == 0 {
            // The page sizes the first window; a requested size would pin
            // the canvas with inline CSS and stop it following its host.
            // Winit's active flag calls focus() before window_created.
            // Defer focus to our browser hook when we own the canvas.
            let mut attributes = if self.primary_canvas.is_some() {
                attributes.with_active(false)
            } else {
                attributes
            };
            attributes.inner_size = None;
            attributes.min_inner_size = None;
            attributes.max_inner_size = None;
            return match self.canvas.take() {
                Some(canvas) => attributes.with_canvas(Some(canvas)),
                None => attributes.with_append(true),
            };
        }
        match append_canvas(&floating_canvas_style(index - 1)) {
            Some(canvas) => attributes.with_canvas(Some(canvas)),
            None => attributes.with_append(true),
        }
    }

    fn keyboard_event_modifiers(&self) -> Option<winit::keyboard::ModifiersState> {
        page_events::current_modifiers()
    }

    fn window_clipboard(&self) -> Option<Box<dyn incular_platform::Clipboard>> {
        Some(Box::new(clipboard::PageClipboard))
    }

    fn window_browser_selection(
        &self,
        window: &std::sync::Arc<winit::window::Window>,
    ) -> Option<Box<dyn incular_platform::BrowserSelection>> {
        use winit::platform::web::WindowExtWebSys as _;

        let canvas = window.canvas()?;
        let read = std::sync::Arc::downgrade(window);
        let write = read.clone();
        let mut browser = incular_platform::DomBrowserSelection::new(canvas.into());
        browser
            .gate_host_context_menu(
                move || read.upgrade().is_none_or(|window| window.prevent_default()),
                move |value| {
                    if let Some(window) = write.upgrade() {
                        window.set_prevent_default(value);
                    }
                },
            )
            .ok()?;
        Some(Box::new(browser))
    }

    fn install_keyboard_traversal(&self, window: &std::sync::Arc<winit::window::Window>) {
        page_events::install_tab_gate(window);
        wheel::install_window(window);
    }

    fn release_keyboard_traversal(&self, window: &winit::window::Window) {
        page_events::release_tab(window.id());
    }

    fn window_created(&self, window: &winit::window::Window, title: &str) {
        use winit::platform::web::WindowExtWebSys as _;

        let canvas = window.canvas();
        if let Some(canvas) = &canvas {
            gpu_context::watch(canvas);
            semantics::register(window.id(), canvas.clone());
        }
        if self.is_primary(window) {
            set_document_title(title);
            // Keyboard input reaches the app without a first click, but
            // focusing a canvas inside a page must not move that page.
            let options = web_sys::FocusOptions::new();
            options.set_prevent_scroll(true);
            if canvas.is_none_or(|canvas| canvas.focus_with_options(&options).is_err()) {
                window.focus_window();
            }
        }
    }

    fn window_render_settled(&self, window: &winit::window::Window) {
        use wasm_bindgen::{JsCast as _, closure::Closure};

        if self.first_frame_event_queued.get()
            || (self.primary_canvas.is_some() && !self.is_primary(window))
        {
            return;
        }
        let Some(browser) = web_sys::window() else {
            return;
        };
        let ready = Closure::once(|| dispatch_window_event(FIRST_FRAME_EVENT));
        if browser
            .request_animation_frame(ready.as_ref().unchecked_ref())
            .is_ok()
        {
            self.first_frame_event_queued.set(true);
            ready.forget();
        }
    }

    fn window_failed(&self) {
        // Later windows are the application's to report.
        if !self.first_frame_event_queued.get() {
            dispatch_window_event(START_FAILED_EVENT);
        }
    }

    fn window_title_changed(&self, window: &winit::window::Window, title: &str) {
        if self.is_primary(window) {
            set_document_title(title);
        }
    }

    fn platform_view_compositing(&self) -> incular_platform::PlatformViewCompositing {
        incular_platform::PlatformViewCompositing::AboveSurface
    }

    fn apply_platform_view_command_with_reply(
        &self,
        window: &winit::window::Window,
        command: &incular_platform::PlatformViewCommand,
    ) -> Option<incular_platform::PlatformViewHostEvent> {
        self.dom_views.apply(window, command)
    }

    fn window_destroyed(&self, window: &winit::window::Window) {
        use winit::platform::web::WindowExtWebSys as _;

        self.dom_views.remove_window(window.id());
        page_events::remove_tab_gate(window.id());
        wheel::remove_window(window.id());
        semantics::unregister(window.id());
        // Winit leaves a closed window's canvas, and its last frame, in the
        // document.
        if let Some(canvas) = window
            .canvas()
            .filter(|canvas| Some(canvas) != self.page_canvas.as_ref())
        {
            canvas.remove();
        }
    }

    fn system_environment_preferences(&self) -> incular_platform::SystemEnvironmentPreferences {
        self.environment.preferences()
    }

    fn app_lifecycle_state(
        &self,
        _visible: bool,
        _focused: bool,
    ) -> Option<incular_platform::AppLifecycleState> {
        self.environment.app_lifecycle_state()
    }

    fn start_system_environment_watch(&self, wake: std::sync::Arc<dyn Fn() + Send + Sync>) {
        HOST_WAKE.set(Some(wake.clone()));
        self.environment.start_watch(wake);
    }

    #[cfg(feature = "media")]
    fn install_media_player(&self, dispatcher: incular_runtime::UiDispatcher) {
        media::install(dispatcher);
    }

    fn install_clipboard(&self) {
        clipboard::install_device_clipboard();
    }

    fn install_permissions(&self) {
        permissions::install();
    }

    fn install_links(&self, _declared: Option<&incular_platform::links::DeclaredLinks>) {
        links::install();
        web_auth::install();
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
        network::install();
    }

    fn install_icon_services(&self, _application: &incular_runtime::Application) {
        badge::install();
        incular_platform::icon_shortcuts::install_unsupported();
        incular_platform::store_review::install_unsupported();
    }

    fn install_notifications(&self, _app: Option<&incular_platform::notifications::DeclaredApp>) {
        notifications::install();
    }

    fn install_background(&self, _id: Option<&str>) {
        background::install();
    }

    fn apply_text_input_command(
        &self,
        window: &winit::window::Window,
        command: &incular_platform::TextInputCommand,
    ) -> bool {
        text_input::apply(window, command);
        true
    }

    fn take_routed_text_input_events(
        &self,
    ) -> Vec<(winit::window::WindowId, incular_platform::PlatformEvent)> {
        text_input::take_events()
    }

    fn take_pointer_scroll_events(
        &self,
    ) -> Vec<(winit::window::WindowId, incular_core::PointerScrollEvent)> {
        wheel::take_events()
    }

    fn publish_semantics(
        &self,
        window: &winit::window::Window,
        update: incular_accessibility::MobileAccessibilityUpdate,
    ) {
        semantics::publish(window.id(), update);
    }

    fn announce(
        &self,
        _window: &winit::window::Window,
        announcement: &incular_platform::SemanticsAnnouncement,
    ) {
        announcements::announce(&announcement.message, announcement.assertiveness);
    }

    fn take_semantics_events(
        &self,
    ) -> Vec<(
        winit::window::WindowId,
        incular_desktop::DesktopSemanticsEvent,
    )> {
        semantics::take_events()
    }

    fn take_gpu_context_change(&self) -> Option<incular_desktop::GpuContextChange> {
        gpu_context::take_change()
    }

    fn take_system_environment_change(&self) -> bool {
        self.environment.take_change()
    }

    fn take_application_lifecycle_events(&self) -> Vec<incular_platform::PlatformLifecycle> {
        self.environment.take_lifecycle_events()
    }
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    static HOST_WAKE: std::cell::RefCell<Option<std::sync::Arc<dyn Fn() + Send + Sync>>> =
        const { std::cell::RefCell::new(None) };
}

/// Wakes the host after a page callback queued work for it outside Winit's
/// own events.
#[cfg(target_arch = "wasm32")]
fn wake_host() {
    if let Some(wake) = HOST_WAKE.with_borrow(Clone::clone) {
        wake();
    }
}

#[cfg(target_arch = "wasm32")]
fn set_document_title(title: &str) {
    if let Some(document) = document().filter(|_| !title.is_empty()) {
        document.set_title(title);
    }
}

/// Trays, notifications and taskbar state have no page equivalent; the
/// default implementation reports each one unsupported.
#[cfg(target_arch = "wasm32")]
impl incular_desktop::DesktopApplicationShellServices for WebPlatformServices {}
