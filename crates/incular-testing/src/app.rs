//! An application that runs inside a test, without a window.

use incular_config::{
    ApplicationDefaults, Brightness, Constraints, Locale, TargetPlatform, TextDirection,
};
use incular_core::{
    Code, Color, InputEvent, KeyState, Modifiers, Offset, PointerPhase, Rect, Size,
    time::{self, Duration, Instant, ManualClock},
};
use incular_platform::{
    PhysicalSize, PlatformEvent, WindowEvent, WindowId, WindowLifecycle, WindowMetrics,
};
use incular_runtime::{
    Application, BuildContext, RuntimeWake, Screenshot, SimulationError, simulated_key,
};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{Directionality, Widget};
use std::{
    cell::RefCell,
    collections::BTreeSet,
    sync::{Arc, Condvar, Mutex, PoisonError},
};

/// The largest picture of an app that was given no size.
const LARGEST_NATURAL_SIZE: Size = Size {
    width: 800.,
    height: 600.,
};
const FRAME: Duration = Duration::from_nanos(16_666_667);
/// How much time [`TestApp::settle`] lets pass for an animation that never
/// ends, such as a spinner. The app then shows the same moment every time.
const LONGEST_ANIMATION: Duration = Duration::from_secs(5);
/// How long the app waits in real time for work off the UI thread, such as
/// decoding an image file, and for async tasks, which may never end.
const LONGEST_JOB: Duration = Duration::from_secs(30);
const LONGEST_TASK: Duration = Duration::from_secs(1);

/// An application that runs inside a test: no window, no event loop, and
/// time that passes only when the test says so.
///
/// Text uses the bundled Inter font and none of the system's, and frames are
/// drawn by the system's software renderer where it has one, so
/// [`assert_matches_image`](crate::assert_matches_image) can compare the app
/// with one saved picture on every system.
///
/// ```no_run
/// use incular_testing::{TestApp, assert_matches_image};
/// use incular_widgets::Text;
///
/// let mut app = TestApp::new(|_| Text::new("Hello").into()).size(320., 200.);
/// assert_matches_image(&mut app, "hello");
/// ```
///
/// Every action first lets the app finish what it was doing: animations run
/// to their end and images load. After [`advance`](Self::advance) it stays at
/// that moment until the next action.
pub struct TestApp {
    build: Option<Build>,
    // Dropped before the thread's clock and fonts are restored.
    app: Option<Application>,
    size: Option<Size>,
    scale: f64,
    platform: TargetPlatform,
    background: Color,
    brightness: Brightness,
    text_scale: f32,
    locale: Option<Locale>,
    text_direction: TextDirection,
    reduced_motion: bool,
    allows_missing_glyphs: bool,
    missing_glyphs: BTreeSet<char>,
    /// The test chose this moment with `advance`.
    held: bool,
    wake: Arc<Wake>,
    clock: ManualClock,
    _thread: ThreadSettings,
}

type Build = Box<dyn FnMut(&mut BuildContext) -> Widget>;

impl TestApp {
    /// An app that shows what `build` returns, like
    /// [`Application::new`]. It is built when it is first used.
    ///
    /// Without a [`size`](Self::size) it is as large as its content, up to
    /// 800 × 600 logical pixels.
    #[must_use]
    pub fn new(build: impl FnMut(&mut BuildContext) -> Widget + 'static) -> Self {
        Self {
            build: Some(Box::new(build)),
            app: None,
            size: None,
            scale: 1.,
            platform: TargetPlatform::Linux,
            background: ApplicationDefaults::DEFAULT.background_color,
            brightness: Brightness::Light,
            text_scale: 1.,
            locale: None,
            text_direction: TextDirection::Ltr,
            reduced_motion: false,
            allows_missing_glyphs: false,
            missing_glyphs: BTreeSet::new(),
            held: false,
            wake: Arc::default(),
            clock: ManualClock::start(),
            _thread: ThreadSettings::install(TargetPlatform::Linux),
        }
    }

