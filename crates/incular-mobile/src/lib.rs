//! The mobile embedder shell shared by Android and iOS.
//!
//! On phones the platform owns the process, the event loop and the views, so
//! Incular runs as an engine the native shell drives (see
//! `system-design/MOBILE.md`). [`MobileEngine`] is that engine without any
//! FFI: the Android and iOS crates translate native callbacks into calls on
//! it, and it presents through [`incular_host::HostSurface`] exactly like the
//! Winit shell does.
//!
//! The engine binds the application's first window to the native view. A
//! phone shows one Incular view per screen, so further windows are refused
//! with a typed `unsupported` error instead of being shown nowhere.
//!
//! Every method must be called on the platform main thread. Native callbacks
//! only queue state here; [`MobileEngine::frame`] runs the runtime.

pub mod accessibility;
pub mod character_rects;
#[cfg(not(target_arch = "wasm32"))]
mod delayed_frame_wake;
mod device_losses;
#[cfg(all(feature = "devtools", not(target_arch = "wasm32")))]
mod devtools;
#[cfg(all(
    feature = "devtools",
    not(debug_assertions),
    any(target_os = "android", target_os = "ios")
))]
compile_error!("Mobile DevTools requires a debug build");

mod entry;
mod environment;
mod feedback;
mod semantics;
mod services;
mod system_chrome;
pub mod text_mirror;
pub mod text_offsets;

pub use delayed_frame_wake::DelayedFrameWake;
pub use device_losses::DeviceLosses;
pub use entry::{install_application, take_application};
pub use environment::MobileEnvironment;
pub use feedback::MobileFeedback;
pub use incular_runtime::MouseCursor;
pub use system_chrome::SystemChromeCommand;

use incular_config::Constraints;
use incular_core::{
    InputEvent, KeyboardEvent, Offset, PointerDeviceKind, PointerPhase, PointerSampleMetadata,
    Rect, StylusMetadata,
    time::{Duration, Instant},
};
use incular_host::{HostSurface, PresentOutcome};
use incular_platform::autofill::{AutofillField, AutofillFieldId};
use incular_platform::{
    AppLifecycleState, CapabilitySupport, Clipboard, FlutterFloatingCursorPoint, HandwritingEvent,
    KeyboardInputSource, NativeOperationCompletion, PhysicalSize, PlatformCapabilities,
    PlatformEvent, PlatformOperationError, PlatformViewCommand, SystemUiOverlayStyle,
    TextInputClientId, TextInputCommand, TextInputGeometry, UndoManagerCommand, WindowCommand,
    WindowEvent, WindowId, WindowLifecycle, WindowMetrics, WindowOptions,
};
use incular_runtime::{Application, NativeWindowCommand, RuntimeWake};
use incular_wgpu::{SharedGpuContext, WindowSurfaceTarget};
use std::{cell::RefCell, rc::Rc, sync::Arc};

/// The capabilities every mobile view honors. Everything else a desktop
/// window can do (titles, moving, resizing, levels) does not exist on a phone.
#[must_use]
pub fn mobile_platform_capabilities() -> PlatformCapabilities {
    let mut capabilities = PlatformCapabilities::unsupported();
    capabilities.window.request_redraw = CapabilitySupport::Supported;
    capabilities.window.preferred_orientations = CapabilitySupport::Supported;
    capabilities.window.system_ui_mode = CapabilitySupport::Supported;
    // iOS names an app in the switcher after its bundle.
    capabilities.window.switcher_description =
        CapabilitySupport::from_supported(!cfg!(target_os = "ios"));
    capabilities
}

/// One touch, mouse or stylus sample as the native shell reports it, in
/// physical pixels of the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchSample {
    /// Stable for the duration of one contact.
    pub pointer: u64,
    /// Identifies the source device, or zero when the shell has no device ID.
    pub device: u64,
    pub phase: PointerPhase,
    pub kind: PointerDeviceKind,
    /// Physical pixels from the view's top-left corner.
    pub x: f64,
    pub y: f64,
    /// Normalized pressure, when the device reports one.
    pub pressure: Option<incular_core::NormalizedPressure>,
    /// Pressed-button mask after this sample, in Incular's pointer-button
    /// bits. Finger and stylus tips report the primary bit while they touch;
    /// mice report their real buttons.
    pub buttons: u32,
    /// The button that went down or up on a Down or Up sample. `None` for
    /// movement and for platforms that do not expose the changed button.
    pub button: Option<u32>,
    /// Stylus tilt and orientation, when the device reports them.
    pub stylus: Option<StylusMetadata>,
    /// When the platform recorded the sample. Historical samples batched into
    /// one delivery keep their own time, so velocity tracking sees their real
    /// spacing however long each takes to handle. See [`sample_time`].
    pub time: Instant,
    /// The shell's number for the native event, which comes back with samples
    /// forwarded to a native view, or zero when it needs none.
    pub embedder_id: u64,
}

/// A pointer-wheel or trackpad scroll as the native shell reports it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollSample {
    /// Physical pixels from the view's top-left corner, where the pointer was.
    pub x: f64,
    pub y: f64,
    /// Scroll delta in physical pixels, positive toward the bottom and right
    /// (the sign Incular's `InputEvent::ScrollAt` uses).
    pub delta_x: f64,
    pub delta_y: f64,
    /// When the platform recorded the scroll.
    pub time: Instant,
}

/// The time of a sample the platform recorded `age` before `now`. Read both
/// clocks once for a whole batch. A sample older than the clock's origin falls
/// back to now.
#[must_use]
pub fn sample_time(now: Instant, age: Duration) -> Instant {
    now.checked_sub(age).unwrap_or(now)
}

