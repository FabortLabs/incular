use std::{
    cell::RefCell,
    future::Future,
    rc::Rc,
    task::{Context, Poll, Waker},
};

use incular_config::Constraints;
use incular_core::{InputEvent, Offset, PointerPhase, Size};
use incular_navigation::{Navigator, PageRouteBuilder, PendingRoute, Route};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{Center, GestureDetector, HitTestBehavior, SizedBox, Stack, Widget};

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

fn verify_mismatch(maybe: bool) {
    use incular_core::time::Instant;
    use std::time::Duration;

    let nav = Navigator::new();
    let pending: Rc<RefCell<Option<PendingRoute<bool>>>> = Rc::default();
    let rejected: Rc<RefCell<Vec<String>>> = Rc::default();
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
                    let returned = if maybe {
                        for_pop.maybe_pop_with_result(value.to_owned())
                    } else {
                        for_pop.pop_with_result(value.to_owned())
                    };
                    rejected
                        .borrow_mut()
                        .push(returned.err().expect("a mismatched result must not pop"));
                });
                *pending.borrow_mut() = Some(
                    nav.push_with_result::<bool>(PageRouteBuilder::new("/detail", target).build()),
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
    let mut caller = Box::pin(pending.wait());
    let key = "wrong type".into();
    let mounted = runtime.tree().element_with_key(&key).unwrap();
    tap(&mut runtime);
    assert_eq!(*rejected.borrow(), [if maybe { "YES" } else { "NO" }]);
    assert_eq!(nav.current().unwrap().id, detail);
    assert_eq!(runtime.tree().element_with_key(&key), Some(mounted));
    let mut cx = Context::from_waker(Waker::noop());
    assert_eq!(caller.as_mut().poll(&mut cx), Poll::Pending);

    assert_eq!(nav.pop_with_result(true).unwrap().id, detail);
    assert_eq!(caller.as_mut().poll(&mut cx), Poll::Ready(Some(true)));
}

/// navigator_test.dart:6515, portable Rust rejection, not Dart's exception text.
#[test]
fn wrong_type_imperative_pop_returns_the_original_string_and_keeps_the_bool_route() {
    verify_mismatch(false);
}

/// navigator_test.dart:6579, portable Rust rejection, not Dart's exception text.
#[test]
fn wrong_type_maybe_pop_returns_the_original_string_and_keeps_the_bool_route() {
    verify_mismatch(true);
}
