use std::{cell::RefCell, rc::Rc};

use incular_navigation::{Navigator, Route, RouteAware, RouteAwareCallbacks, RouteObserver};
use incular_widgets::SizedBox;

type Log = Rc<RefCell<Vec<(&'static str, &'static str)>>>;

fn page(name: &'static str) -> Route {
    Route::new(name, SizedBox::shrink())
}

fn listener(name: &'static str, log: &Log) -> Rc<dyn RouteAware> {
    let hook = |event| {
        let log = log.clone();
        move || log.borrow_mut().push((name, event))
    };
    Rc::new(
        RouteAwareCallbacks::new()
            .on_push(hook("push"))
            .on_push_next(hook("push next"))
            .on_pop(hook("pop"))
            .on_pop_next(hook("pop next")),
    )
}

fn mounted_observer() -> (Navigator, RouteObserver, Log) {
    let navigator = Navigator::new();
    let observer = RouteObserver::for_pages();
    observer.attach(&navigator);
    (navigator, observer, Log::default())
}

/// routes_test.dart:427
#[test]
fn page_observer_notifies_the_correct_listeners_in_flutter_order() {
    let (navigator, observer, log) = mounted_observer();
    let one = listener("one", &log);
    let two = listener("two", &log);
    let first = navigator.push(page("one"));
    observer.subscribe(&one, first);
    let second = navigator.push(page("two"));
    observer.subscribe(&two, second);
    navigator.pop().unwrap();
    assert_eq!(
        *log.borrow(),
        [
            ("one", "push"),
            ("one", "push next"),
            ("two", "push"),
            ("one", "pop next"),
            ("two", "pop"),
        ]
    );
}

/// routes_test.dart:447
#[test]
fn a_nonpage_route_neither_covers_nor_uncovers_a_page_for_the_page_observer() {
    let (navigator, observer, log) = mounted_observer();
    let one = listener("one", &log);
    observer.subscribe(&one, navigator.push(page("one")));
    let popup = navigator.push(page("popup").popup(None));
    assert_eq!(navigator.current().unwrap().id, popup);
    navigator.pop().unwrap();
    assert_eq!(*log.borrow(), [("one", "push")]);
}

/// routes_test.dart:462
#[test]
fn duplicate_subscription_is_idempotent() {
    let (navigator, observer, log) = mounted_observer();
    let one = listener("one", &log);
    let page = navigator.push(page("one"));
    observer.subscribe(&one, page);
    observer.subscribe(&one, page);
    assert_eq!(*log.borrow(), [("one", "push")]);
}

/// routes_test.dart:471
#[test]
fn unsubscribing_removes_a_listener_from_every_watched_page() {
    let (navigator, observer, log) = mounted_observer();
    let one = listener("one", &log);
    let first = navigator.push(page("one"));
    let second = navigator.push(page("two"));
    observer.subscribe(&one, first);
    observer.subscribe(&one, second);
    observer.unsubscribe(&one);
    navigator.pop().unwrap();
    navigator.push(page("new top"));
    assert_eq!(*log.borrow(), [("one", "push"), ("one", "push")]);
}

/// routes_test.dart:489
#[test]
fn route_observation_ends_only_when_its_last_listener_unsubscribes() {
    let (navigator, observer, log) = mounted_observer();
    let one = listener("one", &log);
    let two = listener("two", &log);
    let pages = [navigator.push(page("one")), navigator.push(page("two"))];
    for id in pages {
        observer.subscribe(&one, id);
        observer.subscribe(&two, id);
        assert!(observer.is_observing(id));
    }
    observer.unsubscribe(&one);
    assert!(pages.into_iter().all(|id| observer.is_observing(id)));
    observer.unsubscribe(&two);
    assert!(pages.into_iter().all(|id| !observer.is_observing(id)));
    assert_eq!(
        *log.borrow(),
        [
            ("one", "push"),
            ("two", "push"),
            ("one", "push"),
            ("two", "push"),
        ]
    );
}

#[test]
fn a_page_observer_does_not_confuse_identical_route_ids_from_different_navigators() {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    let (navigator, observer, log) = mounted_observer();
    observer.attach(&navigator); // Reattaching the same instance is idempotent.
    let one = listener("original", &log);
    let first = navigator.push(page("original"));
    observer.subscribe(&one, first);
    let replacement = Navigator::new();
    assert!(catch_unwind(AssertUnwindSafe(|| observer.attach(&replacement))).is_err());
    let same_id = replacement.push(page("same id"));
    assert_eq!(first, same_id);
    navigator.push(page("second"));
    assert_eq!(
        *log.borrow(),
        [("original", "push"), ("original", "push next")]
    );

    drop(navigator);
    observer.attach(&replacement);
    assert!(!observer.is_observing(same_id));
    replacement.push(page("next"));
    assert_eq!(log.borrow().len(), 2);
}

