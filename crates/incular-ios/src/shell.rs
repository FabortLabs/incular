//! UIKit classes and the main-thread engine they drive.
//!
//! `run_application` registers the classes, stores the application and calls
//! `UIApplicationMain`. The generated `Info.plist` names
//! `IncularSceneDelegate` as the scene delegate, which creates the window,
//! the view controller and the Metal-backed `IncularView` for each scene.
//! Phase 1 binds the application's first window to the first scene's view.
//!
//! UIKit calls back into its delegates while it handles a request, so the
//! engine is never borrowed while one is made: running the engine queues
//! [`Effect`]s, which are applied once it is free.

mod accessibility;
mod background;
mod clipboard;
mod content_protection;
mod controller;
mod cursor;
mod environment;
mod feedback;
mod files;
mod icon;
mod keyboard;
mod launch;
mod links;
mod permissions;
mod platform_views;
mod pointers;
mod scene;
mod screen;
mod selection;
mod share;
mod spelling;
mod text_input;
mod undo;
mod view;

use crate::{accessibility::ElementChanges, pointer_shape::PointerShape};
use block2::RcBlock;
use controller::IncularViewController;
use incular_config::ContentSensitivity;
use incular_core::time::Instant;
use incular_mobile::{MobileEngine, MobileEnvironment, MobileFeedback, SystemChromeCommand};
use incular_platform::{
    PlatformViewCommand, SystemContextMenuRequest, SystemUiOverlayStyle, TextInputCommand,
    TextSelectionActionRequest, UndoManagerCommand,
};
use incular_runtime::{Application, RuntimeWake};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{AnyThread, ClassType, define_class, msg_send, sel};
use objc2_foundation::{
    MainThreadMarker, NSBundle, NSNotification, NSNumber, NSOperationQueue, NSRunLoop,
    NSRunLoopCommonModes, NSString,
};
use objc2_quartz_core::{CADisplayLink, CAFrameRateRange, CAFrameRateRangeDefault};
use objc2_ui_kit::{UIApplication, UIScreen, UIViewController};
pub(crate) use platform_views::register as register_view_factory;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    ptr::NonNull,
    rc::Rc,
    sync::Arc,
};
use view::IncularView;

struct IosShell {
    engine: MobileEngine,
    display_link: Retained<CADisplayLink>,
    applied_frame_rate: incular_platform::FrameRatePreference,
    surface_bound: bool,
    /// Until the first scene connects and tells how the last session ended.
    launching: bool,
    environment: MobileEnvironment,
}

impl IosShell {
    /// Changes what the system reports and hands it to the engine.
    fn update_environment(&mut self, update: impl FnOnce(&mut MobileEnvironment)) {
        update(&mut self.environment);
        self.engine.set_environment(self.environment.clone());
    }

    /// Takes what the engine asks of UIKit.
    fn take_effects(&mut self) -> Vec<Effect> {
        let engine = &mut self.engine;
        let mut effects = Vec::new();
        effects.extend(
            engine
                .take_text_input_commands()
                .into_iter()
                .map(Effect::TextInput),
        );
        effects.extend(
            engine
                .take_undo_manager_commands()
                .into_iter()
                .map(Effect::Undo),
        );
        effects.extend(engine.take_feedback().into_iter().map(Effect::Feedback));
        effects.extend(
            engine
                .take_system_ui_overlay_style()
                .map(Effect::OverlayStyle),
        );
        effects.extend(
            engine
                .take_mouse_cursor()
                .map(|cursor| Effect::Cursor(cursor.into())),
        );
        effects.extend(
            engine
                .take_system_chrome_commands()
                .into_iter()
                .map(Effect::Chrome),
        );
        effects.extend(
            engine
                .take_text_selection_actions()
                .into_iter()
                .map(Effect::Selection),
        );
        effects.extend(
            engine
                .take_system_context_menu_requests()
                .into_iter()
                .map(Effect::TextMenu),
        );
        // Before the elements, which refer to the views.
        effects.extend(
            engine
                .take_platform_view_commands()
                .into_iter()
                .map(Effect::NativeView),
        );
        effects.extend(engine.take_first_frame().then_some(Effect::FirstFrame));
        effects.extend(accessibility::sync(engine));
        effects
    }
}