/// Where a new surface stands with its first frame.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FirstFrame {
    Awaited,
    Shown,
    /// The shell knows about it.
    Seen,
}

/// The native view the application's first window is presented in.
struct BoundWindow {
    id: WindowId,
    options: WindowOptions,
    frame_pacer: incular_host::FramePacer,
    /// Present while the native surface exists. Android destroys surfaces
    /// while the activity lives (backgrounding, rotation in some modes), so
    /// the window outlives its surface.
    surface: Option<HostSurface>,
}

struct AndroidHandwritingHost {
    query: Rc<dyn Fn() -> bool>,
    requested: Rc<std::cell::Cell<bool>>,
}

/// The mobile engine: one application, its shared GPU device and the native
/// view its first window is bound to.
pub struct MobileEngine {
    application: Application,
    window: Option<BoundWindow>,
    shared_gpu: Option<SharedGpuContext>,
    /// Attempts to get a renderer that failed in a row, and when to try next.
    renderer_failures: u32,
    renderer_retry_at: Option<Instant>,
    device_losses: DeviceLosses,
    /// The native surface reported before the application asked for a
    /// window, applied when the window arrives.
    pending_surface: Option<(WindowSurfaceTarget, PhysicalSize, f64)>,
    environment: MobileEnvironment,
    metrics: WindowMetrics,
    /// A new or resized surface must be painted even when no retained
    /// state changed.
    force_frame: bool,
    first_frame: FirstFrame,
    /// Nobody sees the app. iOS ends the GPU work of an app in the
    /// background, so even a forced frame waits.
    hidden: bool,
    exact_frame_rate_supported: bool,
    active_contacts: Vec<(u64, u64)>,
    continuing_frames: bool,

    /// The platform clipboard, installed on the window when it arrives.
    clipboard: Option<Box<dyn Clipboard>>,
    feedback: Rc<RefCell<Vec<MobileFeedback>>>,
    android_handwriting: Option<AndroidHandwritingHost>,
    live_text: Option<Rc<dyn Fn(TextInputClientId)>>,
    services: services::HostServices,
    semantics: semantics::HostSemantics,
    system_chrome: Vec<SystemChromeCommand>,
    #[cfg(not(target_arch = "wasm32"))]
    delayed_frame_wake: delayed_frame_wake::DelayedFrameWake,
    #[cfg(all(feature = "devtools", not(target_arch = "wasm32")))]
    devtools: Option<Box<devtools::MobileDevTools>>,
}

impl MobileEngine {
    /// Starts an engine for `application`. `wake` must schedule
    /// [`Self::process_runtime_work`] on the main thread; it is called from
    /// Tokio worker threads when async work completes.
    pub fn new(application: Application, wake: Arc<dyn RuntimeWake>) -> Self {
        Self::new_with_frame_rate_support(application, wake, false)
    }

    /// Creates a mobile engine with the native display-rate API availability.
    pub fn new_with_frame_rate_support(
        mut application: Application,
        wake: Arc<dyn RuntimeWake>,
        exact_frame_rate_supported: bool,
    ) -> Self {
        let mut capabilities = mobile_platform_capabilities();
        capabilities.window.exact_frame_rate =
            CapabilitySupport::from_supported(exact_frame_rate_supported);
        application.set_platform_capabilities(capabilities);
        let launch =
            incular_platform::ApplicationActivation::Launch(application.launch_activation());
        application.handle_application_activation(launch);
        application.set_wake_handler(wake.clone());
        let mut engine = Self {
            application,
            window: None,
            shared_gpu: None,
            renderer_failures: 0,
            renderer_retry_at: None,
            device_losses: DeviceLosses::default(),
            pending_surface: None,
            environment: MobileEnvironment::default(),
            metrics: WindowMetrics::new(PhysicalSize::new(0, 0), 1.0),
            force_frame: false,
            first_frame: FirstFrame::Seen,
            hidden: false,
            exact_frame_rate_supported,
            active_contacts: Vec::new(),
            continuing_frames: false,
            clipboard: None,
            feedback: Rc::default(),
            android_handwriting: None,
            live_text: None,
            services: services::HostServices::default(),
            semantics: semantics::HostSemantics::default(),
            system_chrome: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            delayed_frame_wake: delayed_frame_wake::DelayedFrameWake::new(wake),
            #[cfg(all(feature = "devtools", not(target_arch = "wasm32")))]
            devtools: None,
        };
        engine.apply_window_commands();
        engine
    }

    /// Tells whether the system ended the app before and now brings it back.
    /// The shell says so once, before the first surface.
    pub fn begin_launch(&mut self, ended_by_system: bool) {
        self.application.begin_launch(ended_by_system);
    }

    /// The user opened links that lead to the app. Files are for the shell to
    /// leave out.
    pub fn open_links(&mut self, links: impl IntoIterator<Item = incular_platform::links::Url>) {
        let activation = incular_platform::ApplicationActivation::open_urls(links);
        if !activation.urls().is_empty() {
            self.application.handle_application_activation(activation);
        }
    }

    /// The application, for platform crates that publish extra events.
    pub const fn application_mut(&mut self) -> &mut Application {
        &mut self.application
    }

    /// The runtime window bound to the native view, once the application
    /// created one.
    #[must_use]
    pub fn window_id(&self) -> Option<WindowId> {
        self.window.as_ref().map(|window| window.id)
    }