#[test]
fn all_route_observer_uncover_precedes_pop_notification_for_a_popup() {
    let navigator = Navigator::new();
    let observer = RouteObserver::new();
    observer.attach(&navigator);
    let log = Log::default();
    let home = listener("home", &log);
    let popup = listener("popup", &log);

    observer.subscribe(&home, navigator.push(page("home")));
    observer.subscribe(&popup, navigator.push(page("popup").popup(None)));
    navigator.pop().unwrap();

    assert_eq!(
        log.take(),
        [
            ("home", "push"),
            ("home", "push next"),
            ("popup", "push"),
            ("home", "pop next"),
            ("popup", "pop"),
        ]
    );
}

#[test]
fn all_route_observer_uncover_survives_a_nested_navigation_commit() {
    let navigator = Navigator::new();
    let observer = RouteObserver::new();
    observer.attach(&navigator);
    let log = Log::default();
    let home = listener("home", &log);
    let popup: Rc<dyn RouteAware> = Rc::new(RouteAwareCallbacks::new().on_pop({
        let navigator = navigator.clone();
        let log = log.clone();
        move || {
            log.borrow_mut().push(("popup", "pop"));
            navigator.push(page("nested"));
        }
    }));
    observer.subscribe(&home, navigator.push(page("home")));
    observer.subscribe(&popup, navigator.push(page("popup").popup(None)));
    log.take();

    navigator.pop().unwrap();
    assert_eq!(navigator.current().unwrap().name, "nested");
    assert_eq!(
        log.take(),
        [
            ("home", "pop next"),
            ("popup", "pop"),
            ("home", "push next")
        ]
    );
}

#[test]
fn reattaching_an_all_route_observer_to_its_live_owner_is_idempotent() {
    let navigator = Navigator::new();
    let observer = RouteObserver::new();
    observer.attach(&navigator);
    let log = Log::default();
    let home = listener("home", &log);
    observer.subscribe(&home, navigator.push(page("home")));
    observer.attach(&navigator);
    observer.clone().attach(&navigator);

    navigator.push(page("popup").popup(None));
    navigator.pop().unwrap();
    assert_eq!(
        log.take(),
        [
            ("home", "push"),
            ("home", "push next"),
            ("home", "pop next")
        ]
    );
}

#[test]
fn all_route_observer_does_not_report_an_unrelated_navigators_local_route_id() {
    let left = Navigator::new();
    let right = Navigator::new();
    let left_home = left.push(page("left home"));
    let right_home = right.push(page("right home"));
    assert_eq!(left_home, right_home, "the two local route IDs overlap");
    let observer = RouteObserver::new();
    let log = Log::default();
    let left_listener = listener("left", &log);
    observer.attach(&left);
    observer.subscribe(&left_listener, left_home);
    observer.attach(&right);

    right.push(page("right popup").popup(None));
    right.pop().unwrap();
    assert_eq!(log.take(), [("left", "push")]);
    left.push(page("left popup").popup(None));
    left.pop().unwrap();
    assert_eq!(log.take(), [("left", "push next"), ("left", "pop next")]);
}

#[test]
fn scoped_route_subscriptions_distinguish_two_live_owners_with_the_same_id() {
    let left = Navigator::new();
    let right = Navigator::new();
    let (left_home, right_home) = (left.push(page("left")), right.push(page("right")));
    assert_eq!(left_home, right_home);
    let observer = RouteObserver::new();
    let log = Log::default();
    let a = listener("left", &log);
    let b = listener("right", &log);
    let ambiguous = listener("ambiguous", &log);
    observer.attach(&left);
    assert!(!observer.subscribe_on(&right, &b, right_home));
    observer.attach(&right);
    observer.subscribe(&ambiguous, left_home);
    assert!(log.borrow().is_empty());
    assert!(observer.subscribe_on(&left, &a, left_home));
    assert!(observer.subscribe_on(&right, &b, right_home));
    assert!(observer.subscribe_on(&right, &b, right_home));
    assert_eq!(log.take(), [("left", "push"), ("right", "push")]);
    assert!(observer.is_observing_on(&left, left_home));
    assert!(observer.is_observing_on(&right, right_home));

    observer.unsubscribe(&a);
    assert!(!observer.is_observing_on(&left, left_home));
    left.push(page("left popup").popup(None));
    right.push(page("right popup").popup(None));
    right.pop().unwrap();
    left.pop().unwrap();
    assert_eq!(log.take(), [("right", "push next"), ("right", "pop next")]);
    assert!(observer.is_observing(right_home));
    drop(right);
    assert!(!observer.is_observing(right_home));
}

#[test]
fn a_pending_route_subscription_is_bound_once_without_replaying_its_push() {
    let navigator = Navigator::new();
    let home = navigator.push(page("home"));
    let observer = RouteObserver::new();
    let log = Log::default();
    let aware = listener("home", &log);
    observer.subscribe(&aware, home);
    assert_eq!(log.take(), [("home", "push")]);
    assert!(observer.is_observing(home));
    assert!(!observer.is_observing_on(&navigator, home));

    observer.attach(&navigator);
    assert!(observer.is_observing_on(&navigator, home));
    assert!(observer.subscribe_on(&navigator, &aware, home));
    assert!(log.borrow().is_empty());
    navigator.push(page("next"));
    assert_eq!(log.take(), [("home", "push next")]);
}