/// A request the engine makes of UIKit.
enum Effect {
    TextInput(TextInputCommand),
    /// Hides the keyboard unless another field took it over.
    ReleaseKeyboard,
    Undo(UndoManagerCommand),
    Feedback(MobileFeedback),
    OverlayStyle(SystemUiOverlayStyle),
    Cursor(PointerShape),
    Chrome(SystemChromeCommand),
    Selection(TextSelectionActionRequest),
    TextMenu(SystemContextMenuRequest),
    /// Reads text for the focused field with the camera.
    LiveText,
    NativeView(PlatformViewCommand),
    /// Tells the engine when a native view took the focus.
    NativeFocus,
    /// Takes the launch screen away.
    FirstFrame,
    Accessibility(ElementChanges),
}

impl Effect {
    fn apply(self) {
        match self {
            Self::TextInput(command) => text_input::apply(command),
            Self::ReleaseKeyboard => text_input::release_abandoned(),
            Self::Undo(command) => undo::apply(&command),
            Self::Feedback(feedback) => feedback::apply(feedback),
            Self::OverlayStyle(style) => {
                if let Some(controller) = controller() {
                    controller.set_overlay_style(style);
                }
            }
            Self::Cursor(shape) => cursor::show(shape),
            Self::Chrome(command) => {
                if let Some(controller) = controller() {
                    controller.apply(command);
                }
            }
            Self::Selection(request) => selection::perform(&request),
            Self::TextMenu(request) => text_input::show_menu(request),
            Self::LiveText => text_input::start_live_text(),
            Self::NativeView(command) => platform_views::apply(&command),
            Self::NativeFocus => platform_views::report_focus(),
            Self::FirstFrame => launch::uncover(),
            Self::Accessibility(changes) => accessibility::apply(changes),
        }
    }
}

thread_local! {
    static PENDING: RefCell<Option<Application>> = const { RefCell::new(None) };
    static SHELL: RefCell<Option<IosShell>> = const { RefCell::new(None) };
    /// The view controller of the scene the application is or was shown in.
    static CONTROLLER: RefCell<Option<Retained<IncularViewController>>> =
        const { RefCell::new(None) };
    static EFFECTS: RefCell<VecDeque<Effect>> = const { RefCell::new(VecDeque::new()) };
    static APPLYING: Cell<bool> = const { Cell::new(false) };
    static IN_FRAME: Cell<bool> = const { Cell::new(false) };
    /// The object timers and other threads send messages to. It lives as long
    /// as the process.
    static TARGET: Cell<Option<&'static IncularTarget>> = const { Cell::new(None) };
}

fn controller() -> Option<Retained<IncularViewController>> {
    CONTROLLER.with_borrow(Clone::clone)
}

/// The controller in front, which UIKit lets present another. One that is
/// closing cannot.
pub(crate) fn front_controller() -> Option<Retained<UIViewController>> {
    let mut front: Retained<UIViewController> = controller()?.into_super();
    while let Some(next) = front.presentedViewController() {
        if next.isBeingDismissed() {
            break;
        }
        front = next;
    }
    Some(front)
}

fn view() -> Option<Retained<IncularView>> {
    controller()?.incular_view()
}

/// Runs `f` on the engine and queues what it asks of UIKit. `None` before the
/// engine starts, or when UIKit calls back while it runs.
fn run_engine<R>(f: impl FnOnce(&mut IosShell) -> R) -> Option<R> {
    let (result, effects) = SHELL.with(|shell| {
        let mut shell = shell.try_borrow_mut().ok()?;
        let shell = shell.as_mut()?;
        let result = f(shell);
        Some((result, shell.take_effects()))
    })?;
    EFFECTS.with_borrow_mut(|queue| queue.extend(effects));
    Some(result)
}

