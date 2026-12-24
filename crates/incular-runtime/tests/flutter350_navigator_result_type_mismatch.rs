use std::{
    cell::RefCell,
    future::Future,
    rc::Rc,
    task::{Context, Poll, Waker},
};

use incular_config::Constraints;
use incular_core::{DiagnosticLevel, FlutterError, InputEvent, Offset, PointerPhase, Size};
use incular_navigation::{
    Navigator, NavigatorPopResultError, PageRouteBuilder, PendingRoute, PopDecision, Route,
    RouteSettings,
};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{Center, GestureDetector, HitTestBehavior, SizedBox, Stack, Widget};

type RejectionLog = Rc<RefCell<Vec<(String, Option<FlutterError>)>>>;

fn button(key: &str, on_tap: impl Fn() + 'static) -> Widget {
    Widget::from(Center::new(
        GestureDetector::new(SizedBox::square(80.))
            .behavior(HitTestBehavior::Opaque)
            .on_tap(on_tap),
    ))
    .with_key(key)
}

fn tap(runtime: &mut Runtime) {
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(160., 120.),
        });
    }
}

fn verify_mismatch(maybe: bool, detailed: bool) {
    use incular_core::time::Instant;
    use std::time::Duration;

    let nav = Navigator::new();
    let pending: Rc<RefCell<Option<PendingRoute<bool>>>> = Rc::default();
    let rejected: RejectionLog = Rc::default();
    nav.push(Route::new(
        "/",
        button("open", {
            let nav = nav.clone();
            let pending = pending.clone();
            let rejected = rejected.clone();
            move || {
                let for_pop = nav.clone();
                let rejected = rejected.clone();
                let target = button("wrong type", move || {
                    let value = if maybe { "YES" } else { "NO" };
                    let outcome = if detailed {
                        let returned = if maybe {
                            for_pop.try_maybe_pop_with_result(value.to_owned())
                        } else {
                            for_pop.try_pop_with_result(value.to_owned())
                        };
                        let error = returned.err().expect("a mismatched result must not pop");
                        let diagnostic = error
                            .diagnostic()
                            .cloned()
                            .expect("wrong type must be diagnosed");
                        (error.into_value(), Some(diagnostic))
                    } else {
                        let returned = if maybe {
                            for_pop.maybe_pop_with_result(value.to_owned())
                        } else {
                            for_pop.pop_with_result(value.to_owned())
                        };
                        (
                            returned.err().expect("a mismatched result must not pop"),
                            None,
                        )
                    };
                    rejected.borrow_mut().push(outcome);
                });
                *pending.borrow_mut() = Some(
                    nav.push_with_result::<bool>(
                        PageRouteBuilder::new("", target)
                            .settings(RouteSettings::default())
                            .build(),
                    ),
                );
            }
        }),
    ));

    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &nav,
        &runtime.spawner().scope(),
    )));
    runtime
        .register_builder(runtime.tree().root().unwrap(), {
            let outlet = outlet.clone();
            move || Stack::new([outlet.borrow().widget()]).into()
        })
        .unwrap();
    let constraints = Constraints::tight(Size::new(320., 240.));
    let start = Instant::now();
    runtime.run_frame_at(constraints, start).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let draw = |runtime: &mut Runtime, ms| {
        RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            constraints,
            start + Duration::from_millis(ms),
        )
        .unwrap();
    };
    draw(&mut runtime, 1);
    tap(&mut runtime);
    draw(&mut runtime, 2);
    draw(&mut runtime, 350);

    let pending = pending.borrow_mut().take().unwrap();
    let detail = pending.id();
    let mut caller = std::pin::pin!(pending.wait());
    let key = "wrong type".into();
    let mounted = runtime.tree().element_with_key(&key).unwrap();
    tap(&mut runtime);
    let [(value, diagnostic)]: [(String, Option<FlutterError>); 1] =
        rejected.take().try_into().unwrap();
    assert_eq!(value, if maybe { "YES" } else { "NO" });
    if detailed {
        let diagnostic = diagnostic.unwrap();
        let method = if maybe { "maybePop" } else { "pop" };
        let [summary, description, route, result] = diagnostic.diagnostics() else {
            panic!("expected a structured result-type report: {diagnostic}");
        };
        assert_eq!(summary.level(), DiagnosticLevel::Summary);
        assert_eq!(
            summary.as_str(),
            "A request was made to pop a route with a result of type String, but the route expected a value of type bool."
        );
        assert_eq!(description.level(), DiagnosticLevel::Info);
        assert_eq!(
            description.as_str(),
            format!(
                "This usually happens when the type provided to Navigator.{method}() is not a subtype of the type expected by the Route (e.g. DialogRoute<Null>), or when a generic type is explicitly provided to a route creation method (such as showRawDialog<T>()) but the popped value does not match this type."
            )
        );
        assert_eq!(
            route.as_str(),
            "The route was: PageRouteBuilder<bool>(RouteSettings(none, null), animation: AnimationController(⏭ 1.000; paused))"
        );
        assert_eq!(result.as_str(), format!("The provided result was: {value}"));
        assert!(diagnostic.to_string_deep().starts_with("FlutterError"));
    } else {
        assert!(diagnostic.is_none());
    }
    assert_eq!(nav.current().unwrap().id, detail);
    assert_eq!(runtime.tree().element_with_key(&key), Some(mounted));
    let mut cx = Context::from_waker(Waker::noop());
    assert_eq!(caller.as_mut().poll(&mut cx), Poll::Pending);

    assert_eq!(nav.pop_with_result(true).unwrap().id, detail);
    assert_eq!(caller.as_mut().poll(&mut cx), Poll::Ready(Some(true)));
}

