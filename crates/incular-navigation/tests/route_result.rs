use incular_navigation::RouteResult;
use std::{
    future::Future,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll, Wake, Waker},
};

#[derive(Default)]
struct WakeCount(AtomicUsize);

impl Wake for WakeCount {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn awaiting_a_route_result_wakes_pending_callers_and_keeps_completion_terminal() {
    struct NotClone(&'static str);
    let result = RouteResult::new();
    let producer = result.clone();
    let mut first = std::pin::pin!(result.wait());
    let mut second = std::pin::pin!(result.wait());
    let count = Arc::new(WakeCount::default());
    let waker = Waker::from(count.clone());
    let mut context = Context::from_waker(&waker);
    assert!(matches!(first.as_mut().poll(&mut context), Poll::Pending));
    assert!(matches!(second.as_mut().poll(&mut context), Poll::Pending));
    assert_eq!(count.0.load(Ordering::Relaxed), 0);
    assert!(producer.complete(NotClone("B")).is_ok());
    assert_eq!(count.0.load(Ordering::Relaxed), 2);
    match first.as_mut().poll(&mut context) {
        Poll::Ready(Some(value)) => assert_eq!(value.0, "B"),
        _ => panic!("the waiting caller did not receive the value"),
    }
    assert!(matches!(
        second.as_mut().poll(&mut context),
        Poll::Ready(None)
    ));
    assert!(producer.is_complete());
    assert!(producer.complete(NotClone("duplicate")).is_err());
}

#[test]
fn a_dropped_waiter_does_not_keep_its_task_or_consume_the_value() {
    let result = RouteResult::new();
    let mut abandoned = Box::pin(result.wait());
    let count = Arc::new(WakeCount::default());
    let waker = Waker::from(count.clone());
    let mut context = Context::from_waker(&waker);
    assert!(matches!(
        abandoned.as_mut().poll(&mut context),
        Poll::Pending
    ));
    drop(abandoned);
    assert!(result.complete(42).is_ok());
    assert_eq!(count.0.load(Ordering::Relaxed), 0);
    assert_eq!(result.take(), Some(42));
    assert_eq!(result.take(), None);
    assert!(result.is_complete());
}

#[test]
fn one_panicking_waker_does_not_strand_other_route_waiters() {
    struct PanicWake;
    impl Wake for PanicWake {
        fn wake(self: Arc<Self>) {
            panic!("broken executor callback");
        }
    }

    let result = RouteResult::new();
    let mut first = std::pin::pin!(result.wait());
    let mut second = std::pin::pin!(result.wait());
    let count = Arc::new(WakeCount::default());
    let bad_waker = Waker::from(Arc::new(PanicWake));
    let good_waker = Waker::from(count.clone());
    let mut bad_context = Context::from_waker(&bad_waker);
    let mut good_context = Context::from_waker(&good_waker);
    assert!(matches!(
        first.as_mut().poll(&mut bad_context),
        Poll::Pending
    ));
    assert!(matches!(
        second.as_mut().poll(&mut good_context),
        Poll::Pending
    ));
    let completed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| result.complete(42)));
    assert!(completed.is_err());
    assert_eq!(count.0.load(Ordering::Relaxed), 1);
    assert_eq!(
        second.as_mut().poll(&mut good_context),
        Poll::Ready(Some(42))
    );
    assert!(result.is_complete());
}

#[test]
fn a_wrong_result_type_never_removes_or_completes_a_route() {
    use incular_navigation::{Navigator, Route};
    use incular_widgets::SizedBox;
    let navigator = Navigator::new();
    let pending = navigator.push_with_result::<String>(Route::new("typed", SizedBox::shrink()));
    assert!(matches!(
        navigator.remove_route_with_result(pending.id(), 12_u32),
        Err(12)
    ));
    assert_eq!(navigator.current().unwrap().id, pending.id());
    assert!(!pending.is_complete());
    assert!(navigator.remove_route(pending.id()).is_some());
    let mut waited = std::pin::pin!(pending.wait());
    assert_eq!(
        waited
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready(None)
    );
}

#[test]
fn the_result_is_already_bound_when_a_push_observer_reenters_to_remove_the_route() {
    use incular_navigation::{NavigationEvent, Navigator, Route};
    use incular_widgets::SizedBox;
    let navigator = Navigator::new();
    let _observer = navigator.observe({
        let navigator = navigator.clone();
        move |event| {
            if let NavigationEvent::Pushed { route, .. } = event
                && route.name == "reentrant"
            {
                assert!(navigator.remove_route_with_result(route.id, 42_u32).is_ok());
            }
        }
    });
    let pending = navigator.push_with_result::<u32>(Route::new("reentrant", SizedBox::shrink()));
    assert!(pending.is_complete());
    assert!(navigator.current().is_none());
    let mut waited = std::pin::pin!(pending.wait());
    assert_eq!(
        waited
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready(Some(42))
    );
}