/// Runs `f` on the engine, then does what it asks of UIKit.
fn with_shell<R>(f: impl FnOnce(&mut IosShell) -> R) -> Option<R> {
    let result = run_engine(f);
    apply_effects();
    update_display_link();
    result
}

/// Like [`with_shell`] for UIKit's text input callbacks, which must return
/// before the field or the keyboard change again. The effects wait for the
/// next turn of the run loop.
fn defer<R>(f: impl FnOnce(&mut IosShell) -> R) -> Option<R> {
    let result = run_engine(f);
    if EFFECTS.with_borrow(|queue| !queue.is_empty())
        && let Some(target) = TARGET.get()
    {
        // SAFETY: `applyEffects:` takes one object argument, which may be nil.
        unsafe {
            let _: () = msg_send![
                target,
                performSelectorOnMainThread: sel!(applyEffects:),
                withObject: std::ptr::null::<AnyObject>(),
                waitUntilDone: false
            ];
        }
    }
    update_display_link();
    result
}

fn push_effect(effect: Effect) {
    EFFECTS.with_borrow_mut(|queue| queue.push_back(effect));
}

/// Applies the queued effects in order. An effect that runs the engine again
/// queues its effects behind the others. What the app asks before the first
/// scene connects, such as its orientations, waits for that scene.
fn apply_effects() {
    if controller().is_none() || APPLYING.replace(true) {
        return;
    }
    while let Some(effect) = EFFECTS.with_borrow_mut(VecDeque::pop_front) {
        effect.apply();
    }
    APPLYING.set(false);
}

/// Runs the display link only for immediate work. An idle deadline wakes
/// the shell once through the existing main-thread selector.
fn update_display_link() {
    if IN_FRAME.get() {
        return;
    }
    SHELL.with(|shell| {
        let Ok(mut shell) = shell.try_borrow_mut() else {
            return;
        };
        if let Some(shell) = shell.as_mut() {
            let wants_frame = shell.engine.sync_delayed_frame_wake();
            let preference = shell.engine.native_frame_rate();
            if preference != shell.applied_frame_rate {
                apply_frame_rate(
                    &shell.display_link,
                    preference,
                    MainThreadMarker::new().expect("main thread"),
                );
                shell.applied_frame_rate = preference;
            }
            shell
                .display_link
                .setPaused(!wants_frame && !keyboard::is_moving());
        }
    });
}

/// Hands work completed on Tokio threads to the main thread.
struct MainThreadWake(NonNull<AnyObject>);

// SAFETY: the target is a leaked `IncularTarget` that lives for the rest
// of the process, and `performSelectorOnMainThread:` may be sent from any
// thread.
unsafe impl Send for MainThreadWake {}
// SAFETY: see `Send`; the pointer is never dereferenced in Rust.
unsafe impl Sync for MainThreadWake {}

impl RuntimeWake for MainThreadWake {
    fn wake(&self) {
        // SAFETY: the receiver is alive for the process lifetime and
        // `wake:` takes one object argument, which may be nil.
        unsafe {
            let _: () = msg_send![
                self.0.as_ptr(),
                performSelectorOnMainThread: sel!(wake:),
                withObject: std::ptr::null::<AnyObject>(),
                waitUntilDone: false
            ];
        }
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "IncularTarget"]
    struct IncularTarget;

    impl IncularTarget {
        #[unsafe(method(step:))]
        fn step(&self, link: &CADisplayLink) {
            IN_FRAME.set(true);
            let field = with_shell(|shell| {
                keyboard::step(shell, link);
                shell.engine.frame(Instant::now());
                shell.engine.text_input_geometry()
            });
            if let Some(field) = field.flatten() {
                text_input::follow_field(&field);
            }
            IN_FRAME.set(false);
            update_display_link();
        }

