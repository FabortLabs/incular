//! An application that runs inside a test, without a window.

use incular_config::{
    ApplicationDefaults, Brightness, Constraints, Locale, TargetPlatform, TextDirection,
};
use incular_core::{
    Code, Color, InputEvent, KeyState, Modifiers, Offset, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Rect, Size,
    time::{self, Duration, Instant, ManualClock},
};
use incular_platform::{
    PhysicalSize, PlatformEvent, WindowEvent, WindowId, WindowLifecycle, WindowMetrics,
};
use incular_runtime::{
    Application, BuildContext, RuntimeWake, Screenshot, TestClock, simulated_key,
};
use incular_wgpu::{GlyphHinting, WgpuRenderer};
use incular_widgets::{Directionality, Widget};

mod accessibility;
mod finders;
mod gestures;
pub use finders::Finder;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    sync::{Arc, Condvar, Mutex, PoisonError},
};

/// The largest picture of an app that was given no size.
const LARGEST_NATURAL_SIZE: Size = Size {
    width: 800.,
    height: 600.,
};
/// Text as on Linux, Android and the web. Windows and Apple's systems fit
/// glyphs to the pixels in other ways, so their own look is not the same.
const TEXT: GlyphHinting = GlyphHinting::Light;
const FRAME: Duration = Duration::from_nanos(16_666_667);
/// How much time [`TestApp::settle`] lets pass for an animation that never
/// ends, such as a spinner. The app then shows the same moment every time.
const LONGEST_ANIMATION: Duration = Duration::from_secs(5);
/// How long the app waits in real time, each time it settles, for work off the
/// UI thread, such as decoding an image file, and for async tasks, which may
/// never end.
const LONGEST_JOB: Duration = Duration::from_secs(30);
const LONGEST_TASK: Duration = Duration::from_secs(1);
/// How many frames in a row may each bring a change without any time passing.
const LONGEST_CHAIN: u32 = 20;
// Prevent hostile or accidentally tiny periodic virtual timers from creating
// billions of headless frames in one settle/advance call.
const MAX_VIRTUAL_TURNS: u32 = 32_768;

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
///
/// Each app has its own clock and platform, so a test may use several in turn.
/// A [`font`](Self::font) is there for all of them.
pub struct TestApp {
    build: Option<Build>,
    app: Option<Application>,
    /// Set by the test. Otherwise the app is as large as its content.
    size: Option<Size>,
    window_size: Size,
    scale: f64,
    platform: TargetPlatform,
    background: Color,
    brightness: Brightness,
    text_scale: f32,
    locale: Option<Locale>,
    text_direction: TextDirection,
    reduced_motion: bool,
    allows_missing_glyphs: bool,
    /// The characters no font has, and whether a label had them when they were
    /// laid out.
    missing_glyphs: BTreeMap<char, bool>,
    /// The test chose this moment with `advance`.
    held: bool,
    /// The work that was left when the app settled. `None` after a change.
    settled: Option<(usize, usize)>,
    /// Frames that the test's own calls had asked for when it last used an app,
    /// such as opening an overlay. They change no signal.
    asked: u64,
    /// The size of the content when the window was last fitted to it.
    natural: Option<Size>,
    wake: Arc<Wake>,
    now: Instant,
    clock: TestClock,
    /// While the app runs.
    inside: Option<Inside>,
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
            window_size: LARGEST_NATURAL_SIZE,
            scale: 1.,
            platform: TargetPlatform::Linux,
            background: ApplicationDefaults::DEFAULT.background_color,
            brightness: Brightness::Light,
            text_scale: 1.,
            locale: None,
            text_direction: TextDirection::Ltr,
            reduced_motion: false,
            allows_missing_glyphs: false,
            missing_glyphs: BTreeMap::new(),
            held: false,
            settled: None,
            asked: 0,
            natural: None,
            wake: Arc::default(),
            now: time::now(),
            clock: TestClock::default(),
            inside: None,
        }
    }

    /// Runs `act` with this app's clock and platform on the thread, and
    /// puts back what was there.
    fn inside<R>(&mut self, act: impl FnOnce(&mut Self) -> R) -> R {
        if self.inside.is_some() {
            return act(self);
        }
        let asked = Inside::asked_outside();
        if asked != self.asked {
            self.asked = asked;
            self.settled = None;
        }
        let _task_clock = self.clock.enter();
        self.inside = Some(Inside::enter(self.platform, self.now));
        let result = catch_unwind(AssertUnwindSafe(|| {
            let result = act(self);
            if self.app.is_some() {
                // The next app on this thread forgets them.
                self.collect_missing_glyphs();
            }
            result
        }));
        self.now = time::now();
        self.inside = None;
        result.unwrap_or_else(|panic| resume_unwind(panic))
    }

    /// The size of the window in logical pixels. Resizes a running app. Without
    /// it the app is as large as its content, and stays so when that changes.
    #[must_use]
    pub fn size(mut self, width: f32, height: f32) -> Self {
        let size = Size::new(width, height);
        self.size = Some(size);
        self.window_size = size;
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
    /// set, whichever system runs the test. On Android and iOS a tap is a
    /// finger's. Call it before the app is used.
    ///
    /// Builds without debug assertions always follow their own system, and an
    /// app of another platform panics in them.
    #[must_use]
    pub fn platform(mut self, platform: TargetPlatform) -> Self {
        self.platform = platform;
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
    /// draws the text that names its family, and every character Inter lacks,
    /// in every app of this test from now on.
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
    pub fn tap(&mut self, label: impl Into<Finder>) -> &mut Self {
        let at = self.find(label);
        self.tap_at(center(at))
    }

    /// Taps at a point in logical pixels.
    pub fn tap_at(&mut self, position: Offset) -> &mut Self {
        let is_touch = matches!(self.platform, TargetPlatform::Android | TargetPlatform::Ios);
        let finger = |phase, buttons| InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 1,
            kind: PointerDeviceKind::Touch,
            buttons,
            button: None,
            sample: PointerSampleMetadata::default(),
            phase,
            position,
        };
        let mouse = |phase| InputEvent::Pointer { phase, position };
        self.act(if is_touch {
            vec![finger(PointerPhase::Down, 1), finger(PointerPhase::Up, 0)]
        } else {
            vec![
                mouse(PointerPhase::Move),
                mouse(PointerPhase::Down),
                mouse(PointerPhase::Up),
            ]
        })
    }

    /// Sends input to the app once it is ready for it.
    fn act(&mut self, events: impl IntoIterator<Item = InputEvent>) -> &mut Self {
        self.inside(|app| {
            app.ready();
            for event in events {
                app.input(event);
            }
        });
        self
    }

    /// Moves the mouse over the visible widget with this label.
    ///
    /// # Panics
    /// Panics if there is none, and lists the labels there are.
    #[track_caller]
    pub fn hover(&mut self, label: impl Into<Finder>) -> &mut Self {
        let position = center(self.find(label));
        self.act([InputEvent::Pointer {
            phase: PointerPhase::Move,
            position,
        }])
    }

    /// Turns the mouse wheel over the visible widget with this label, by
    /// logical pixels.
    ///
    /// # Panics
    /// Panics if there is none, and lists the labels there are.
    #[track_caller]
    pub fn scroll(&mut self, label: impl Into<Finder>, delta: Offset) -> &mut Self {
        let position = center(self.find(label));
        self.act([InputEvent::ScrollAt { position, delta }])
    }

    /// Types into the focused text field.
    pub fn type_text(&mut self, text: &str) -> &mut Self {
        self.act([InputEvent::Text(text.to_owned())])
    }

    /// Presses and releases a key.
    pub fn press(&mut self, key: Code) -> &mut Self {
        self.press_with(Modifiers::default(), key)
    }

    /// Presses and releases a key while `modifiers` are held.
    pub fn press_with(&mut self, modifiers: Modifiers, key: Code) -> &mut Self {
        let press = |state| InputEvent::Key(simulated_key(state, key, modifiers));
        self.act([press(KeyState::Down), press(KeyState::Up)])
    }

    /// Lets this much time pass, frame by frame, and holds the app at that
    /// moment, for a picture in the middle of an animation.
    ///
    /// Framework sleep timers follow the same test clock; external I/O and
    /// blocking work keep real time.
    pub fn advance(&mut self, duration: Duration) -> &mut Self {
        self.inside(|app| {
            app.mount();
            // Input that came just before starts its animations now.
            app.frame();
            app.elapse(duration);
            app.fit_window();
            app.settled = None;
            app.held = true;
        });
        self
    }

    /// Waits for images and tasks, and runs animations to their end. Actions
    /// and pictures do this themselves, except after
    /// [`advance`](Self::advance).
    ///
    /// An animation that never ends runs for five seconds of the app's time
    /// after the last change, so a spinner is always at the same angle. Work on
    /// other threads has 30 seconds of real time, and async tasks, which may
    /// never end, have one.
    pub fn settle(&mut self) -> &mut Self {
        self.inside(|app| {
            app.mount();
            app.settle_now();
        });
        self
    }

    fn settle_now(&mut self) {
        let started = Instant::now();
        let (tasks_until, jobs_until) = (started + LONGEST_TASK, started + LONGEST_JOB);
        let mut end = time::now() + LONGEST_ANIMATION;
        let mut idle_turns = 0;
        let mut ready_turns = 0;
        let mut virtual_turns = 0;
        loop {
            self.frame();
            // A virtual sleep does not wait on a real worker or spend the
            // wall-clock task budget. Unlike external I/O, we know exactly
            // when the next result may become available.
            if self.clock.has_ready_work() {
                ready_turns += 1;
                if ready_turns > LONGEST_CHAIN {
                    break;
                }
                continue;
            }
            ready_turns = 0;
            if let Some(delay) = self.clock.next_timer() {
                virtual_turns += 1;
                assert!(
                    virtual_turns <= MAX_VIRTUAL_TURNS,
                    "too many virtual timer turns in one settle"
                );
                let left = end.saturating_duration_since(time::now());
                if left.is_zero() {
                    self.fit_window();
                    break;
                }
                let step = if self.wants_frame() {
                    delay.min(FRAME)
                } else {
                    delay
                };
                self.pass(step.min(left));
                continue;
            }
            // First, so that a spinner does not turn for as long as the work
            // that it stands for takes.
            let is_idle = self.pending_work() == (0, 0);
            idle_turns = if is_idle { idle_turns + 1 } else { 0 };
            // A ticker that tells its listeners in every frame would go on for
            // ever while no time passes.
            if idle_turns <= LONGEST_CHAIN && self.wait_for_work(tasks_until, jobs_until) {
                end = time::now() + LONGEST_ANIMATION;
                continue;
            }
            let left = self.pending_work();
            while self.wants_frame() && time::now() < end && self.pending_work() == left {
                self.pass(FRAME);
            }
            let resized = self.fit_window();
            let started_work = self.pending_work() != left;
            if !(resized || started_work) || Instant::now() >= jobs_until {
                break;
            }
        }
        // An endless animation told its listeners in the last frame too. That
        // is no change.
        self.wake.wait(Duration::ZERO);
        self.held = false;
        self.settled = Some(self.pending_work());
    }

    /// Whether nothing happened since the app settled.
    fn is_settled(&mut self) -> bool {
        let left = self.pending_work();
        self.settled == Some(left)
            && !self.wake.is_woken()
            && !self.clock.has_ready_work()
            && !self.runtime(|runtime| runtime.has_unshown_changes())
    }

    /// Advances the gesture/animation and task clocks together.
    fn pass(&mut self, by: Duration) {
        if let Some(inside) = &self.inside {
            inside.clock.advance(by);
        }
        self.clock.advance(by);
        self.frame();
    }

    /// Timers may fire between display frame boundaries, including sequential
    /// short sleeps. Pump ready tasks before moving to the next exact deadline.
    fn elapse(&mut self, duration: Duration) {
        let end = time::now() + duration;
        let mut turns = 0;
        loop {
            turns += 1;
            assert!(
                turns <= MAX_VIRTUAL_TURNS,
                "too many virtual timer turns in one advance"
            );
            for _ in 0..LONGEST_CHAIN {
                if !self.clock.has_ready_work() {
                    break;
                }
                self.frame();
            }
            assert!(
                !self.clock.has_ready_work(),
                "a headless task kept waking without waiting"
            );
            let left = end.saturating_duration_since(time::now());
            if left.is_zero() {
                break;
            }
            let until_frame = if self.wants_frame() {
                left.min(FRAME)
            } else {
                left
            };
            let step = self
                .clock
                .next_timer()
                .unwrap_or(until_frame)
                .min(until_frame);
            self.pass(step);
        }
    }

    /// The app as it looks now, drawn off screen.
    ///
    /// # Panics
    /// Panics if there is no renderer, or no font for a character on screen.
    #[track_caller]
    pub fn picture(&mut self) -> Picture {
        self.inside(Self::draw)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    fn draw(&mut self) -> Result<Picture, String> {
        self.ready();
        if self.held {
            // What the test changed since then shows, at the same moment.
            self.frame();
            self.fit_window();
        }
        let labels = self.labels();
        let on_screen =
            |character: &char| labels.iter().any(|(_, label)| label.contains(*character));
        let missing: String = self
            .missing_glyphs
            .iter()
            // One that had a label and has none now is gone.
            .filter(|(character, had_label)| !**had_label || on_screen(character))
            .map(|(character, _)| character)
            .collect();
        if !missing.is_empty() && !self.allows_missing_glyphs {
            return Err(format!(
                "no font in this test draws {missing:?}; add one with \
                 `.font(include_bytes!(..))`, or draw boxes with `.allow_missing_glyphs()`"
            ));
        }
        if self.window_size.width < 1. || self.window_size.height < 1. {
            return Err("the app has no size of its own; give it one with `.size(..)`".into());
        }
        let scale = self.scale;
        let scene = self
            .runtime(|runtime| runtime.tree_mut().record_painted_view_for_image(scale))
            .expect("the app has painted a frame");
        let frame = with_renderer(|renderer| renderer.capture_layer_image(&scene))
            .map_err(|error| format!("cannot draw the app off screen: {error}"))?;
        let mut rgba8 = frame.rgba8;
        paint_behind(&mut rgba8, self.background);
        let pixels = Screenshot::from_rgba8(frame.width, frame.height, rgba8)
            .expect("a captured frame has its size");
        Ok(Picture {
            pixels,
            scale,
            labels,
        })
    }

    /// Runs `access` with the application, for state that this type has no
    /// method for.
    pub fn with_application<R>(&mut self, access: impl FnOnce(&mut Application) -> R) -> R {
        self.inside(|app| {
            app.ready();
            app.settled = None;
            access(app.app())
        })
    }

    fn ready(&mut self) {
        self.mount();
        if !self.held && !self.is_settled() {
            self.settle_now();
        }
    }

    // Like drawing, a query at a held timestamp must see mutations the test
    // made after advance, without letting time pass.
    fn ready_for_query(&mut self) {
        self.ready();
        if self.held {
            self.frame();
            self.fit_window();
        }
    }

    fn mount(&mut self) {
        let Some(mut build) = self.build.take() else {
            return;
        };
        assert!(
            TargetPlatform::current() == self.platform,
            "a build without debug assertions follows its own platform, {:?}, and this app \
             wants {:?}; run the test without `--release`",
            TargetPlatform::current(),
            self.platform
        );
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
        self.environment_changed();
    }

    /// Makes the window of an app without a size as large as its content.
    /// Answers whether that changed.
    fn fit_window(&mut self) -> bool {
        if self.size.is_some() {
            return false;
        }
        let natural = self
            .runtime(|runtime| runtime.tree().root_layout_size())
            .unwrap_or_default();
        let natural = Size::new(natural.width.ceil(), natural.height.ceil());
        let before = self.natural.replace(natural);
        // Content that follows the window would shrink with it for ever. So only
        // a side that changed by itself changes the window.
        let mut size = self.window_size;
        if before.is_none_or(|before| before.width != natural.width) {
            size.width = natural.width;
        }
        if before.is_none_or(|before| before.height != natural.height) {
            size.height = natural.height;
        }
        if size == self.window_size {
            return false;
        }
        self.window_size = size;
        let held = self.held;
        self.environment_changed();
        self.held = held;
        self.frame();
        // How the content took that.
        let natural = self
            .runtime(|runtime| runtime.tree().root_layout_size())
            .unwrap_or_default();
        self.natural = Some(Size::new(natural.width.ceil(), natural.height.ceil()));
        true
    }

    /// Tells a running app about its window and system settings.
    fn environment_changed(&mut self) {
        self.inside(Self::tell_environment);
    }

    fn tell_environment(&mut self) {
        let size = self.window_size;
        let Some(app) = &mut self.app else {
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
        self.settled = None;
    }

    fn frame(&mut self) {
        self.clock.pump();
        self.app().process_runtime_work_at(time::now());
        let constraints = match self.size {
            Some(size) => Constraints::tight(size),
            None => Constraints::loose(LARGEST_NATURAL_SIZE),
        };
        let window = self.window();
        let app = self.app();
        let drawn = app
            .run_window_frame_at(window, constraints, time::now())
            .unwrap_or_else(|error| panic!("the app cannot draw a frame: {error}"));
        app.note_presented(window, drawn.is_some());
        // No desktop is there to carry these out.
        drop(app.take_native_window_commands());
        // Builders may have started a task during this frame. Register its
        // sleep against this moment, before the test advances the clock.
        if self.clock.pump() {
            // An immediate completion started by the builder is delivered
            // at this timestamp even when advance was zero.
            self.app().process_runtime_work_at(time::now());
        }
        self.collect_missing_glyphs();
    }

    fn collect_missing_glyphs(&mut self) {
        let missing = incular_text::take_missing_characters();
        if !missing.is_empty() {
            let labels = self.labels();
            for character in missing {
                let has_label = labels.iter().any(|(_, label)| label.contains(character));
                self.missing_glyphs.insert(character, has_label);
            }
        }
    }

    fn wants_frame(&mut self) -> bool {
        let window = self.window();
        self.app().frame_requested(window)
    }

    /// Waits for work off the UI thread to report back. False when there is
    /// none, or none that ends in time.
    fn wait_for_work(&mut self, tasks_until: Instant, jobs_until: Instant) -> bool {
        // Nothing else runs while a browser's page waits.
        if cfg!(target_arch = "wasm32") {
            return false;
        }
        let started = self.pending_work();
        let until = match started {
            // It may have ended just now.
            (0, 0) => return Instant::now() < jobs_until && self.wake.wait(Duration::ZERO),
            (0, _) => tasks_until,
            _ => jobs_until,
        };
        while Instant::now() < until {
            if self.clock.has_ready_work()
                || self.wake.wait(Duration::from_millis(5))
                || self.pending_work() != started
            {
                return true;
            }
        }
        // What came last does not make the app unsettled again.
        self.wake.wait(Duration::ZERO);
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
        self.held = false;
        self.settled = None;
        let window = self.window();
        self.app().handle_window_event(WindowEvent::platform(
            window,
            PlatformEvent::InputAt {
                input: event,
                time: time::now(),
                embedder_id: 0,
            },
        ));
    }

    /// The semantic labels on screen, largest widget first.
    fn labels(&mut self) -> Vec<(Rect, String)> {
        let mut labels: Vec<(Rect, String)> = self.runtime(|runtime| {
            let tree = runtime.tree();
            if tree.content_sensitivity() != incular_config::ContentSensitivity::NotSensitive {
                return Vec::new();
            }
            tree.semantics()
                .iter()
                .filter(|(_, node)| !node.state.hidden && !node.state.obscured)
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

impl Drop for TestApp {
    fn drop(&mut self) {
        // Its widgets may look at the clock as they go.
        self.inside(|app| app.app = None);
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
        None => pollster::block_on(WgpuRenderer::new_headless_software(TEXT)).map_err(|error| {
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

/// The thread while an app runs on it. Puts back what was there before.
struct Inside {
    clock: ManualClock,
    system_fonts: bool,
    platform: Option<TargetPlatform>,
    asked: u64,
}

thread_local! {
    /// Frames that were asked for while an app ran, which are its own affair.
    static ASKED_INSIDE: Cell<u64> = const { Cell::new(0) };
}

impl Inside {
    /// How many frames the tests of this thread asked for from outside.
    fn asked_outside() -> u64 {
        incular_runtime::frame_request_count() - ASKED_INSIDE.get()
    }

    fn enter(platform: TargetPlatform, now: Instant) -> Self {
        let inside = Self {
            clock: ManualClock::at(now),
            system_fonts: incular_text::set_system_fonts_enabled(false),
            platform: TargetPlatform::debug_default_override(),
            asked: Self::asked_outside(),
        };
        TargetPlatform::set_debug_default_override(Some(platform));
        register_font(incular_assets::INTER);
        // Another app may have reported the same ones.
        incular_text::forget_missing_characters();
        inside
    }
}

impl Drop for Inside {
    fn drop(&mut self) {
        incular_text::set_system_fonts_enabled(self.system_fonts);
        TargetPlatform::set_debug_default_override(self.platform);
        ASKED_INSIDE.set(incular_runtime::frame_request_count() - self.asked);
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

    fn is_woken(&self) -> bool {
        *self.woken.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl RuntimeWake for Wake {
    fn wake(&self) {
        *self.woken.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.signal.notify_all();
    }
}
