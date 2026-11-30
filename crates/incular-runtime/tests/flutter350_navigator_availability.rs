use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::Constraints;
use incular_core::{Size, time::Instant};
use incular_navigation::{Navigator, Route};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    NavigationNotification, NavigationNotificationKind, NotificationListener, PopScope,
    PopScopeController, SizedBox, Stack, Widget,
};

type Notifications = Rc<RefCell<Vec<(&'static str, bool)>>>;

struct Mount {
    nav: Navigator,
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    notices: Notifications,
    now: Instant,
    bounds: Constraints,
}

impl Mount {
    fn new(home: Widget, stop_at_inner: bool) -> Self {
        Self::with_callback(home, stop_at_inner, |_, _| {})
    }

    fn with_callback(
        home: Widget,
        stop_at_inner: bool,
        after_notice: impl Fn(&Navigator, bool) + 'static,
    ) -> Self {
        let after_notice = Rc::new(after_notice);
        let nav = Navigator::new();
        nav.push(Route::new("/", home));
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &nav,
            &runtime.spawner().scope(),
        )));
        let notices = Notifications::default();
        runtime
            .register_builder(runtime.tree().root().unwrap(), {
                let outlet = outlet.clone();
                let notices = notices.clone();
                let navigator = nav.clone();
                move || {
                    let inner = NotificationListener::new(outlet.borrow().widget())
                        .on::<NavigationNotification>({
                        let notices = notices.clone();
                        let callback = after_notice.clone();
                        let navigator = navigator.clone();
                        move |event| {
                            assert_eq!(event.kind, NavigationNotificationKind::RouteStackChanged);
                            notices.borrow_mut().push(("inner", event.can_handle_pop));
                            callback(&navigator, event.can_handle_pop);
                            stop_at_inner
                        }
                    });
                    let outer = NotificationListener::new(inner).on::<NavigationNotification>({
                        let notices = notices.clone();
                        move |event| {
                            notices.borrow_mut().push(("outer", event.can_handle_pop));
                            false
                        }
                    });
                    Stack::new([outer]).into()
                }
            })
            .unwrap();
        let now = Instant::now();
        let bounds = Constraints::tight(Size::new(320., 240.));
        runtime.run_frame_at(bounds, now).unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        Self {
            nav,
            runtime,
            outlet,
            notices,
            now,
            bounds,
        }
    }

    fn draw(&mut self, ms: u64) {
        RouteOutlet::present_frame_at(
            &self.outlet,
            &mut self.runtime,
            self.bounds,
            self.now + Duration::from_millis(ms),
        )
        .unwrap();
    }
}

/// routes_test.dart:2674
#[test]
fn the_first_unguarded_route_sends_exactly_one_false_availability_notification() {
    let mut view = Mount::new(SizedBox::shrink().into(), true);
    assert!(view.notices.borrow().is_empty());
    view.draw(1);
    assert_eq!(view.notices.borrow().as_slice(), [("inner", false)]);
    assert!(!view.runtime.handle_back_button());
    view.draw(2);
    assert_eq!(view.notices.borrow().as_slice(), [("inner", false)]);
}

#[test]
fn actual_push_and_pop_notifications_bubble_until_a_listener_consumes_them() {
    let mut view = Mount::new(SizedBox::shrink().into(), false);
    view.draw(1);
    view.nav.push(Route::new("/details", SizedBox::shrink()));
    view.draw(2);
    assert!(view.runtime.handle_back_button());
    view.draw(3);
    assert_eq!(
        view.notices.borrow().as_slice(),
        [
            ("inner", false),
            ("outer", false),
            ("inner", true),
            ("outer", true),
            ("inner", false),
            ("outer", false),
        ]
    );
}

#[test]
fn a_retained_pop_scope_changes_only_its_mounted_routes_back_availability() {
    let guard = PopScopeController::new();
    let home = PopScope::with_controller(guard.clone(), SizedBox::shrink());
    let mut view = Mount::new(home.into(), true);
    view.draw(1);
    guard.set_can_pop(false);
    view.draw(2);
    assert!(view.runtime.handle_back_button());
    view.draw(3);
    assert_eq!(
        view.notices.borrow().as_slice(),
        [("inner", false), ("inner", true)]
    );
    guard.set_can_pop(true);
    view.draw(4);
    assert!(!view.runtime.handle_back_button());
    assert_eq!(
        view.notices.borrow().as_slice(),
        [("inner", false), ("inner", true), ("inner", false),]
    );
}

#[test]
fn a_navigation_listener_can_request_a_new_route_after_the_commit() {
    let fired = Rc::new(Cell::new(false));
    let mut view = Mount::with_callback(
        SizedBox::shrink().into(),
        true,
        move |navigator, can_handle| {
            if !can_handle && !fired.replace(true) {
                navigator.push(Route::new("/queued", SizedBox::shrink()));
            }
        },
    );
    view.draw(1);
    assert!(view.runtime.frame_requested());
    view.draw(2);
    assert_eq!(
        view.notices.borrow().as_slice(),
        [("inner", false), ("inner", true)]
    );
}