    /// Starts an opt-in debug agent only when the CLI provided a private,
    /// fresh launch request. The platform supplies its app-private directory.
    #[cfg(all(feature = "devtools", not(target_arch = "wasm32")))]
    pub fn enable_devtools(
        &mut self,
        root: &std::path::Path,
        wake: Arc<dyn RuntimeWake>,
    ) -> std::io::Result<()> {
        if self.devtools.is_none() {
            self.devtools = devtools::MobileDevTools::start(root, &self.application, wake)?;
        }
        Ok(())
    }

    /// Runs completed async work. Call from the main thread after a wake.
    pub fn process_runtime_work(&mut self) {
        self.application.process_runtime_work();
        self.apply_window_commands();
        #[cfg(all(feature = "devtools", not(target_arch = "wasm32")))]
        if let Some(devtools) = &mut self.devtools {
            let surface = self
                .window
                .as_ref()
                .and_then(|window| window.surface.as_ref());
            if devtools.drain(&mut self.application, self.shared_gpu.as_ref(), surface) {
                self.devtools = None;
                if let Some(surface) = self
                    .window
                    .as_mut()
                    .and_then(|window| window.surface.as_mut())
                {
                    surface.set_draw_attribution(false);
                }
            }
            self.apply_window_commands();
        }
    }

    /// Supplies the host's non-reentrant Android capability query. The
    /// separate start request is drained after text input configuration.
    pub fn set_android_stylus_handwriting_query(&mut self, query: impl Fn() -> bool + 'static) {
        self.android_handwriting = Some(AndroidHandwritingHost {
            query: Rc::new(query),
            requested: Rc::default(),
        });
        if let Some(id) = self.window_id() {
            self.bind_android_handwriting(id);
        }
    }

    /// Whether the current window asked for Android stylus handwriting.
    pub fn take_android_stylus_handwriting_start(&mut self) -> bool {
        self.android_handwriting
            .as_ref()
            .is_some_and(|host| host.requested.replace(false))
    }

    fn bind_android_handwriting(&mut self, id: WindowId) {
        if let Some(host) = &self.android_handwriting {
            let query = host.query.clone();
            let requested = Rc::downgrade(&host.requested);
            self.application
                .set_window_android_stylus_handwriting_handler(
                    id,
                    move || query(),
                    move || {
                        if let Some(requested) = requested.upgrade() {
                            requested.set(true);
                        }
                    },
                );
        }
    }

    /// Drains platform sound and haptic requests in their original order.
    pub fn take_feedback(&mut self) -> Vec<MobileFeedback> {
        std::mem::take(&mut *self.feedback.borrow_mut())
    }

    /// The native surface was created or replaced.
    pub fn surface_created(&mut self, target: WindowSurfaceTarget, size: PhysicalSize, scale: f64) {
        self.reset_frame_cadence();
        self.pending_surface = Some((target, size, scale));
        self.bind_pending_surface();
    }

    /// The native surface changed size or density.
    pub fn surface_changed(&mut self, size: PhysicalSize, scale: f64) {
        if let Some((_, pending_size, pending_scale)) = self.pending_surface.as_mut() {
            *pending_size = size;
            *pending_scale = scale;
        }
        self.resize(size, scale);
    }

    /// Whether a new surface showed its first frame, or failed to, since the
    /// last call. A shell that keeps a launch screen up takes it away then.
    pub fn take_first_frame(&mut self) -> bool {
        let shown = self.first_frame == FirstFrame::Shown;
        if shown {
            self.first_frame = FirstFrame::Seen;
        }
        shown
    }

    /// The native surface is about to be destroyed. The renderer is dropped
    /// before this returns, as Android requires; the GPU device is kept.
    pub fn surface_destroyed(&mut self) {
        self.pending_surface = None;
        #[cfg(all(feature = "devtools", not(target_arch = "wasm32")))]
        if let Some(devtools) = &mut self.devtools
            && let Some(window) = &self.window
        {
            devtools.state.abandon_window_inspection(window.id);
        }
        self.reset_frame_cadence();
        self.renderer_retry_at = None;
        if let Some(shared) = &self.shared_gpu {
            // Video frames and the like need not stay in memory meanwhile.
            shared.gpu().release_textures();
        }
        if let Some(window) = self.window.as_mut()
            && window.surface.take().is_some()
        {
            self.application
                .invalidate_applied_window_system_ui_overlay_style(window.id);
            self.application
                .handle_window_event(WindowEvent::lifecycle(window.id, WindowLifecycle::Hidden));
        }
    }

    /// Handles a platform memory warning on the main thread. A detached
    /// Android surface leaves a reusable device behind, so trim the shared
    /// caches even without a renderer. Observers run after all locks drop.
    pub fn memory_warning(&mut self) {
        if let Some(shared) = &self.shared_gpu {
            let mut renderer = self
                .window
                .as_ref()
                .and_then(|window| window.surface.as_ref())
                .map(HostSurface::renderer);
            shared.trim_memory_pressure(renderer.as_deref_mut());
        }
        self.application.handle_memory_pressure();
    }

    /// Reports a tap on the iOS status bar, which asks for the page's top.
    pub fn status_bar_tap(&mut self) {
        self.application.handle_status_bar_tap();
    }

    /// Enters the Flutter lifecycle state reported by the shell. Pausing
    /// saves restoration data before this returns.
    pub fn app_lifecycle(&mut self, state: AppLifecycleState) {
        self.hidden = !matches!(
            state,
            AppLifecycleState::Resumed | AppLifecycleState::Inactive
        );
        if state != AppLifecycleState::Resumed {
            self.active_contacts.clear();
        }
        if self.hidden {
            #[cfg(all(feature = "devtools", not(target_arch = "wasm32")))]
            if let Some(devtools) = &mut self.devtools
                && let Some(window) = &self.window
            {
                devtools.state.abandon_window_inspection(window.id);
            }
            self.reset_frame_cadence();
        }
        self.application.handle_app_lifecycle(state);
    }