    /// The size of the window in logical pixels. Resizes a running app.
    #[must_use]
    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.size = Some(Size::new(width, height));
        self.environment_changed();
        self
    }

    /// Physical pixels per logical pixel, 1 unless set.
    ///
    /// # Panics
    /// Panics if `scale` is not a positive number.
    #[must_use]
    pub fn scale(mut self, scale: f64) -> Self {
        assert!(
            scale.is_finite() && scale > 0.,
            "a test app's scale must be positive, not {scale}"
        );
        self.scale = scale;
        self.environment_changed();
        self
    }

    /// The platform whose conventions adaptive widgets follow: Linux unless
    /// set, whichever system runs the test. Call it before the app is used.
    /// Builds without debug assertions always follow their own system.
    #[must_use]
    pub fn platform(mut self, platform: TargetPlatform) -> Self {
        self.platform = platform;
        TargetPlatform::set_debug_default_override(Some(platform));
        self
    }

    /// The color of the window behind the app: black, as in a real window,
    /// unless set. [`Color::TRANSPARENT`] keeps the app's own transparency.
    #[must_use]
    pub fn background(mut self, color: Color) -> Self {
        self.background = color;
        self
    }

    /// Reports the dark system theme to the app.
    #[must_use]
    pub fn dark(self) -> Self {
        self.brightness(Brightness::Dark)
    }

    /// The system theme the app sees, light unless set.
    #[must_use]
    pub fn brightness(mut self, brightness: Brightness) -> Self {
        self.brightness = brightness;
        self.environment_changed();
        self
    }

    /// The system's text size preference, 1 unless set.
    #[must_use]
    pub fn text_scale(mut self, scale: f32) -> Self {
        self.text_scale = scale;
        self.environment_changed();
        self
    }

    /// The language the system asks for.
    #[must_use]
    pub fn locale(mut self, locale: Locale) -> Self {
        self.locale = Some(locale);
        self.environment_changed();
        self
    }

    /// The reading direction around the app, left to right unless set. Call
    /// it before the app is used.
    #[must_use]
    pub fn text_direction(mut self, direction: TextDirection) -> Self {
        self.text_direction = direction;
        self.environment_changed();
        self
    }

    /// Whether the system asks for less motion.
    #[must_use]
    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced_motion = reduced;
        self.environment_changed();
        self
    }

    /// Adds a TrueType or OpenType font, for [`include_bytes!`] data. It
    /// draws the text that names its family, and every character Inter lacks.
    #[must_use]
    pub fn font(self, bytes: &'static [u8]) -> Self {
        register_font(bytes);
        self
    }

    /// Draws a box for a character that no font has. Otherwise
    /// [`picture`](Self::picture) panics, since the app would look different
    /// from what its users see.
    #[must_use]
    pub fn allow_missing_glyphs(mut self) -> Self {
        self.allows_missing_glyphs = true;
        self
    }

    /// Taps the visible widget with this label: its text, its semantic label
    /// or a text field's placeholder.
    ///
    /// # Panics
    /// Panics if there is none, and lists the labels there are.
    #[track_caller]
    pub fn tap(&mut self, label: &str) -> &mut Self {
        let at = self.find(label);
        self.tap_at(center(at))
    }

    /// Taps at a point in logical pixels.
    pub fn tap_at(&mut self, position: Offset) -> &mut Self {
        self.ready();
        for phase in [PointerPhase::Move, PointerPhase::Down, PointerPhase::Up] {
            self.input(InputEvent::Pointer { phase, position });
        }
        self.held = false;
        self
    }

    /// Moves the mouse over the visible widget with this label.
    ///
    /// # Panics
    /// Panics if there is none, and lists the labels there are.
    #[track_caller]
    pub fn hover(&mut self, label: &str) -> &mut Self {
        let position = center(self.find(label));
        self.input(InputEvent::Pointer {
            phase: PointerPhase::Move,
            position,
        });
        self.held = false;
        self
    }

    /// Turns the mouse wheel over the visible widget with this label, by
    /// logical pixels.
    ///
    /// # Panics
    /// Panics if there is none, and lists the labels there are.
    #[track_caller]
    pub fn scroll(&mut self, label: &str, delta: Offset) -> &mut Self {
        let position = center(self.find(label));
        self.input(InputEvent::ScrollAt { position, delta });
        self.held = false;
        self
    }

    /// Types into the focused text field.
    pub fn type_text(&mut self, text: &str) -> &mut Self {
        self.ready();
        self.input(InputEvent::Text(text.to_owned()));
        self.held = false;
        self
    }

    /// Presses and releases a key.
    pub fn press(&mut self, key: Code) -> &mut Self {
        self.press_with(Modifiers::default(), key)
    }

    /// Presses and releases a key while `modifiers` are held.
    pub fn press_with(&mut self, modifiers: Modifiers, key: Code) -> &mut Self {
        self.ready();
        for state in [KeyState::Down, KeyState::Up] {
            self.input(InputEvent::Key(simulated_key(state, key, modifiers)));
        }
        self.held = false;
        self
    }

    /// Where the visible widget with this label is, in logical pixels.
    ///
    /// # Panics
    /// Panics if there is none, and lists the labels there are.
    #[track_caller]
    pub fn find(&mut self, label: &str) -> Rect {
        self.ready();
        let window = self.window();
        match self.app().find_label(window, label) {
            Ok(bounds) => bounds,
            Err(SimulationError::ElementNotFound(_)) => {
                let labels: BTreeSet<String> =
                    self.labels().into_iter().map(|(_, label)| label).collect();
                panic!("nothing visible is labeled {label:?}; the labels are {labels:?}")
            }
            Err(error) => panic!("cannot look for {label:?}: {error}"),
        }
    }

    /// Whether a visible widget has this label.
    pub fn shows(&mut self, label: &str) -> bool {
        self.ready();
        let window = self.window();
        self.app().find_label(window, label).is_ok()
    }

    /// Lets this much time pass, frame by frame, and holds the app at that
    /// moment, for a picture in the middle of an animation.
    ///
    /// Timers of async tasks keep real time.
    pub fn advance(&mut self, duration: Duration) -> &mut Self {
        self.mount();
        // Input that came just before starts its animations now.
        self.frame();
        let end = time::now() + duration;
        while let left = end.saturating_duration_since(time::now())
            && !left.is_zero()
        {
            self.clock.advance(left.min(FRAME));
            self.frame();
        }
        self.held = true;
        self
    }

    /// Runs animations to their end and waits for images and tasks. Actions
    /// and pictures do this themselves, except after
    /// [`advance`](Self::advance).
    ///
    /// An animation that never ends runs for five seconds of the app's time,
    /// so a spinner is always at the same angle.
    pub fn settle(&mut self) -> &mut Self {
        self.mount();
        let end = time::now() + LONGEST_ANIMATION;
        loop {
            self.frame();
            while self.wants_frame() && time::now() < end {
                self.clock.advance(FRAME);
                self.frame();
            }
            if time::now() >= end || !self.wait_for_work() {
                break;
            }
        }
        self.held = false;
        self
    }

    /// The app as it looks now, drawn off screen.
    ///
    /// # Panics
    /// Panics if there is no renderer, or no font for a character on screen.
    #[track_caller]
    pub fn picture(&mut self) -> Picture {
        self.ready();
        let missing: String = self.missing_glyphs.iter().collect();
        assert!(
            missing.is_empty() || self.allows_missing_glyphs,
            "no font in this test draws {missing:?}; add one with \
             `.font(include_bytes!(..))`, or draw boxes with `.allow_missing_glyphs()`"
        );
        let scale = self.scale;
        let scene = self
            .runtime(|runtime| runtime.tree_mut().record_painted_view_for_image(scale))
            .expect("the app has painted a frame");
        let frame = with_renderer(|renderer| renderer.capture_layer_image(&scene))
            .unwrap_or_else(|error| panic!("cannot draw the app off screen: {error}"));
        let mut rgba8 = frame.rgba8;
        paint_behind(&mut rgba8, self.background);
        let pixels = Screenshot::from_rgba8(frame.width, frame.height, rgba8)
            .expect("a captured frame has its size");
        Picture {
            pixels,
            scale,
            labels: self.labels(),
        }
    }

    /// The application, for state that this type has no method for.
    pub fn application(&mut self) -> &mut Application {
        self.ready();
        self.app()
    }

    fn ready(&mut self) {
        self.mount();
        if !self.held {
            self.settle();
        }
    }

    fn mount(&mut self) {
        let Some(mut build) = self.build.take() else {
            return;
        };
        let direction = self.text_direction;
        // An app sets its own direction further down; a lone widget has none.
        let mut app = Application::new(move |cx| Directionality::new(direction, build(cx)).into())
            .expect("the app's widget tree is valid");
        app.set_wake_handler(self.wake.clone());
        let window = app.primary_window();
        app.set_semantics_enabled(window, true);
        app.handle_window_event(WindowEvent::lifecycle(window, WindowLifecycle::Focused));
        app.with_window_runtime(window, |runtime| {
            runtime.set_debug_deterministic_cursor(true);
        });
        self.app = Some(app);
        if self.size.is_none() {
            self.size = Some(LARGEST_NATURAL_SIZE);
            self.environment_changed();
            self.lay_out(Constraints::loose(LARGEST_NATURAL_SIZE));
            let natural = self
                .runtime(|runtime| runtime.tree().root_layout_size())
                .unwrap_or(LARGEST_NATURAL_SIZE);
            self.size = Some(Size::new(
                natural.width.ceil().max(1.),
                natural.height.ceil().max(1.),
            ));
        }
        self.environment_changed();
    }

    /// Tells a running app about its window and system settings.
    fn environment_changed(&mut self) {
        let (Some(app), Some(size)) = (&mut self.app, self.size) else {
            return;
        };
        let window = app.primary_window();
        let physical = |length: f32| (f64::from(length) * self.scale).round().max(1.) as u32;
        let metrics = WindowMetrics::new(
            PhysicalSize::new(physical(size.width), physical(size.height)),
            self.scale,
        );
        app.handle_window_event(WindowEvent::platform(
            window,
            PlatformEvent::Metrics(metrics),
        ));
        let mut environment = app
            .with_window_runtime(window, |runtime| runtime.environment())
            .expect("the test app's window is open");
        environment.brightness = self.brightness;
        environment.text_scale = self.text_scale;
        environment.text_direction = self.text_direction;
        environment.reduced_motion = self.reduced_motion;
        if let Some(locale) = &self.locale {
            environment.locales = vec![locale.clone()];
        }
        app.set_window_environment(window, environment);
        self.held = false;
    }

    fn frame(&mut self) {
        self.app().process_runtime_work_at(time::now());
        let size = self.size.expect("a mounted app has a size");
        self.lay_out(Constraints::tight(size));
    }

    fn lay_out(&mut self, constraints: Constraints) {
        let window = self.window();
        let app = self.app();
        let drawn = app
            .run_window_frame_at(window, constraints, time::now())
            .unwrap_or_else(|error| panic!("the app cannot draw a frame: {error}"));
        app.note_presented(window, drawn.is_some());
        // No desktop is there to carry these out.
        drop(app.take_native_window_commands());
        self.missing_glyphs
            .extend(incular_text::take_missing_characters());
    }

    fn wants_frame(&mut self) -> bool {
        let window = self.window();
        self.app().frame_requested(window)
    }

    /// Waits for work off the UI thread to report back. False when there is
    /// none, or none that ends soon.
    fn wait_for_work(&mut self) -> bool {
        // Nothing else runs while a browser's page waits.
        if cfg!(target_arch = "wasm32") {
            return false;
        }
        let started = self.pending_work();
        let limit = match started {
            (0, 0) => return false,
            (0, _) => LONGEST_TASK,
            _ => LONGEST_JOB,
        };
        let end = Instant::now() + limit;
        while Instant::now() < end {
            if self.wake.wait(Duration::from_millis(5)) || self.pending_work() != started {
                return true;
            }
        }
        false
    }

    /// Jobs on other threads, which end, and async tasks, which may not.
    fn pending_work(&mut self) -> (usize, usize) {
        self.runtime(|runtime| {
            let tasks = runtime.runtime_diagnostics();
            (tasks.active_blocking_jobs, tasks.active_tracked_tasks)
        })
    }

    fn input(&mut self, event: InputEvent) {
        let window = self.window();
        self.app()
            .handle_window_event(WindowEvent::platform(window, PlatformEvent::Input(event)));
    }

    /// The semantic labels on screen, largest widget first.
    fn labels(&mut self) -> Vec<(Rect, String)> {
        let mut labels: Vec<(Rect, String)> = self.runtime(|runtime| {
            runtime
                .tree()
                .semantics()
                .iter()
                .filter_map(|(_, node)| Some((node.bounds, node.label.clone()?)))
                .filter(|(_, label)| !label.trim().is_empty())
                .collect()
        });
        let area = |bounds: &Rect| bounds.size.width * bounds.size.height;
        labels.sort_by(|(left, _), (right, _)| area(right).total_cmp(&area(left)));
        labels
    }

    fn runtime<R>(&mut self, access: impl FnOnce(&mut incular_runtime::Runtime) -> R) -> R {
        let window = self.window();
        self.app()
            .with_window_runtime(window, access)
            .expect("the test app's window is open")
    }

    fn app(&mut self) -> &mut Application {
        self.app.as_mut().expect("the test app is mounted")
    }

    fn window(&mut self) -> WindowId {
        self.app().primary_window()
    }
}

