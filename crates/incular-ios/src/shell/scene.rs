//! The application and scene delegates.

use super::{
    CONTROLLER, background, content_protection, controller::IncularViewController, environment,
    icon, launch, links, view::IncularView, with_shell,
};
use block2::DynBlock;
use incular_platform::AppLifecycleState;
use objc2::{
    DefinedClass, MainThreadOnly, Message, define_class, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyObject, Bool, NSObject, NSObjectProtocol},
};
use objc2_foundation::{MainThreadMarker, NSDictionary, NSNumber, NSSet, NSString, NSUserActivity};
use objc2_ui_kit::{
    UIApplication, UIApplicationDelegate, UIApplicationLaunchOptionsKey, UIApplicationShortcutItem,
    UIOpenURLContext, UIResponder, UIScene, UISceneConnectionOptions, UISceneDelegate,
    UISceneSession, UIWindow, UIWindowScene, UIWindowSceneDelegate,
};
use std::cell::RefCell;

/// The key of a scene session's `userInfo` that marks an app sent to the
/// background. iOS keeps the session if it ends the app to free memory, and
/// drops it if someone closes the app in the app switcher.
const LEFT_IN_BACKGROUND: &str = "dev.incular.background";

fn was_left_in_background(session: &UISceneSession) -> bool {
    session.userInfo().is_some_and(|info| {
        info.objectForKey(&NSString::from_str(LEFT_IN_BACKGROUND))
            .is_some()
    })
}

fn mark_left_in_background(session: &UISceneSession) {
    let yes = NSNumber::new_bool(true);
    let info = NSDictionary::<NSString, AnyObject>::from_slices(
        &[&*NSString::from_str(LEFT_IN_BACKGROUND)],
        &[&yes],
    );
    // SAFETY: a string key and a number are property list values.
    unsafe { session.setUserInfo(Some(&info)) };
}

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
            session: &UISceneSession,
            options: &UISceneConnectionOptions,
        ) {
            let mtm = MainThreadMarker::from(self);
            let Some(scene) = scene.downcast_ref::<UIWindowScene>() else { return; };
            let ended_by_system = was_left_in_background(session);
            with_shell(|shell| {
                if std::mem::take(&mut shell.launching) {
                    shell.engine.begin_launch(ended_by_system);
                }
            });
            // The links that started the app, or that UIKit connects a scene
            // for. No other callback brings them.
            // UIKit returns nil when there are none, though it declares neither
            // as nullable, and the methods of `objc2` panic then.
            // SAFETY: takes no arguments and returns a set or nil.
            let urls: Option<Retained<NSSet<UIOpenURLContext>>> =
                unsafe { msg_send![options, URLContexts] };
            // SAFETY: as above.
            let activities: Option<Retained<NSSet<NSUserActivity>>> =
                unsafe { msg_send![options, userActivities] };
            if let Some(urls) = urls {
                links::follow(&urls);
            }
            for activity in activities.into_iter().flatten() {
                links::follow_activity(&activity);
            }
            if let Some(item) = options.shortcutItem() {
                icon::follow(&item);
            }
            let window = UIWindow::initWithWindowScene(mtm.alloc(), scene);
            // The controller of a scene that iOS took apart is shown again. It
            // still holds the native views and what the app asked of UIKit.
            let waiting = super::controller().filter(|controller| {
                controller
                    .viewIfLoaded()
                    .is_some_and(|view| view.window().is_none())
            });
            let controller = waiting.unwrap_or_else(|| {
                IncularViewController::new(mtm, &IncularView::new(mtm, window.bounds()))
            });
            // Before the view shows: laying it out reports its size.
            CONTROLLER.with_borrow_mut(|current| {
                current.get_or_insert_with(|| controller.clone());
            });
            // A view of the same size as before would not be laid out again.
            if let Some(view) = controller.incular_view() {
                view.setNeedsLayout();
            }
            window.setRootViewController(Some(&controller));
            // Before the window shows: UIKit asks the delegate for it.
            self.ivars().replace(Some(window.clone()));
            window.makeKeyAndVisible();
            // UIKit has put the view in by now, and draws neither before this
            // returns.
            if super::controller().is_some_and(|shown| std::ptr::eq(&*shown, &*controller)) {
                launch::cover(&window, mtm);
            }
            content_protection::update();
            environment::refresh();
        }

        #[unsafe(method(scene:openURLContexts:))]
        fn open_urls(&self, _scene: &UIScene, contexts: &NSSet<UIOpenURLContext>) {
            links::follow(contexts);
        }

        #[unsafe(method(scene:continueUserActivity:))]
        fn continue_activity(&self, _scene: &UIScene, activity: &NSUserActivity) {
            links::follow_activity(activity);
        }

        #[unsafe(method(sceneDidBecomeActive:))]
        fn did_become_active(&self, _scene: &UIScene) {
            content_protection::set_active(true);
            lifecycle(AppLifecycleState::Resumed);
        }

        #[unsafe(method(sceneWillResignActive:))]
        fn will_resign_active(&self, _scene: &UIScene) {
            content_protection::set_active(false);
            lifecycle(AppLifecycleState::Inactive);
        }

        #[unsafe(method(sceneWillEnterForeground:))]
        fn will_enter_foreground(&self, _scene: &UIScene) {
            // The clock's format changes without a notification.
            environment::refresh();
            lifecycle(AppLifecycleState::Inactive);
            background::enter_foreground();
        }

        #[unsafe(method(sceneDidEnterBackground:))]
        fn did_enter_background(&self, scene: &UIScene) {
            with_shell(|shell| {
                shell.engine.app_lifecycle(AppLifecycleState::Paused);
                shell.engine.finish_gpu_work();
            });
            mark_left_in_background(&scene.session());
        }

        /// iOS may take a scene in the background apart and connect a new one
        /// later, while the app keeps running.
        #[unsafe(method(sceneDidDisconnect:))]
        fn did_disconnect(&self, _scene: &UIScene) {
            let window = self.ivars().take();
            let ours = window.as_ref().and_then(|window| window.rootViewController());
            let shown = super::controller().zip(ours).filter(|(current, ours)| {
                std::ptr::addr_eq(&**current, &**ours)
            });
            if let Some((controller, _)) = shown {
                with_shell(|shell| {
                    shell.surface_bound = false;
                    shell.engine.surface_destroyed();
                });
                // The next scene shows it, without what it had in front.
                if controller.presentedViewController().is_some() {
                    controller.dismissViewControllerAnimated_completion(false, None);
                }
                if let Some(window) = window {
                    window.setRootViewController(None);
                }
            }
            lifecycle(AppLifecycleState::Detached);
        }
    }

    unsafe impl UIWindowSceneDelegate for IncularSceneDelegate {
        #[unsafe(method(windowScene:performActionForShortcutItem:completionHandler:))]
        fn perform_shortcut(
            &self,
            _scene: &UIWindowScene,
            item: &UIApplicationShortcutItem,
            done: &DynBlock<dyn Fn(Bool)>,
        ) {
            done.call((icon::follow(item).into(),));
        }

        #[unsafe(method_id(window))]
        fn window(&self) -> Option<Retained<UIWindow>> {
            self.ivars().borrow().clone()
        }

        #[unsafe(method(setWindow:))]
        fn set_window(&self, window: Option<&UIWindow>) {
            // Letting the old window go calls back here, so not while borrowed.
            drop(self.ivars().replace(window.map(|window| window.retain())));
        }
    }
);