    fn reset_frame_cadence(&mut self) {
        self.active_contacts.clear();
        self.continuing_frames = false;
        if let Some(window) = &mut self.window {
            window.frame_pacer.reset();
        }
    }

    /// Native rate preference while there is an active contact or ongoing
    /// frame demand from a completed frame. Idle/hidden/detached surfaces
    /// return Automatic, letting the OS release the rate vote.
    #[must_use]
    pub fn native_frame_rate(&self) -> incular_platform::FrameRatePreference {
        use incular_platform::FrameRatePreference::Automatic;
        let Some(window) = &self.window else {
            return Automatic;
        };
        if window.frame_pacer.preference() == Automatic {
            return Automatic;
        }
        window.frame_pacer.native_preference(
            self.exact_frame_rate_supported,
            !self.hidden && window.surface.is_some(),
            self.continuing_frames && self.application.frame_requested(window.id),
            !self.active_contacts.is_empty(),
        )
    }

    /// Waits for the GPU to finish the frames it was given. iOS ends an app
    /// whose GPU work runs on in the background, so its shell calls this when
    /// the app gets there, after [`Self::app_lifecycle`] stopped new frames.
    pub fn finish_gpu_work(&self) {
        // The system gives the app about five seconds, and restoration data is
        // already saved. A frame takes milliseconds.
        const LIMIT: std::time::Duration = std::time::Duration::from_secs(1);
        if let Some(shared) = &self.shared_gpu
            && !shared.wait_for_submitted_work(LIMIT)
        {
            tracing::warn!("the GPU was still busy when the app left the screen");
        }
    }

    /// Replaces the system-provided environment (insets, text scale,
    /// brightness, locales) and republishes it to the runtime.
    pub fn set_environment(&mut self, environment: MobileEnvironment) {
        if self.environment != environment {
            self.environment = environment;
            self.publish_environment();
        }
    }

    /// Forwards one touch contact, or a mouse or stylus hover sample.
    pub fn touch(&mut self, sample: TouchSample) {
        let contact = (sample.device, sample.pointer);
        if !self.hidden {
            match sample.phase {
                PointerPhase::Down if !self.active_contacts.contains(&contact) => {
                    self.active_contacts.push(contact)
                }
                PointerPhase::Up | PointerPhase::Cancel => {
                    self.active_contacts.retain(|id| *id != contact)
                }
                _ => {}
            }
        }
        let scale = self.metrics.scale_factor as f32;
        let event = InputEvent::PointerWithMetadata {
            pointer: sample.pointer,
            device: sample.device,
            kind: sample.kind,
            buttons: sample.buttons,
            button: sample.button,
            sample: PointerSampleMetadata {
                pressure: sample.pressure,
                stylus: sample.stylus,
                ..PointerSampleMetadata::EMPTY
            },
            phase: sample.phase,
            position: Offset::new(sample.x as f32 / scale, sample.y as f32 / scale),
        };
        self.platform_event(PlatformEvent::InputAt {
            input: event,
            time: sample.time,
            embedder_id: sample.embedder_id,
        });
    }

    /// Forwards one scroll at the location reported by the shell.
    pub fn scroll(&mut self, sample: ScrollSample) {
        let scale = self.metrics.scale_factor as f32;
        let input = InputEvent::ScrollAt {
            position: Offset::new(sample.x as f32 / scale, sample.y as f32 / scale),
            delta: Offset::new(sample.delta_x as f32 / scale, sample.delta_y as f32 / scale),
        };
        self.platform_event(PlatformEvent::InputAt {
            input,
            time: sample.time,
            embedder_id: 0,
        });
    }

    /// Stops a scroll view from coasting: the user put a finger back on the
    /// trackpad. `x` and `y` are in physical pixels.
    pub fn cancel_scroll_inertia(&mut self, x: f64, y: f64) {
        if let Some(id) = self.window_id() {
            let scale = self.metrics.scale_factor as f32;
            let position = Offset::new(x as f32 / scale, y as f32 / scale);
            self.application.cancel_window_scroll_inertia(id, position);
        }
    }

    /// Forwards a platform event, such as a key, a text input action or the
    /// input method's editing state, to the bound window.
    pub fn platform_event(&mut self, event: PlatformEvent) {
        if let Some(window) = self.window.as_mut() {
            #[cfg(all(feature = "devtools", not(target_arch = "wasm32")))]
            if let Some(devtools) = &mut self.devtools
                && devtools.state.inspect_platform_input(
                    &self.application,
                    window.id,
                    Offset::ZERO,
                    false,
                    std::iter::once(&event),
                )
            {
                self.force_frame = true;
                return;
            }
            if let Some(surface) = &mut window.surface {
                match &event {
                    PlatformEvent::InputAt { time, .. } => {
                        window.frame_pacer.reset();
                        surface.note_input_at(*time);
                    }
                    PlatformEvent::Input(_)
                    | PlatformEvent::KeyboardInput { .. }
                    | PlatformEvent::TextInputAction(_)
                    | PlatformEvent::TextInputActionForClient { .. }
                    | PlatformEvent::TextEditingState(_)
                    | PlatformEvent::TextEditingStateForClient { .. } => {
                        window.frame_pacer.reset();
                        surface.note_input_at(Instant::now())
                    }
                    _ => {}
                }
            }
            self.application
                .handle_window_event(WindowEvent::platform(window.id, event));
        }
    }

