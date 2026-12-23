//! UIKit classes and the main-thread engine they drive.
//!
//! `run_application` registers the classes, stores the application and calls
//! `UIApplicationMain`. The generated `Info.plist` names
//! `IncularSceneDelegate` as the scene delegate, which creates the window,
//! the view controller and the Metal-backed `IncularView` for each scene.
//! Phase 1 binds the application's first window to the first scene's view.

use incular_core::{
    NormalizedPressure, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    time::{Duration, Instant},
};
use incular_mobile::{MobileEngine, MobileEnvironment, TouchSample};
use incular_platform::{AppLifecycleState, PhysicalSize};
use incular_runtime::{Application, RuntimeWake};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{
    AnyThread, ClassType, DefinedClass, MainThreadOnly, Message, define_class, msg_send, sel,
};
use objc2_foundation::{
    MainThreadMarker, NSDictionary, NSPoint, NSProcessInfo, NSRect, NSRunLoop,
    NSRunLoopCommonModes, NSSet, NSSize, NSString,
};
use objc2_quartz_core::{CADisplayLink, CAMetalLayer};
use objc2_ui_kit::{
    UIApplication, UIApplicationDelegate, UIApplicationLaunchOptionsKey, UIEvent, UIResponder,
    UIScene, UISceneConnectionOptions, UISceneDelegate, UISceneSession, UIScrollView,
    UIScrollViewDelegate, UITouch, UITouchPhase, UITouchType, UIView, UIViewAutoresizing,
    UIViewController, UIWindow, UIWindowScene, UIWindowSceneDelegate,
};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle,
    UiKitWindowHandle, WindowHandle,
};
use std::{
    cell::{Cell, RefCell},
    ptr::NonNull,
    sync::Arc,
};

struct IosShell {
    engine: MobileEngine,
    display_link: Retained<CADisplayLink>,
    view: Option<Retained<IncularView>>,
    surface_bound: bool,
    environment: MobileEnvironment,
}

thread_local! {
    static PENDING: RefCell<Option<Application>> = const { RefCell::new(None) };
    static SHELL: RefCell<Option<IosShell>> = const { RefCell::new(None) };
    static IN_FRAME: Cell<bool> = const { Cell::new(false) };
}

mod feedback;

fn with_shell(f: impl FnOnce(&mut IosShell)) {
    let requests = SHELL.with(|shell| {
        shell.borrow_mut().as_mut().map_or_else(Vec::new, |shell| {
            f(shell);
            shell.engine.take_feedback()
        })
    });
    feedback::apply(requests);
    update_display_link();
}

/// Runs the display link only for immediate work. An idle deadline wakes
/// the shell once through the existing main-thread selector.
fn update_display_link() {
    if IN_FRAME.get() {
        return;
    }
    SHELL.with(|shell| {
        if let Some(shell) = shell.borrow_mut().as_mut() {
            let wants_frame = shell.engine.sync_delayed_frame_wake();
            shell.display_link.setPaused(!wants_frame);
        }
    });
}

/// Hands work completed on Tokio threads to the main thread.
struct MainThreadWake(NonNull<AnyObject>);

// SAFETY: the target is a leaked `IncularFrameTarget` that lives for the rest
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

/// The Metal-backed view as a WGPU surface target.
struct UiKitSurface(NonNull<IncularView>);

// SAFETY: WGPU only reads the view pointer to find its `CAMetalLayer` while
// creating the surface on the main thread; the shell keeps the view retained
// for as long as the surface exists.
unsafe impl Send for UiKitSurface {}
// SAFETY: see `Send`.
unsafe impl Sync for UiKitSurface {}

impl HasWindowHandle for UiKitSurface {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = UiKitWindowHandle::new(self.0.cast());
        // SAFETY: the view outlives the returned borrow (see `Send`).
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::UiKit(handle)) })
    }
}

