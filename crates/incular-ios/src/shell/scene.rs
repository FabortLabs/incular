//! The application and scene delegates.

use super::{
    CONTROLLER, controller::IncularViewController, environment, view::IncularView, with_shell,
};
use incular_platform::AppLifecycleState;
use objc2::{
    DefinedClass, MainThreadOnly, Message, define_class, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyObject, NSObject, NSObjectProtocol},
};
use objc2_foundation::{MainThreadMarker, NSDictionary};
use objc2_ui_kit::{
    UIApplication, UIApplicationDelegate, UIApplicationLaunchOptionsKey, UIResponder, UIScene,
    UISceneConnectionOptions, UISceneDelegate, UISceneSession, UIWindow, UIWindowScene,
    UIWindowSceneDelegate,
};
use std::cell::RefCell;

fn lifecycle(state: AppLifecycleState) {
    with_shell(|shell| shell.engine.app_lifecycle(state));
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularAppDelegate"]
    pub(super) struct IncularAppDelegate;

    unsafe impl NSObjectProtocol for IncularAppDelegate {}

    unsafe impl UIApplicationDelegate for IncularAppDelegate {
        #[unsafe(method(applicationDidReceiveMemoryWarning:))]
        fn memory_warning(&self, _application: &UIApplication) {
            with_shell(|shell| shell.engine.memory_warning());
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _application: &UIApplication) {
            lifecycle(AppLifecycleState::Detached);
        }

        #[unsafe(method(application:didFinishLaunchingWithOptions:))]
        fn did_finish_launching(
            &self,
            _application: &UIApplication,
            _options: Option<&NSDictionary<UIApplicationLaunchOptionsKey, AnyObject>>,
        ) -> bool {
            super::start_engine(MainThreadMarker::from(self));
            true
        }
    }
);

define_class!(
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularSceneDelegate"]
    #[ivars = RefCell<Option<Retained<UIWindow>>>]
    pub(super) struct IncularSceneDelegate;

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
            let controller = IncularViewController::new(mtm, &view);
            // Before the view shows: laying it out reports its size.
            CONTROLLER.with_borrow_mut(|current| {
                current.get_or_insert_with(|| controller.clone());
            });
            window.setRootViewController(Some(&controller));
            window.makeKeyAndVisible();
            environment::refresh();
            *self.ivars().borrow_mut() = Some(window);
        }

        #[unsafe(method(sceneDidBecomeActive:))]
        fn did_become_active(&self, _scene: &UIScene) {
            lifecycle(AppLifecycleState::Resumed);
        }

        #[unsafe(method(sceneWillResignActive:))]
        fn will_resign_active(&self, _scene: &UIScene) {
            lifecycle(AppLifecycleState::Inactive);
        }

        #[unsafe(method(sceneWillEnterForeground:))]
        fn will_enter_foreground(&self, _scene: &UIScene) {
            // The clock's format changes without a notification.
            environment::refresh();
            lifecycle(AppLifecycleState::Inactive);
        }

        #[unsafe(method(sceneDidEnterBackground:))]
        fn did_enter_background(&self, _scene: &UIScene) {
            lifecycle(AppLifecycleState::Paused);
        }

        /// iOS may take a scene in the background apart and connect a new one
        /// later, while the app keeps running.
        #[unsafe(method(sceneDidDisconnect:))]
        fn did_disconnect(&self, _scene: &UIScene) {
            let ours = self.ivars().take().and_then(|window| window.rootViewController());
            let shown = CONTROLLER.with_borrow(|current| {
                current.as_deref().zip(ours.as_deref()).is_some_and(|(current, ours)| {
                    std::ptr::addr_eq(current, ours)
                })
            });
            if shown {
                with_shell(|shell| {
                    shell.surface_bound = false;
                    shell.engine.surface_destroyed();
                });
                CONTROLLER.take();
            }
            lifecycle(AppLifecycleState::Detached);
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