    /// Offers a soft keyboard key to its client before the native fallback.
    pub fn ime_key(&mut self, client: TextInputClientId, event: KeyboardEvent) -> bool {
        self.window.as_ref().is_none_or(|window| {
            self.application
                .handle_window_ime_key(window.id, client, event)
        })
    }

    /// Forwards a hardware key, and reports whether the app used it.
    pub fn key(&mut self, event: KeyboardEvent, source: KeyboardInputSource) -> bool {
        let Some(window) = self.window.as_mut() else {
            return false;
        };
        if let Some(surface) = &mut window.surface {
            surface.note_input_at(Instant::now());
        }
        self.application.handle_window_key(window.id, event, source)
    }

    /// Moves the caret the user drags with iOS's keyboard trackpad.
    pub fn floating_cursor(&mut self, point: FlutterFloatingCursorPoint) -> bool {
        self.window.as_ref().is_some_and(|window| {
            self.application
                .update_window_floating_cursor(window.id, point)
        })
    }

    /// Where the field with the keyboard and its characters are.
    #[must_use]
    pub fn text_input_geometry(&self) -> Option<TextInputGeometry> {
        let window = self.window.as_ref()?;
        self.application.window_text_input_geometry(window.id)
    }

    /// The fields a pencil can write in inside `area`, with their bounds.
    #[must_use]
    pub fn handwriting_targets(&self, area: Rect) -> Vec<(String, Rect)> {
        self.window.as_ref().map_or_else(Vec::new, |window| {
            self.application.window_handwriting_targets(window.id, area)
        })
    }

    /// Reports what a pencil does. Returns whether it concerned a field.
    pub fn handwriting(&mut self, event: HandwritingEvent) -> bool {
        self.window
            .as_ref()
            .is_some_and(|window| self.application.handle_window_handwriting(window.id, event))
    }

    /// The fields of the form being filled in, for a password manager.
    #[must_use]
    pub fn autofill_fields(&self) -> Vec<AutofillField> {
        self.window.as_ref().map_or_else(Vec::new, |window| {
            self.application.window_autofill_fields(window.id)
        })
    }

    /// Takes the texts a password manager filled in.
    pub fn autofill(&mut self, values: Vec<(AutofillFieldId, String)>) {
        if let Some(window) = &self.window {
            self.application.autofill_window(window.id, values);
        }
    }

    /// The system made an earlier field's input view active again. Returns
    /// whether that field took the focus back.
    pub fn restore_text_input_focus(&mut self, client: TextInputClientId) -> bool {
        self.window.as_ref().is_some_and(|window| {
            self.application
                .restore_window_text_input_focus(window.id, client)
        })
    }

    /// Offers iOS's Live Text in the text menu; `start` opens it.
    pub fn set_live_text_input_handler(&mut self, start: impl Fn(TextInputClientId) + 'static) {
        self.live_text = Some(Rc::new(start));
        if let Some(id) = self.window_id() {
            self.bind_live_text(id);
        }
    }

    fn bind_live_text(&mut self, id: WindowId) {
        if let Some(start) = self.live_text.clone() {
            self.application
                .set_window_live_text_input_handler(id, move |client| start(client));
        }
    }

    /// Takes what the runtime asks of native views in the layout: create,
    /// place and dispose them, and give them their touches. The shell answers
    /// with [`PlatformEvent::PlatformView`].
    pub fn take_platform_view_commands(&mut self) -> Vec<PlatformViewCommand> {
        self.window.as_ref().map_or_else(Vec::new, |window| {
            self.application
                .take_window_platform_view_commands(window.id)
        })
    }

    /// Whether a touch at a place in physical pixels lands on a native view
    /// rather than on a widget in front of it.
    #[must_use]
    pub fn platform_view_at(&self, x: f64, y: f64) -> bool {
        self.window.as_ref().is_some_and(|window| {
            let scale = self.metrics.scale_factor;
            self.application.platform_view_at(
                window.id,
                Offset::new((x / scale) as f32, (y / scale) as f32),
            )
        })
    }

    /// Takes what the focused field can undo and redo, for the system's undo
    /// manager.
    pub fn take_undo_manager_commands(&mut self) -> Vec<UndoManagerCommand> {
        self.window.as_ref().map_or_else(Vec::new, |window| {
            self.application
                .take_window_undo_manager_commands(window.id)
        })
    }

    /// The system back button. Returns `false` when nothing in the app used
    /// it; the shell then leaves the app, as Flutter's `SystemNavigator.pop`.
    pub fn back_button(&mut self) -> bool {
        self.window
            .as_ref()
            .is_some_and(|window| self.application.handle_window_back_button(window.id))
    }

    /// Whether an earlier Back waited for a route's decision and now bubbles
    /// out of the app. The shell owns the fallback, as for an immediate Back.
    pub fn take_deferred_host_back(&mut self) -> bool {
        self.window
            .as_ref()
            .is_some_and(|window| self.application.take_window_deferred_host_back(window.id))
    }

    /// Whether the mounted framework will consume a Back action.
    #[must_use]
    pub fn framework_handles_back(&self) -> bool {
        self.window
            .as_ref()
            .is_some_and(|window| self.application.window_framework_handles_back(window.id))
    }

    /// Sends a single predictive Back stage to the mounted window.
    pub fn back_gesture(&mut self, event: incular_platform::BackGestureEvent) -> bool {
        self.window.as_ref().is_some_and(|window| {
            self.application
                .handle_window_back_gesture(window.id, event)
        })
    }