#[test]
fn immediate_replacement_below_the_top_ends_only_the_replaced_lifetime() {
    use incular_navigation::{
        NavigationEvent, Navigator, PageEntering, PageExiting, PopDecision, Route,
    };
    use incular_widgets::SizedBox;
    use std::{cell::RefCell, rc::Rc};
    let navigator = Navigator::new();
    let make = |name| Route::new(name, SizedBox::shrink());
    let root = navigator.push(make("/"));
    let lower = navigator.push_with_result::<u32>(make("/A"));
    let upper = navigator.push_with_result::<u32>(make("/B"));
    let upper_lifetime = navigator.lifetime_of(upper.id()).unwrap();
    let _ = navigator.take_page_transitions();
    navigator.set_pop_guard(|_| PopDecision::Deny);
    let events = Rc::new(RefCell::new(Vec::new()));
    let _subscription = navigator.observe({
        let events = events.clone();
        move |event| events.borrow_mut().push(event)
    });

    assert!(
        navigator
            .replace_route_below(root, make("invalid"))
            .is_none()
    );
    assert!(
        navigator
            .replace_route_below(upper.id(), make("/C"))
            .is_some()
    );
    let stack = navigator.routes();
    let replacement = stack[1].id;
    assert_eq!(
        stack
            .iter()
            .map(|route| route.name.as_str())
            .collect::<Vec<_>>(),
        ["/", "/C", "/B"]
    );
    assert!(lower.is_complete());
    assert!(!upper.is_complete() && upper_lifetime.is_live());
    assert!(
        matches!(&events.borrow()[..], [NavigationEvent::Replaced { previous, route }]
        if previous.id == lower.id() && route.id == replacement)
    );
    let transitions = navigator.take_page_transitions();
    assert_eq!(
        transitions.exiting(lower.id()),
        Some((PageExiting::Remove, Some(root)))
    );
    assert_eq!(transitions.entering(replacement), Some(PageEntering::Add));
}

#[test]
fn named_resolution_runs_builders_outside_the_registry_borrow() {
    use incular_navigation::{Navigator, Page, RouteRegistry};
    use incular_widgets::SizedBox;
    let navigator = Navigator::new();
    let routes = RouteRegistry::new();
    let simple = |name| Page::new(name, SizedBox::shrink());
    routes.register("/outer", {
        let routes = routes.clone();
        move || {
            routes.register("/inner", move || simple("/inner"));
            simple("/outer")
        }
    });
    let previous = routes
        .navigate_with_result::<String>(&navigator, "/outer")
        .unwrap();
    assert!(
        routes
            .navigate_and_remove_until(&navigator, "/missing", |_| false)
            .is_none()
    );
    assert!(!previous.is_complete());
    assert!(
        routes
            .navigate_and_remove_until(&navigator, "/inner", |_| false)
            .is_some()
    );
    assert!(previous.is_complete());
    assert_eq!(navigator.current().unwrap().name, "/inner");
    routes.register("/outer", move || simple("/outer"));
}

#[test]
fn a_typed_pop_only_retires_the_original_candidate_with_a_valid_result() {
    use incular_navigation::{Navigator, PopDecision, Route};
    use incular_widgets::SizedBox;
    let navigator = Navigator::new();
    let make = |name| Route::new(name, SizedBox::shrink());
    let _root = navigator.push(make("/"));
    let awaited = navigator.push_with_result::<bool>(make("/A"));
    assert!(matches!(navigator.pop_with_result(42_u32), Err(42)));
    navigator.set_pop_guard(|_| PopDecision::Deny);
    assert!(matches!(navigator.pop_with_result(true), Err(true)));
    assert_eq!(navigator.current().unwrap().id, awaited.id());
    assert!(!awaited.is_complete());

    navigator.clear_pop_guard();
    assert!(navigator.pop_with_result(true).is_ok());
    let mut future = std::pin::pin!(awaited.wait());
    assert_eq!(
        future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready(Some(true))
    );
}