        #[unsafe(method(wake:))]
        fn wake(&self, _argument: Option<&AnyObject>) {
            with_shell(|shell| shell.engine.process_runtime_work());
        }

        #[unsafe(method(applyEffects:))]
        fn apply_effects(&self, _argument: Option<&AnyObject>) {
            apply_effects();
            update_display_link();
        }

        #[unsafe(method(keyboardChanged:))]
        fn keyboard_changed(&self, notification: &NSNotification) {
            keyboard::changed(notification);
        }

        #[unsafe(method(settingsChanged:))]
        fn settings_changed(&self, _notification: &NSNotification) {
            environment::refresh();
        }
    }
);

/// The main queue runs work between the run loop's callbacks, never inside one.
fn install_ui_thread() {
    incular_platform::device::install_ui_thread(|work| {
        let work = Cell::new(Some(work));
        let block = RcBlock::new(move || {
            if let Some(work) = work.take() {
                work();
            }
        });
        // SAFETY: the work may be sent between threads, and the queue runs the
        // block once.
        unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
    });
}

/// Starts the engine once the app has launched.
fn start_engine(mtm: MainThreadMarker) {
    let Some(application) = PENDING.with(|pending| pending.borrow_mut().take()) else {
        return;
    };
    #[cfg(feature = "media")]
    incular_host::install_media_player(|| {
        with_shell(|_| ());
    });
    let target: Retained<IncularTarget> =
        // SAFETY: plain NSObject subclass with no ivars.
        unsafe { msg_send![IncularTarget::alloc(), init] };
    // SAFETY: the reference is leaked, so the object is never released.
    let target: &'static IncularTarget = unsafe { &*Retained::into_raw(target) };
    TARGET.set(Some(target));
    let wake = MainThreadWake(NonNull::from(target).cast());
    // SAFETY: `step:` matches the display link callback signature.
    let display_link = unsafe {
        let link = CADisplayLink::displayLinkWithTarget_selector(target, sel!(step:));
        link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes);
        link
    };
    display_link.setPaused(true);
    ask_for_full_frame_rate(&display_link, mtm);
    install_ui_thread();
    application.install_background_work();
    incular_host::install_permissions(permissions::open_settings);
    clipboard::install();
    files::install();
    links::install();
    screen::install();
    feedback::install_haptics(mtm);
    share::install();
    incular_host::install_network();
    icon::install();
    incular_platform::web_auth::install_host(|session| {
        incular_platform::device::post_to_ui_thread(move || {
            let Some(mtm) = MainThreadMarker::new() else {
                session.finish(Err(incular_platform::device::DeviceError::Unavailable));
                return;
            };
            let window = CONTROLLER.with_borrow(|controller| {
                controller
                    .as_ref()
                    .and_then(|controller| controller.view()?.window())
            });
            if let Some(window) = window {
                incular_platform::web_auth::apple::open(
                    session,
                    objc2::rc::Retained::into_super(window)
                        .into_super()
                        .into_super(),
                    mtm,
                );
            } else {
                session.finish(Err(incular_platform::device::DeviceError::Unavailable));
            }
        });
    });
    incular_host::install_notifications();
    background::install();
    incular_platform::notifications::install_opener(|link| {
        incular_platform::device::post_to_ui_thread(move || {
            with_shell(|shell| shell.engine.open_links(link));
        });
    });
    let mut engine = MobileEngine::new_with_frame_rate_support(
        application,
        Arc::new(wake),
        objc2::available!(ios = 15.0),
    );
    #[cfg(all(feature = "devtools", target_abi = "sim"))]
    {
        // The CLI writes to this app's data container via simctl. Use the
        // OS-provided sandbox home, not an arbitrary path from the launch
        // environment. No credential is an environment variable.
        let root =
            std::path::PathBuf::from(objc2_foundation::NSHomeDirectory().to_string()).join("tmp");
        if engine
            .enable_devtools(
                &root,
                Arc::new(MainThreadWake(NonNull::from(target).cast())),
            )
            .is_err()
        {
            eprintln!("Incular DevTools: private simulator launch rendezvous failed");
        }
    }
    engine.set_clipboard(Box::new(clipboard::IosClipboard));
    engine.set_spell_checker(Some(Rc::new(spelling::IosSpellChecker::default())));
    engine.set_live_text_input_handler(|_client| push_effect(Effect::LiveText));
    keyboard::observe(target);
    environment::observe(target);
    content_protection::observe();
    engine.set_content_sensitivity(ContentSensitivity::NotSensitive);
    SHELL.with(|shell| {
        *shell.borrow_mut() = Some(IosShell {
            engine,
            display_link,
            applied_frame_rate: incular_platform::FrameRatePreference::Automatic,
            surface_bound: false,
            launching: true,
            environment: MobileEnvironment::default(),
        });
    });
}