impl HasDisplayHandle for UiKitSurface {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::uikit())
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "IncularFrameTarget"]
    struct IncularFrameTarget;

    impl IncularFrameTarget {
        #[unsafe(method(step:))]
        fn step(&self, _link: &CADisplayLink) {
            IN_FRAME.set(true);
            with_shell(|shell| {
                shell.engine.frame(Instant::now());
            });
            IN_FRAME.set(false);
            update_display_link();
        }

        #[unsafe(method(wake:))]
        fn wake(&self, _argument: Option<&AnyObject>) {
            with_shell(|shell| shell.engine.process_runtime_work());
        }
    }
);

define_class!(
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularView"]
    struct IncularView;

    impl IncularView {
        #[unsafe(method(layerClass))]
        fn layer_class() -> &'static objc2::runtime::AnyClass {
            CAMetalLayer::class()
        }

        #[unsafe(method(layoutSubviews))]
        fn layout_subviews(&self) {
            // SAFETY: forwarding to UIView's implementation.
            let _: () = unsafe { msg_send![super(self), layoutSubviews] };
            self.report_size();
        }

        #[unsafe(method(safeAreaInsetsDidChange))]
        fn safe_area_insets_did_change(&self) {
            // SAFETY: forwarding to UIView's implementation.
            let _: () = unsafe { msg_send![super(self), safeAreaInsetsDidChange] };
            let insets = self.safeAreaInsets();
            with_shell(|shell| {
                let mut environment = shell.environment.clone();
                environment.view_padding = incular_config::EdgeInsets {
                    left: insets.left as f32,
                    top: insets.top as f32,
                    right: insets.right as f32,
                    bottom: insets.bottom as f32,
                };
                shell.environment.clone_from(&environment);
                shell.engine.set_environment(environment);
            });
        }

        #[unsafe(method(touchesBegan:withEvent:))]
        fn touches_began(&self, touches: &NSSet<UITouch>, _event: Option<&UIEvent>) {
            self.forward_touches(touches);
        }

        #[unsafe(method(touchesMoved:withEvent:))]
        fn touches_moved(&self, touches: &NSSet<UITouch>, _event: Option<&UIEvent>) {
            self.forward_touches(touches);
        }

        #[unsafe(method(touchesEnded:withEvent:))]
        fn touches_ended(&self, touches: &NSSet<UITouch>, _event: Option<&UIEvent>) {
            self.forward_touches(touches);
        }

        #[unsafe(method(touchesCancelled:withEvent:))]
        fn touches_cancelled(&self, touches: &NSSet<UITouch>, _event: Option<&UIEvent>) {
            self.forward_touches(touches);
        }
    }

    unsafe impl NSObjectProtocol for IncularView {}

    unsafe impl UIScrollViewDelegate for IncularView {
        #[unsafe(method(scrollViewShouldScrollToTop:))]
        fn should_scroll_to_top(&self, _scroll_view: &UIScrollView) -> bool {
            with_shell(|shell| shell.engine.status_bar_tap());
            false
        }
    }
);