/// navigator_test.dart:6515; verify both Rust return forms.
#[test]
fn wrong_type_imperative_pop_returns_the_original_string_and_keeps_the_bool_route() {
    verify_mismatch(false, false);
    verify_mismatch(false, true);
}

/// navigator_test.dart:6579; verify both Rust return forms.
#[test]
fn wrong_type_maybe_pop_returns_the_original_string_and_keeps_the_bool_route() {
    verify_mismatch(true, false);
    verify_mismatch(true, true);
}

#[test]
fn a_mismatch_is_checked_before_guards_and_does_not_consume_local_history() {
    use incular_navigation::LocalHistoryEntry;
    use std::cell::Cell;

    let nav = Navigator::new();
    nav.push(Route::new("root", SizedBox::expand()));
    let top = nav.push_with_result::<bool>(Route::new("typed", SizedBox::expand()));
    let local_removed = Rc::new(Cell::new(false));
    let history = LocalHistoryEntry::new({
        let local_removed = local_removed.clone();
        move || local_removed.set(true)
    });
    assert!(nav.add_local_history_entry(top.id(), history));
    let guards = Rc::new(Cell::new(0));
    nav.set_pop_guard({
        let guards = guards.clone();
        move |_| {
            guards.set(guards.get() + 1);
            PopDecision::Deny
        }
    });
    for guarded in [true, false] {
        let result = if guarded {
            nav.try_maybe_pop_with_result("bad".to_owned())
        } else {
            nav.try_pop_with_result("bad".to_owned())
        };
        assert!(matches!(
            result,
            Err(NavigatorPopResultError::TypeMismatch { .. })
        ));
    }
    assert_eq!(guards.get(), 0);
    assert!(!local_removed.get());
    assert!(!top.is_complete());
    assert!(matches!(
        nav.try_maybe_pop_with_result(true),
        Err(NavigatorPopResultError::NotPopped(true))
    ));
    assert_eq!(guards.get(), 1);
    nav.clear_pop_guard();
    assert!(matches!(
        nav.try_pop_with_result(false),
        Err(NavigatorPopResultError::NotPopped(false))
    ));
    assert!(local_removed.get());
    assert!(!top.is_complete());
    assert_eq!(nav.try_pop_with_result(true).unwrap().id, top.id());
}
