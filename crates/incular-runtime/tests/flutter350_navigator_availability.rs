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
    PopScopeController, SizedBox, Stack, Widget, WillPopScope,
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

/// routes_test.dart:2705
#[test]
fn initial_legacy_guard_reports_the_unguarded_then_guarded_root_in_one_frame() {
    let callbacks = Rc::new(Cell::new(0));
    let count = callbacks.clone();
    let home = WillPopScope::new(
        move || {
            count.set(count.get() + 1);
            std::future::ready(false)
        },
        SizedBox::shrink(),
    );
    let mut view = Mount::new(home.into(), true);
    view.draw(1);
    assert_eq!(
        view.notices.borrow().as_slice(),
        [("inner", false), ("inner", true)]
    );
    assert_eq!(
        callbacks.get(),
        0,
        "availability does not solicit an async veto"
    );
    view.draw(2);
    assert_eq!(
        view.notices.borrow().len(),
        2,
        "quiet frames do not repeat the pair"
    );
}

#[test]
fn enabling_and_disabling_the_legacy_veto_keeps_the_child_mounted() {
    let revision = Rc::new(Cell::new(0));
    let calls = Rc::new(Cell::new(0));
    let key = incular_widgets::internal::Key::String("same child".into());
    let child = Widget::from(SizedBox::shrink()).with_key(key.clone());
    let enabled = WillPopScope::new(
        {
            let calls = calls.clone();
            move || {
                calls.set(calls.get() + 1);
                std::future::ready(false)
            }
        },
        child.clone(),
    );
    let disabled = WillPopScope::without_veto(child);
    let home = Widget::stateful_builder(revision.clone(), {
        let revision = revision.clone();
        move |_| {
            if revision.get() == 1 {
                disabled.clone().into()
            } else {
                enabled.clone().into()
            }
        }
    });
    let mut view = Mount::new(home, true);
    view.draw(1);
    let child_id = view.runtime.tree().element_with_key(&key).unwrap();
    assert_eq!(
        view.notices.borrow().as_slice(),
        [("inner", false), ("inner", true)]
    );
    assert!(view.runtime.handle_back_button());

    revision.set(1);
    view.draw(2);
    assert_eq!(view.runtime.tree().element_with_key(&key), Some(child_id));
    assert!(!view.runtime.handle_back_button());

    revision.set(2);
    view.draw(3);
    assert_eq!(view.runtime.tree().element_with_key(&key), Some(child_id));
    assert!(view.runtime.handle_back_button());
    assert_eq!(calls.get(), 2);
    assert_eq!(
        view.notices.borrow().as_slice(),
        [
            ("inner", false),
            ("inner", true),
            ("inner", false),
            ("inner", true),
        ]
    );
}

#[test]
fn rebuilding_an_existing_legacy_scope_keeps_its_callback_ahead_of_the_child() {
    let revision = Rc::new(Cell::new(0));
    let calls = Rc::new(RefCell::new(Vec::new()));
    let inner = Widget::from(WillPopScope::new(
        {
            let calls = calls.clone();
            move || {
                calls.borrow_mut().push("inner");
                std::future::ready(true)
            }
        },
        SizedBox::shrink(),
    ));
    let outer = WillPopScope::new(
        {
            let calls = calls.clone();
            move || {
                calls.borrow_mut().push("outer");
                std::future::ready(false)
            }
        },
        inner.clone(),
    );
    let home = Widget::stateful_builder(revision.clone(), move |_| {
        outer.clone().child(inner.clone()).into()
    });
    let mut view = Mount::new(home, true);
    view.draw(1);
    assert!(view.runtime.handle_back_button());
    revision.set(1);
    view.draw(2);
    assert!(view.runtime.handle_back_button());
    assert_eq!(calls.borrow().as_slice(), &["outer", "outer"]);
}

#[test]
fn the_legacy_rejection_precedes_the_mounted_pop_scope_notification() {
    let allow_legacy = Rc::new(Cell::new(false));
    let reports = Rc::new(RefCell::new(Vec::new()));
    let guarded = WillPopScope::new(
        {
            let allow_legacy = allow_legacy.clone();
            move || std::future::ready(allow_legacy.get())
        },
        PopScope::new(SizedBox::shrink())
            .can_pop(false)
            .on_pop_invoked({
                let reports = reports.clone();
                move |did_pop| reports.borrow_mut().push(did_pop)
            }),
    );
    let mut view = Mount::new(SizedBox::shrink().into(), true);
    view.draw(1);
    view.nav.push(Route::new("/guarded", guarded));
    view.draw(2);
    assert!(matches!(
        pollster::block_on(view.nav.maybe_pop_async()),
        incular_navigation::PopResult::Blocked
    ));
    assert!(reports.borrow().is_empty());
    allow_legacy.set(true);
    assert!(matches!(
        pollster::block_on(view.nav.maybe_pop_async()),
        incular_navigation::PopResult::Blocked
    ));
    assert_eq!(reports.borrow().as_slice(), &[false]);
}