/// What a test compares: pixels, and what they show.
#[derive(Clone, Debug)]
pub struct Picture {
    pub(crate) pixels: Screenshot,
    pub(crate) scale: f64,
    /// In logical pixels, largest first.
    pub(crate) labels: Vec<(Rect, String)>,
}

impl Picture {
    /// The pixels.
    #[must_use]
    pub const fn pixels(&self) -> &Screenshot {
        &self.pixels
    }
}

/// Something a picture can be taken of: a [`TestApp`], any widget, or a
/// [`Picture`] made from the [`Screenshot`] of a real window.
pub trait Pictured {
    /// Takes the picture.
    fn picture(self) -> Picture;
}

impl Pictured for &mut TestApp {
    fn picture(self) -> Picture {
        TestApp::picture(self)
    }
}

impl Pictured for TestApp {
    fn picture(mut self) -> Picture {
        Self::picture(&mut self)
    }
}

impl Pictured for Picture {
    fn picture(self) -> Picture {
        self
    }
}

impl From<Screenshot> for Picture {
    fn from(pixels: Screenshot) -> Self {
        Self {
            pixels,
            scale: 1.,
            labels: Vec::new(),
        }
    }
}

impl<W: Into<Widget>> Pictured for W {
    fn picture(self) -> Picture {
        let widget = self.into();
        TestApp::new(move |_| widget.clone()).picture()
    }
}