    /// Takes the text input commands (show the keyboard for a field, its new
    /// state, hide it) the runtime queued since the last call.
    pub fn take_text_input_commands(&mut self) -> Vec<TextInputCommand> {
        self.window.as_ref().map_or_else(Vec::new, |window| {
            self.application.take_window_text_input_commands(window.id)
        })
    }

    /// Takes user-selected dictionary, search, and share commands for the host.
    pub fn take_text_selection_actions(
        &mut self,
    ) -> Vec<incular_platform::TextSelectionActionRequest> {
        self.window.as_ref().map_or_else(Vec::new, |window| {
            self.application
                .take_window_text_selection_actions(window.id)
        })
    }

    /// Takes what a native text menu should do, in order.
    pub fn take_system_context_menu_requests(
        &mut self,
    ) -> Vec<incular_platform::SystemContextMenuRequest> {
        self.window.as_ref().map_or_else(Vec::new, |window| {
            self.application
                .take_window_system_context_menu_commands(window.id)
                .iter()
                .map(incular_platform::SystemContextMenuCommand::request)
                .collect()
        })
    }

    /// The native text menu went away: an item was chosen or the user
    /// touched elsewhere.
    pub fn system_context_menu_dismissed(&mut self) {
        if let Some(id) = self.window_id() {
            self.application.window_system_context_menu_dismissed(id);
        }
    }

    /// Runs a custom item of the native text menu. Returns whether the menu
    /// still had it.
    pub fn perform_system_context_menu_action(&mut self, action: &str) -> bool {
        self.window_id().is_some_and(|id| {
            self.application
                .perform_window_system_context_menu_action(id, action)
        })
    }

    /// Takes text-processing actions explicitly pressed by the user.
    pub fn take_process_text_requests(&mut self) -> Vec<incular_platform::ProcessTextRequest> {
        self.window.as_ref().map_or_else(Vec::new, |window| {
            self.application
                .take_window_process_text_requests(window.id)
        })
    }

    /// Completes a previously drained request on the current surface.
    pub fn complete_process_text_request(&mut self, token: u64, succeeded: bool) {
        if let Some(window) = self.window.as_ref() {
            self.application
                .complete_window_process_text_request(window.id, token, succeeded);
        }
    }

    /// Delivers a successful result for a text-processing request on this surface.
    pub fn complete_process_text_result(&mut self, token: u64, text: Option<String>) {
        if let Some(window) = self.window.as_ref() {
            self.application
                .complete_window_process_text_result(window.id, token, text);
        }
    }

    /// Takes the system bar style the app or its annotations asked for since the
    /// last call, to apply on the platform.
    pub fn take_system_ui_overlay_style(&mut self) -> Option<SystemUiOverlayStyle> {
        let window = self.window.as_ref()?;
        self.application
            .take_window_system_ui_overlay_style(window.id)
    }

    /// Takes the changes to the system interface the app asked for since the
    /// last call: rotations, system bars and the app switcher's label.
    pub fn take_system_chrome_commands(&mut self) -> Vec<SystemChromeCommand> {
        std::mem::take(&mut self.system_chrome)
    }

    /// The user brought the system bars back, or they hid again.
    pub fn system_ui_changed(&mut self, visible: bool) {
        self.application.handle_system_ui_change(visible);
    }

    /// Installs the system clipboard, replacing the runtime's in-memory one,
    /// so copy, cut and paste reach other apps.
    pub fn set_clipboard(&mut self, clipboard: Box<dyn Clipboard>) {
        match self.window.as_ref() {
            Some(window) => self.application.set_window_clipboard(window.id, clipboard),
            None => self.clipboard = Some(clipboard),
        }
    }