/// A display link stays at 60 frames per second on a faster screen unless it
/// asks for more. An iPhone app also needs a key in its `Info.plist`.
fn ask_for_full_frame_rate(link: &CADisplayLink, mtm: MainThreadMarker) {
    let allowed = NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&NSString::from_str("CADisableMinimumFrameDurationOnPhone"))
        .and_then(|value| value.downcast::<NSNumber>().ok())
        .is_some_and(|value| value.boolValue());
    // `mainScreen` is deprecated for apps on several screens; before the
    // first scene connects there is no other.
    #[allow(deprecated)]
    let fastest = UIScreen::mainScreen(mtm).maximumFramesPerSecond() as f32;
    if allowed && fastest > 60.0 && objc2::available!(ios = 15.0) {
        link.setPreferredFrameRateRange(CAFrameRateRange {
            minimum: fastest / 2.0,
            maximum: fastest,
            preferred: fastest,
        });
    }
}

/// Applies the native request only when active, preserving the original
/// automatic policy (including the app's ProMotion opt-in) on reset.
fn apply_frame_rate(
    link: &CADisplayLink,
    preference: incular_platform::FrameRatePreference,
    mtm: MainThreadMarker,
) {
    use incular_platform::FrameRatePreference;
    if !objc2::available!(ios = 15.0) {
        return;
    }
    match preference {
        FrameRatePreference::Automatic => {
            // Clear the previous vote with the native default before restoring
            // the app's original fast-display preference.
            // SAFETY: iOS 15 availability was checked above; this is an
            // immutable system-provided CAFrameRateRange.
            link.setPreferredFrameRateRange(unsafe { CAFrameRateRangeDefault });
            ask_for_full_frame_rate(link, mtm);
        }
        FrameRatePreference::AtMost(rate) | FrameRatePreference::Exactly(rate) => {
            #[allow(deprecated)]
            let fastest = UIScreen::mainScreen(mtm).maximumFramesPerSecond() as f32;
            let hz = f32::from(rate.hz()).min(fastest);
            let minimum = if matches!(preference, FrameRatePreference::Exactly(_)) {
                hz
            } else {
                hz.min(1.0)
            };
            link.setPreferredFrameRateRange(CAFrameRateRange {
                minimum,
                maximum: hz,
                preferred: hz,
            });
        }
    }
}

/// Registers the UIKit classes and runs `UIApplicationMain`, which never
/// returns.
pub(crate) fn run(application: Application) -> ! {
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .without_time()
        .try_init();
    let mtm = MainThreadMarker::new().expect("incular::run must be called on the main thread");
    PENDING.with(|pending| *pending.borrow_mut() = Some(application));
    // UIKit looks classes up by name, so they must be registered first.
    let _ = scene::IncularSceneDelegate::class();
    let _ = IncularView::class();
    let _ = IncularTarget::class();
    let delegate = NSString::from_str(scene::IncularAppDelegate::NAME);
    let _ = scene::IncularAppDelegate::class();
    UIApplication::main(None, Some(&delegate), mtm)
}