#[test]
fn a_predicate_that_changes_the_top_does_not_pop_the_new_route() {
    use incular_navigation::{Navigator, Route};
    use incular_widgets::SizedBox;
    let navigator = Navigator::new();
    let make = |name| Route::new(name, SizedBox::shrink());
    let _root = navigator.push(make("/"));
    let awaited = navigator.push_with_result::<bool>(make("/A"));
    let result = navigator.pop_until_with_result(
        |route| {
            if route.name == "/A" {
                navigator.push(make("/new"));
            }
            route.name == "/"
        },
        true,
    );
    assert_eq!(result, Some(true));
    assert_eq!(navigator.current().unwrap().name, "/new");
    assert!(!awaited.is_complete());
}

#[test]
fn back_consumes_local_history_lifo_without_completing_the_route_result() {
    use incular_navigation::{LocalHistoryEntry, Navigator, PageRouteBuilder, PopResult, Route};
    use incular_widgets::SizedBox;
    use std::{cell::RefCell, rc::Rc};
    let navigator = Navigator::new();
    let root = navigator.push(Route::new("/", SizedBox::shrink()));
    let detail = PageRouteBuilder::new("/A", SizedBox::shrink()).build();
    // There is no outlet in this local-history test. Model the settled
    // route before checking which history entries suppress the gesture.
    detail.transition.animation().unwrap().set_value(1.);
    let route = navigator.push_with_result::<bool>(detail);
    let log = Rc::new(RefCell::new(Vec::new()));
    let first = LocalHistoryEntry::new({
        let log = log.clone();
        move || log.borrow_mut().push(1)
    });
    let second = LocalHistoryEntry::new({
        let log = log.clone();
        move || log.borrow_mut().push(2)
    });
    assert!(navigator.add_local_history_entry(route.id(), first.clone()));
    assert!(navigator.add_local_history_entry(route.id(), second.clone()));
    assert!(!navigator.add_local_history_entry(root, second.clone()));
    assert!(!navigator.pop_gesture_enabled());
    assert!(navigator.can_pop());
    assert!(matches!(navigator.pop_with_result(true), Err(true)));
    assert!(!second.is_attached() && first.is_attached());
    assert!(!route.is_complete());
    assert!(matches!(navigator.maybe_pop(), PopResult::HandledLocally));
    assert_eq!(&*log.borrow(), &[2, 1]);
    assert!(navigator.pop_gesture_enabled());

    let last = LocalHistoryEntry::new({
        let log = log.clone();
        move || log.borrow_mut().push(3)
    });
    assert!(navigator.add_local_history_entry(route.id(), last.clone()));
    assert!(last.remove());
    assert!(!last.remove());
    assert_eq!(&*log.borrow(), &[2, 1, 3]);
    assert!(navigator.pop_with_result(true).is_ok());
    assert!(route.is_complete());
}

#[test]
fn a_local_pop_does_not_steal_the_value_intended_for_the_final_popped_route() {
    use incular_navigation::{LocalHistoryEntry, Navigator, Route};
    use incular_widgets::SizedBox;
    let navigator = Navigator::new();
    let root = navigator.push(Route::new("/", SizedBox::shrink()));
    let active = navigator.push_with_result::<u32>(Route::new("/A", SizedBox::shrink()));
    let entry = LocalHistoryEntry::default();
    assert!(navigator.add_local_history_entry(active.id(), entry.clone()));
    assert!(
        navigator
            .pop_until_with_result(|route| route.id == root, 42_u32)
            .is_none()
    );
    assert!(!entry.is_attached());
    let mut awaited = std::pin::pin!(active.wait());
    assert_eq!(
        awaited
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready(Some(42))
    );
}

#[test]
fn restorable_replacement_preserves_its_recipe_and_never_runs_for_a_stale_target() {
    use incular_navigation::{Navigator, Page, RestorableRoute, Route, RouteRegistry};
    use incular_widgets::SizedBox;
    use serde_json::json;
    use std::{cell::Cell, rc::Rc};
    let navigator = Navigator::new();
    let routes = RouteRegistry::new();
    let root = routes
        .register_restorable("home", |_| Ok(Page::new("/", SizedBox::shrink())))
        .unwrap();
    let _ = routes
        .navigate_restorable(&navigator, RestorableRoute::new(root, json!(null)))
        .unwrap();

    let builds = Rc::new(Cell::new(0));
    let detail = routes
        .register_restorable("detail", {
            let builds = builds.clone();
            move |arguments| {
                builds.set(builds.get() + 1);
                Ok(Page::new(
                    format!("/B/{}", arguments["id"]),
                    SizedBox::shrink(),
                ))
            }
        })
        .unwrap();
    let recipe = RestorableRoute::new(detail, json!({"id": 24})).state(json!({"position": 10}));
    let old = navigator.push_with_result::<u32>(Route::new("/A", SizedBox::shrink()));
    let current = routes
        .replace_restorable(&navigator, old.id(), recipe.clone())
        .unwrap()
        .unwrap();
    assert_eq!(builds.get(), 1);
    assert_eq!(navigator.current().unwrap().id, current);
    assert_eq!(navigator.current_restorable_route(), Some(recipe.clone()));
    assert!(
        routes
            .replace_restorable(&navigator, old.id(), recipe.clone())
            .unwrap()
            .is_none()
    );
    assert_eq!(builds.get(), 1);
    assert!(old.is_complete());
    let snapshot = navigator.restoration_snapshot();
    assert_eq!(snapshot.routes.len(), 2);
    assert_eq!(snapshot.routes[1], recipe);
    let restored = Navigator::new();
    assert_eq!(
        routes
            .restore_navigator(&restored, &snapshot)
            .restored_routes,
        2
    );
    assert_eq!(restored.current().unwrap().name, "/B/24");
}