    /// Runs one frame if the runtime asked for one. Returns whether the shell
    /// should schedule another frame callback.
    pub fn frame(&mut self, now: Instant) -> bool {
        self.application.process_simulation_requests();
        self.apply_window_commands();
        if self.hidden {
            return false;
        }
        self.replace_lost_renderer(now);
        if self.renderer_retry_at.is_some() {
            return true;
        }
        let Some(window) = self.window.as_mut() else {
            return false;
        };
        let Some(surface) = window.surface.as_mut() else {
            return false;
        };
        let id = window.id;
        let wanted = self.force_frame || self.application.frame_requested(id);
        if !wanted || !surface.retry().attempt_due(now) {
            return surface.retry().retry_at().is_some();
        }
        if window
            .frame_pacer
            .wait_until(now, wanted, self.force_frame)
            .is_some()
            && !self.application.window_has_urgent_frame_work(id, now)
        {
            return true;
        }
        window.frame_pacer.admitted(now);
        self.force_frame = false;
        self.application.note_frame_requested(id);
        if self.application.simulation_capture_pending(id) {
            surface.request_capture();
        }
        let logical = surface.metrics().logical_size();
        #[cfg(all(feature = "devtools", not(target_arch = "wasm32")))]
        if let Some(devtools) = &mut self.devtools {
            devtools.state.begin_deep_frame(&mut self.application, id);
        }
        match self
            .application
            .run_window_frame_at(id, Constraints::tight(logical), now)
        {
            Ok(Some((list, frame))) => {
                #[cfg(all(feature = "devtools", not(target_arch = "wasm32")))]
                let mut list = list;
                #[cfg(not(all(feature = "devtools", not(target_arch = "wasm32"))))]
                let _ = frame;
                #[cfg(all(feature = "devtools", not(target_arch = "wasm32")))]
                if let Some(devtools) = &mut self.devtools {
                    devtools.state.frame_update(&self.application, id);
                    devtools.state.paint_overlay(id, logical, &mut list);
                    surface.set_draw_attribution(devtools.state.streams_frames());
                }
                let outcome = surface.present_at(&mut self.application, list, now);
                #[cfg(all(feature = "devtools", not(target_arch = "wasm32")))]
                if let Some(devtools) = &mut self.devtools
                    && let PresentOutcome::Presented {
                        stats,
                        gpu,
                        sources,
                    } = &outcome
                {
                    // The physical refresh interval is not supplied by this
                    // host; leave it unknown rather than inventing 60 Hz.
                    devtools.state.frame_presented(
                        &mut self.application,
                        id,
                        None,
                        &frame,
                        stats,
                        *gpu,
                        sources,
                    );
                }
                if let PresentOutcome::Failed(error) = &outcome {
                    incular_core::FlutterError::report_unhandled(
                        "incular-mobile",
                        format!("Incular renderer error: {error}"),
                    );
                }
                // A launch screen must not hide an app that cannot draw.
                if self.first_frame == FirstFrame::Awaited
                    && matches!(
                        outcome,
                        PresentOutcome::Presented { .. } | PresentOutcome::Failed(_)
                    )
                {
                    self.first_frame = FirstFrame::Shown;
                }
            }
            Ok(None) => self.application.note_presented(id, false),
            Err(error) => {
                incular_core::FlutterError::report_unhandled(
                    "incular-mobile",
                    format!("Incular runtime error: {error}"),
                );
                self.application
                    .fail_simulation_frame(id, error.to_string());
            }
        }
        if let Some(mut renderer) = surface.idle_renderer()
            && renderer
                .idle_trim_deadline()
                .is_some_and(|deadline| now >= deadline)
        {
            renderer.trim_idle();
        }
        #[cfg(all(feature = "devtools", not(target_arch = "wasm32")))]
        if let Some(devtools) = &mut self.devtools {
            devtools.state.stream_tree_updates(&self.application);
            devtools.flush_tree(&self.application);
            self.force_frame |= devtools.state.wants_redraw(id);
        }
        self.continuing_frames = self.application.frame_requested(id);
        if !self.continuing_frames {
            window.frame_pacer.reset();
        }
        self.force_frame || self.continuing_frames || surface.retry().retry_at().is_some()
    }

    /// Whether the runtime has work for the next frame callback.
    #[must_use]
    pub fn wants_frame(&self) -> bool {
        !self.hidden
            && self.window.as_ref().is_some_and(|window| {
                self.renderer_retry_at.is_some()
                    || window.surface.is_some()
                        && (self.force_frame || self.application.frame_requested(window.id))
            })
    }

    /// Earliest delayed frame for the currently attached native surface.
    #[must_use]
    pub fn frame_deadline(&self) -> Option<Instant> {
        let window = self.window.as_ref().filter(|_| !self.hidden)?;
        window.surface.as_ref()?;
        self.application.frame_deadline(window.id)
    }