#[test]
fn mounted_legacy_vetoes_await_in_order_and_keep_the_owned_result_on_rejection() {
    use std::{
        future::Future,
        task::{Context, Poll, Waker},
    };
    let gate: Rc<Cell<Option<bool>>> = Rc::new(Cell::new(None));
    let calls = Rc::new(RefCell::new(Vec::new()));
    let child = WillPopScope::new(
        {
            let calls = calls.clone();
            move || {
                calls.borrow_mut().push("inner");
                std::future::ready(true)
            }
        },
        SizedBox::shrink(),
    );
    let guarded = WillPopScope::new(
        {
            let gate = gate.clone();
            let calls = calls.clone();
            move || {
                calls.borrow_mut().push("outer");
                let gate = gate.clone();
                std::future::poll_fn(move |_| gate.get().map_or(Poll::Pending, Poll::Ready))
            }
        },
        child,
    );
    let mut view = Mount::new(SizedBox::shrink().into(), true);
    view.draw(1);
    let result = view
        .nav
        .push_with_result::<String>(Route::new("/guarded", guarded));
    view.draw(2);
    let mut context = Context::from_waker(Waker::noop());

    let mut rejected = Box::pin(
        view.nav
            .maybe_pop_async_with_result("not delivered".to_owned()),
    );
    assert!(rejected.as_mut().poll(&mut context).is_pending());
    assert_eq!(calls.borrow().as_slice(), &["outer"]);
    gate.set(Some(false));
    assert!(
        matches!(rejected.as_mut().poll(&mut context), Poll::Ready(Err(value)) if value == "not delivered")
    );
    assert!(!result.is_complete());
    assert_eq!(view.nav.current().unwrap().id, result.id());
    drop(rejected);

    gate.set(None);
    let mut accepted = Box::pin(
        view.nav
            .maybe_pop_async_with_result("explicit result".to_owned()),
    );
    assert!(accepted.as_mut().poll(&mut context).is_pending());
    assert_eq!(calls.borrow().as_slice(), &["outer", "outer"]);
    gate.set(Some(true));
    assert!(
        matches!(accepted.as_mut().poll(&mut context), Poll::Ready(Ok(route)) if route.id == result.id())
    );
    drop(accepted);
    view.draw(3);
    let mut delivered = std::pin::pin!(result.wait());
    assert_eq!(
        delivered.as_mut().poll(&mut context),
        Poll::Ready(Some("explicit result".to_owned()))
    );
    assert_eq!(calls.borrow().as_slice(), &["outer", "outer", "inner"]);
}

#[test]
fn a_deferred_host_back_does_not_exit_early_or_pop_a_superseding_route() {
    use incular_widgets::BackButtonListener;
    use std::task::{Poll, Waker};
    struct Retirement(Rc<Cell<usize>>);
    impl Drop for Retirement {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }
    let gate = Rc::new(RefCell::new((None::<bool>, None::<Waker>)));
    let calls = Rc::new(Cell::new(0));
    let retired = Rc::new(Cell::new(0));
    let home = WillPopScope::new(
        {
            let gate = gate.clone();
            let calls = calls.clone();
            let retired = retired.clone();
            move || {
                calls.set(calls.get() + 1);
                let gate = gate.clone();
                let retirement = Retirement(retired.clone());
                async move {
                    let _retirement = retirement;
                    std::future::poll_fn(move |cx| {
                        let mut pending = gate.borrow_mut();
                        if let Some(result) = pending.0.take() {
                            Poll::Ready(result)
                        } else {
                            pending.1 = Some(cx.waker().clone());
                            Poll::Pending
                        }
                    })
                    .await
                }
            }
        },
        SizedBox::shrink(),
    );
    let complete = |value| {
        let wake = {
            let mut pending = gate.borrow_mut();
            pending.0 = Some(value);
            pending.1.take().expect("pending Back registered its waker")
        };
        wake.wake();
    };
    let intercept = Rc::new(Cell::new(true));
    let home = BackButtonListener::new(home).on_back_button_pressed({
        let intercept = intercept.clone();
        move || intercept.get()
    });
    let mut view = Mount::new(home.into(), true);
    view.draw(1);
    assert!(view.runtime.framework_handles_back());
    assert!(
        view.runtime.handle_back_button(),
        "the retained higher-priority listener consumes Back"
    );
    assert_eq!(
        calls.get(),
        0,
        "do not start legacy work after an earlier handler consumed Back"
    );
    intercept.set(false);
    assert!(view.runtime.handle_back_button());
    assert_eq!(calls.get(), 1);
    assert!(!view.runtime.take_deferred_host_back());
    complete(false);
    view.draw(2);
    assert!(!view.runtime.take_deferred_host_back());
    assert_eq!(retired.get(), 1);

    assert!(view.runtime.handle_back_button());
    view.nav.push(Route::new("/new", SizedBox::shrink()));
    view.draw(3);
    assert_eq!(
        retired.get(),
        2,
        "superseding the route releases the unanswered future"
    );
    let replacement = view.nav.current().unwrap().id;
    complete(true);
    view.draw(4);
    assert_eq!(view.nav.current().unwrap().id, replacement);
    assert!(!view.runtime.take_deferred_host_back());

    assert!(view.nav.pop().is_some());
    view.draw(5);
    // The deliberately cancelled future didn't read its old answer.
    gate.borrow_mut().0 = None;
    assert!(view.runtime.handle_back_button());
    assert_eq!(calls.get(), 3);
    complete(true);
    view.draw(6);
    assert_eq!(retired.get(), 3);
    assert!(
        view.runtime.take_deferred_host_back(),
        "an allowed root bubbles back to the host"
    );
    assert!(!view.runtime.take_deferred_host_back());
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