impl IncularView {
    fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(());
        // SAFETY: `initWithFrame:` is UIView's designated initializer.
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        view.setMultipleTouchEnabled(true);
        view.listen_for_status_bar_taps(mtm);
        view
    }

    /// UIKit reports a tap on the status bar only to a scroll view that is
    /// away from its top, so this adds one of no height that never scrolls.
    fn listen_for_status_bar_taps(&self, mtm: MainThreadMarker) {
        const AWAY: f64 = 2.0;
        let scroll_view = UIScrollView::new(mtm);
        scroll_view.setAutoresizingMask(UIViewAutoresizing::FlexibleWidth);
        scroll_view.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(self.bounds().size.width, 0.0),
        ));
        scroll_view.setContentSize(NSSize::new(AWAY, AWAY));
        scroll_view.setContentOffset(NSPoint::new(AWAY, AWAY));
        // SAFETY: the delegate is a weak reference, and this view owns the
        // scroll view it answers for.
        unsafe { scroll_view.setDelegate(Some(ProtocolObject::from_ref(self))) };
        self.addSubview(&scroll_view);
    }

    fn report_size(&self) {
        let bounds = self.bounds();
        let scale = self.contentScaleFactor();
        let size = PhysicalSize::new(
            (bounds.size.width * scale).round().max(0.0) as u32,
            (bounds.size.height * scale).round().max(0.0) as u32,
        );
        let pointer = NonNull::from(self);
        with_shell(|shell| {
            if shell.surface_bound {
                shell.engine.surface_changed(size, scale);
            } else if size.width > 0 && size.height > 0 {
                shell.surface_bound = true;
                let target =
                    incular_wgpu::WindowSurfaceTarget::new(Arc::new(UiKitSurface(pointer)));
                shell.engine.surface_created(target, size, scale);
            }
        });
    }

    fn forward_touches(&self, touches: &NSSet<UITouch>) {
        let scale = self.contentScaleFactor();
        let uptime = NSProcessInfo::processInfo().systemUptime();
        let samples: Vec<TouchSample> = touches
            .iter()
            .map(|touch| {
                let location = touch.locationInView(Some(self));
                let phase = match touch.phase() {
                    UITouchPhase::Began => PointerPhase::Down,
                    UITouchPhase::Ended => PointerPhase::Up,
                    UITouchPhase::Cancelled => PointerPhase::Cancel,
                    _ => PointerPhase::Move,
                };
                let kind = if touch.r#type() == UITouchType::Pencil {
                    PointerDeviceKind::Stylus
                } else {
                    PointerDeviceKind::Touch
                };
                // Touches have no mouse buttons: a contact presses the primary one.
                let (buttons, button) = match phase {
                    PointerPhase::Down => (PRIMARY_POINTER_BUTTON, Some(PRIMARY_POINTER_BUTTON)),
                    PointerPhase::Up => (0, Some(PRIMARY_POINTER_BUTTON)),
                    PointerPhase::Move => (PRIMARY_POINTER_BUTTON, None),
                    _ => (0, None),
                };
                TouchSample {
                    // A touch object keeps its identity for the whole contact.
                    pointer: std::ptr::from_ref::<UITouch>(&touch) as usize as u64,
                    device: 0,
                    phase,
                    kind,
                    x: location.x * scale,
                    y: location.y * scale,
                    pressure: NormalizedPressure::from_range(
                        touch.force(),
                        touch.maximumPossibleForce(),
                    ),
                    buttons,
                    button,
                    stylus: None,
                    age: Duration::try_from_secs_f64(uptime - touch.timestamp())
                        .unwrap_or_default(),
                }
            })
            .collect();
        with_shell(|shell| {
            for sample in samples {
                shell.engine.touch(sample);
            }
        });
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularAppDelegate"]
    struct IncularAppDelegate;

    unsafe impl NSObjectProtocol for IncularAppDelegate {}

    unsafe impl UIApplicationDelegate for IncularAppDelegate {
        #[unsafe(method(applicationDidReceiveMemoryWarning:))]
        fn memory_warning(&self, _application: &UIApplication) {
            with_shell(|shell| shell.engine.memory_warning());
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _application: &UIApplication) {
            with_shell(|shell| shell.engine.app_lifecycle(AppLifecycleState::Detached));
        }

        #[unsafe(method(application:didFinishLaunchingWithOptions:))]
        fn did_finish_launching(
            &self,
            _application: &UIApplication,
            _options: Option<&NSDictionary<UIApplicationLaunchOptionsKey, AnyObject>>,
        ) -> bool {
            start_engine(MainThreadMarker::from(self));
            true
        }
    }
);