/// Puts `background` behind straight-alpha pixels.
fn paint_behind(rgba8: &mut [u8], background: Color) {
    let below = f32::from(background.alpha) / 255.;
    for [red, green, blue, alpha] in rgba8.as_chunks_mut::<4>().0 {
        let above = f32::from(*alpha) / 255.;
        let covered = above + below * (1. - above);
        if *alpha == 255 || covered == 0. {
            continue;
        }
        let channels = [
            (red, background.red),
            (green, background.green),
            (blue, background.blue),
        ];
        for (channel, behind) in channels {
            let mixed = f32::from(*channel) * above + f32::from(behind) * below * (1. - above);
            *channel = (mixed / covered).round() as u8;
        }
        *alpha = (covered * 255.).round() as u8;
    }
}

fn center(bounds: Rect) -> Offset {
    Offset::new(
        bounds.origin.x + bounds.size.width / 2.,
        bounds.origin.y + bounds.size.height / 2.,
    )
}

/// Runs `draw` with the renderer that every test of this process shares:
/// opening a GPU device takes longer than most tests do.
fn with_renderer<R>(
    draw: impl FnOnce(&mut WgpuRenderer) -> Result<R, String>,
) -> Result<R, String> {
    static RENDERER: Mutex<Option<WgpuRenderer>> = Mutex::new(None);

    if cfg!(target_arch = "wasm32") {
        return Err(
            "a browser cannot read a frame back at once; run picture tests on Windows, \
                    macOS or Linux"
                .into(),
        );
    }
    let mut slot = RENDERER.lock().unwrap_or_else(PoisonError::into_inner);
    // Taken out meanwhile: a renderer that panics is not used again.
    let mut renderer = match slot.take() {
        Some(renderer) => renderer,
        None => pollster::block_on(WgpuRenderer::new_headless_software()).map_err(|error| {
            let fix = if cfg!(target_os = "linux") {
                "; install Mesa's software Vulkan driver (`mesa-vulkan-drivers` on Debian and \
                 Ubuntu)"
            } else {
                ""
            };
            format!("no renderer: {error}{fix}")
        })?,
    };
    let result = draw(&mut renderer);
    *slot = Some(renderer);
    result
}