    /// Arms the existing main-thread wake for an idle native display driver.
    /// Hosts with their own timed looper (such as Android) can instead use
    /// [Self::frame_deadline]. Returns immediate demand for the display
    /// callback. The host rechecks that demand when the timer wakes it.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn sync_delayed_frame_wake(&mut self) -> bool {
        let wants_frame = self.wants_frame();
        let deadline = if wants_frame {
            None
        } else {
            self.frame_deadline()
        };
        self.delayed_frame_wake
            .sync(deadline, || self.application.tokio_handle());
        wants_frame
    }

    fn apply_window_commands(&mut self) {
        for command in self.application.take_native_window_commands() {
            match command {
                NativeWindowCommand::Create { window_id, options } => {
                    self.create_window(window_id, options);
                }
                NativeWindowCommand::Operate(command) => self.operate_window(command),
            }
        }
    }

    fn create_window(&mut self, id: WindowId, options: WindowOptions) {
        if self.window.is_some() {
            // A phone shows one Incular view per screen.
            let _ = self.application.record_platform_operation_error(
                id,
                PlatformOperationError::with_context(
                    incular_platform::PlatformOperationErrorKind::Unsupported,
                    "mobile hosts present only the application's first window",
                ),
            );
            let _ = self.application.close_window(id);
            return;
        }
        let preference = if options
            .frame_rate
            .supported(self.exact_frame_rate_supported)
        {
            options.frame_rate
        } else {
            let _ = self.application.record_platform_operation_error(
                id,
                PlatformOperationError::with_context(
                    incular_platform::PlatformOperationErrorKind::Unsupported,
                    "native exact frame-rate preference requires Android 11 or iOS 15",
                ),
            );
            incular_platform::FrameRatePreference::Automatic
        };
        self.window = Some(BoundWindow {
            id,
            options,
            frame_pacer: incular_host::FramePacer::new(preference),
            surface: None,
        });
        if let Some(sound) = self.application.window_system_sound(id) {
            let pending = Rc::downgrade(&self.feedback);
            sound.bind_host(move |effect| {
                if let Some(pending) = pending.upgrade() {
                    pending.borrow_mut().push(MobileFeedback::Sound(effect));
                }
            });
        }
        let pending = Rc::downgrade(&self.feedback);
        self.application
            .set_window_haptic_feedback_handler(id, move |effect| {
                if let Some(pending) = pending.upgrade() {
                    pending.borrow_mut().push(MobileFeedback::Haptic(effect));
                }
            });
        self.bind_android_handwriting(id);
        self.bind_live_text(id);
        self.bind_services(id);
        self.bind_semantics(id);
        if let Some(clipboard) = self.clipboard.take() {
            self.application.set_window_clipboard(id, clipboard);
        }
        self.publish_metrics();
        self.publish_environment();
        self.bind_pending_surface();
    }

    fn operate_window(&mut self, command: WindowCommand) {
        let mut supported = true;
        if command.operation == incular_platform::WindowOperation::RequestRedraw {
            self.force_frame = true;
        } else if let incular_platform::WindowOperation::SetFrameRate(preference) =
            command.operation
        {
            supported = preference.supported(self.exact_frame_rate_supported)
                && self.window.as_mut().is_some_and(|window| {
                    window.frame_pacer.set_preference(preference);
                    true
                });
        } else if let Some(command) = SystemChromeCommand::from_operation(command.operation) {
            self.system_chrome.push(command);
        } else {
            supported = false;
        }
        if let Some(request_id) = command.request_id {
            let result = if supported {
                Ok(())
            } else {
                Err(PlatformOperationError::unsupported())
            };
            let _ = self
                .application
                .complete_native_operation(NativeOperationCompletion::new(
                    command.window_id,
                    request_id,
                    result,
                ));
        }
    }

    /// Makes a new renderer when the GPU device was lost, or when the last
    /// attempt to make one failed and its time has come.
    fn replace_lost_renderer(&mut self, now: Instant) {
        let lost = self
            .shared_gpu
            .as_ref()
            .is_some_and(|shared| shared.gpu().is_lost());
        if lost {
            incular_core::FlutterError::report_unhandled(
                "incular-mobile",
                "Incular lost the GPU device and makes a new one",
            );
            if let Some(window) = self.window.as_mut() {
                window.surface = None;
            }
            // Also asks the sources of external textures to let go of it.
            self.shared_gpu = None;
            let delay = self.device_losses.note(now);
            if delay.is_some() && SharedGpuContext::give_up_backend() {
                tracing::warn!("the GPU devices of this driver do not last; trying another one");
            }
            self.renderer_retry_at = Some(now + delay.unwrap_or_default());
        }
        if self.renderer_retry_at.is_some_and(|at| at <= now) {
            self.renderer_retry_at = None;
            self.bind_pending_surface();
        }
    }

    fn bind_pending_surface(&mut self) {
        let Some(window) = self.window.as_mut() else {
            return;
        };
        let Some((target, size, scale)) = self.pending_surface.clone() else {
            return;
        };
        // The old renderer must go before a new surface is created for the
        // same native window.
        window.surface = None;
        let (renderer, shared) = loop {
            // A device that cannot draw on the screen is dropped here, and
            // its hold on the native window with it.
            let existing = self.shared_gpu.take();
            let new_device = existing.is_none();
            let created = pollster::block_on(incular_host::create_renderer(
                existing,
                target.clone(),
                size,
                window.options.transparency_mode,
                window.options.background_color,
            ));
            let error = match created {
                Ok(created) => break created,
                Err(error) => error,
            };
            // Another driver may work. The device of before tells nothing of
            // its driver, so a new one gets a try first.
            if new_device && !SharedGpuContext::give_up_backend() {
                incular_core::FlutterError::report_unhandled(
                    "incular-mobile",
                    format!("Incular renderer initialization failed: {error}"),
                );
                // A driver that restarts may need a moment.
                let delay = Duration::from_millis(100 << self.renderer_failures.min(6));
                self.renderer_retry_at = Some(Instant::now() + delay);
                self.renderer_failures = self.renderer_failures.saturating_add(1);
                return;
            }
            tracing::warn!("Incular tries another graphics driver: {error}");
        };
        self.renderer_failures = 0;
        self.renderer_retry_at = None;
        self.first_frame = FirstFrame::Awaited;
        self.shared_gpu = Some(shared);
        let metrics = WindowMetrics::new(size, scale);
        // The embedder presents on the platform's frame callback thread; a
        // compositor thread is not wired up on mobile yet (ROADMAP.md).
        window.frame_pacer.reset();
        window.surface = Some(HostSurface::new(window.id, renderer, metrics));
        let id = window.id;
        self.application
            .invalidate_applied_window_system_ui_overlay_style(id);
        self.application
            .handle_window_event(WindowEvent::lifecycle(id, WindowLifecycle::Visible));
        self.metrics = metrics;
        self.publish_metrics();
        self.publish_environment();
        self.force_frame = true;
    }

    fn resize(&mut self, size: PhysicalSize, scale: f64) {
        self.metrics = WindowMetrics::new(size, scale);
        let Some(window) = self.window.as_mut() else {
            return;
        };
        let redraw = window
            .surface
            .as_mut()
            .map(|surface| surface.resize(size, scale))
            .is_some_and(|resized| resized.redraw);
        self.publish_metrics();
        self.publish_environment();
        self.force_frame |= redraw;
    }

    fn publish_metrics(&mut self) {
        if let Some(window) = self.window.as_ref() {
            self.application.handle_window_event(WindowEvent::platform(
                window.id,
                PlatformEvent::Metrics(self.metrics),
            ));
        }
    }

    fn publish_environment(&mut self) {
        if let Some(window) = self.window.as_ref() {
            self.application.set_window_briefly_show_password(
                window.id,
                self.environment.briefly_show_password.unwrap_or(true),
            );
            let environment = self.environment.snapshot(self.metrics);
            self.application.handle_window_event(WindowEvent::platform(
                window.id,
                PlatformEvent::Environment(environment),
            ));
        }
    }
}