define_class!(
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularSceneDelegate"]
    #[ivars = RefCell<Option<Retained<UIWindow>>>]
    struct IncularSceneDelegate;

    impl IncularSceneDelegate {
        // UIKit constructs the delegate named in Info.plist through -init.
        #[unsafe(method_id(init))]
        fn init(this: Allocated<Self>) -> Retained<Self> {
            let this = this.set_ivars(RefCell::new(None));
            // SAFETY: the Rust ivars are initialized before forwarding to UIResponder.
            unsafe { msg_send![super(this), init] }
        }
    }

    unsafe impl NSObjectProtocol for IncularSceneDelegate {}

    unsafe impl UISceneDelegate for IncularSceneDelegate {
        #[unsafe(method(scene:willConnectToSession:options:))]
        fn will_connect(
            &self,
            scene: &UIScene,
            _session: &UISceneSession,
            _options: &UISceneConnectionOptions,
        ) {
            let mtm = MainThreadMarker::from(self);
            let Some(scene) = scene.downcast_ref::<UIWindowScene>() else { return; };
            let window = UIWindow::initWithWindowScene(mtm.alloc(), scene);
            let view = IncularView::new(mtm, window.bounds());
            let controller = UIViewController::new(mtm);
            controller.setView(Some(&view));
            window.setRootViewController(Some(&controller));
            window.makeKeyAndVisible();
            SHELL.with(|shell| {
                if let Some(shell) = shell.borrow_mut().as_mut()
                    && shell.view.is_none()
                {
                    shell.view = Some(view);
                }
            });
            *self.ivars().borrow_mut() = Some(window);
        }

        #[unsafe(method(sceneDidBecomeActive:))]
        fn did_become_active(&self, _scene: &UIScene) {
            with_shell(|shell| shell.engine.app_lifecycle(AppLifecycleState::Resumed));
        }

        #[unsafe(method(sceneWillResignActive:))]
        fn will_resign_active(&self, _scene: &UIScene) {
            with_shell(|shell| shell.engine.app_lifecycle(AppLifecycleState::Inactive));
        }

        #[unsafe(method(sceneWillEnterForeground:))]
        fn will_enter_foreground(&self, _scene: &UIScene) {
            with_shell(|shell| shell.engine.app_lifecycle(AppLifecycleState::Inactive));
        }

        #[unsafe(method(sceneDidEnterBackground:))]
        fn did_enter_background(&self, _scene: &UIScene) {
            with_shell(|shell| shell.engine.app_lifecycle(AppLifecycleState::Paused));
        }

        #[unsafe(method(sceneDidDisconnect:))]
        fn did_disconnect(&self, _scene: &UIScene) {
            with_shell(|shell| shell.engine.app_lifecycle(AppLifecycleState::Detached));
        }
    }

    unsafe impl UIWindowSceneDelegate for IncularSceneDelegate {
        #[unsafe(method_id(window))]
        fn window(&self) -> Option<Retained<UIWindow>> {
            self.ivars().borrow().clone()
        }

        #[unsafe(method(setWindow:))]
        fn set_window(&self, window: Option<&UIWindow>) {
            *self.ivars().borrow_mut() = window.map(|window| window.retain());
        }
    }
);

fn start_engine(_mtm: MainThreadMarker) {
    let Some(application) = PENDING.with(|pending| pending.borrow_mut().take()) else {
        return;
    };
    let target: Retained<IncularFrameTarget> =
        // SAFETY: plain NSObject subclass with no ivars.
        unsafe { msg_send![IncularFrameTarget::alloc(), init] };
    let wake = MainThreadWake(NonNull::from(&*target).cast());
    // SAFETY: the target is retained by the display link and leaked below;
    // `step:` matches the display link callback signature.
    let display_link = unsafe {
        let link = CADisplayLink::displayLinkWithTarget_selector(&target, sel!(step:));
        link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes);
        link.setPaused(true);
        link
    };
    // The wake target must outlive every Tokio wake.
    std::mem::forget(target);
    let engine = MobileEngine::new(application, Arc::new(wake));
    SHELL.with(|shell| {
        *shell.borrow_mut() = Some(IosShell {
            engine,
            display_link,
            view: None,
            surface_bound: false,
            environment: MobileEnvironment::default(),
        });
    });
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
    let _ = IncularSceneDelegate::class();
    let _ = IncularView::class();
    let _ = IncularFrameTarget::class();
    let delegate = NSString::from_str(IncularAppDelegate::NAME);
    let _ = IncularAppDelegate::class();
    UIApplication::main(None, Some(&delegate), mtm)
}