#[test]
fn a_declarative_completion_does_not_pop_lower_local_history() {
    use incular_navigation::{LocalHistoryEntry, Navigator, Page};
    use incular_widgets::SizedBox;
    use std::{cell::RefCell, rc::Rc};
    let make = |name| Page::new(name, SizedBox::shrink());
    let navigator = Navigator::new();
    navigator
        .set_pages([make("/"), make("lower"), make("upper")])
        .unwrap();
    let routes = navigator.routes();
    let log = Rc::new(RefCell::new(Vec::new()));
    let entries = ["lower", "upper"].map(|name| {
        let log = log.clone();
        LocalHistoryEntry::new(move || log.borrow_mut().push(name))
    });
    for (route, history) in routes[1..].iter().zip(&entries) {
        assert!(navigator.add_local_history_entry(route.id, history.clone()));
    }
    navigator.set_pages([make("/")]).unwrap();
    assert_eq!(&*log.borrow(), &["upper"]);
    assert!(entries.iter().all(|entry| !entry.is_attached()));
}

#[test]
fn retirement_reads_the_current_fallback_and_explicit_results_bypass_it() {
    use incular_navigation::{LocalHistoryEntry, Navigator, PopResult, Route};
    use incular_widgets::SizedBox;
    use std::{cell::Cell, rc::Rc};
    for mode in ["pop", "remove", "explicit", "local first", "null"] {
        let navigator = Navigator::new();
        navigator.push(Route::new("/", SizedBox::shrink()));
        let reads = Rc::new(Cell::new(0));
        let fallback = Rc::new(Cell::new(Some("initial")));
        let pending =
            navigator.push_with_result_or_else(Route::new("/result", SizedBox::shrink()), {
                let reads = reads.clone();
                let fallback = fallback.clone();
                move || {
                    reads.set(reads.get() + 1);
                    fallback.get()
                }
            });
        let mut result = std::pin::pin!(pending.wait());
        let mut context = Context::from_waker(Waker::noop());
        assert_eq!(result.as_mut().poll(&mut context), Poll::Pending);
        assert_eq!(reads.get(), 0);
        fallback.set((mode != "null").then_some("updated"));
        if mode == "local first" {
            assert!(navigator.add_local_history_entry(pending.id(), LocalHistoryEntry::default()));
            assert!(matches!(navigator.maybe_pop(), PopResult::HandledLocally));
            assert_eq!(reads.get(), 0);
            assert_eq!(result.as_mut().poll(&mut context), Poll::Pending);
            fallback.set(Some("after local back"));
        }

        match mode {
            "remove" => assert!(navigator.remove_route(pending.id()).is_some()),
            "explicit" => assert!(navigator.pop_with_result("explicit").is_ok()),
            _ => assert!(navigator.pop().is_some()),
        }
        let expected = if mode == "explicit" {
            Some("explicit")
        } else {
            fallback.get()
        };
        assert_eq!(result.as_mut().poll(&mut context), Poll::Ready(expected));
        assert_eq!(reads.get(), usize::from(mode != "explicit"));
    }
}

#[test]
fn a_panicking_default_cannot_keep_the_removed_route_pending() {
    use incular_navigation::{Navigator, Route};
    use incular_widgets::SizedBox;
    let navigator = Navigator::new();
    let result = navigator
        .push_with_result_or_else::<String>(Route::new("/result", SizedBox::shrink()), || {
            panic!("result provider failed")
        });
    let error = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| navigator.pop()));
    assert!(error.is_err());
    assert!(navigator.current().is_none());
    assert!(result.is_complete());
    let mut awaited = std::pin::pin!(result.wait());
    assert_eq!(
        awaited
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready(None)
    );
}