/// Settings of this thread that a test app changes and puts back.
struct ThreadSettings {
    system_fonts: bool,
    platform: Option<TargetPlatform>,
}

impl ThreadSettings {
    fn install(platform: TargetPlatform) -> Self {
        let settings = Self {
            system_fonts: incular_text::set_system_fonts_enabled(false),
            platform: TargetPlatform::debug_default_override(),
        };
        TargetPlatform::set_debug_default_override(Some(platform));
        register_font(incular_assets::INTER);
        settings
    }
}

impl Drop for ThreadSettings {
    fn drop(&mut self) {
        incular_text::set_system_fonts_enabled(self.system_fonts);
        TargetPlatform::set_debug_default_override(self.platform);
    }
}

/// Registers a font once for this thread's text engines.
fn register_font(bytes: &'static [u8]) {
    thread_local! {
        static REGISTERED: RefCell<Vec<*const [u8]>> = const { RefCell::new(Vec::new()) };
    }
    REGISTERED.with_borrow_mut(|fonts| {
        let font = std::ptr::from_ref(bytes);
        if !fonts.iter().any(|known| std::ptr::eq(*known, font)) {
            fonts.push(font);
            incular_text::register_application_font(bytes);
        }
    });
}

/// Lets the test wait until work off its thread has something to tell.
#[derive(Default)]
struct Wake {
    woken: Mutex<bool>,
    signal: Condvar,
}

impl Wake {
    /// False when nothing woke it in time.
    fn wait(&self, limit: Duration) -> bool {
        let woken = self.woken.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut woken, _) = self
            .signal
            .wait_timeout_while(woken, limit, |woken| !*woken)
            .unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *woken)
    }
}

impl RuntimeWake for Wake {
    fn wake(&self) {
        *self.woken.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.signal.notify_all();
    }
}
