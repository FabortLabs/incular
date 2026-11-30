use std::{
    cell::{Cell, RefCell},
    future::Future,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    task::{Context, Poll, Waker},
};

use incular_config::Constraints;
use incular_core::Size;
use incular_navigation::{Navigator, PageRouteBuilder, Route};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{PopScope, SizedBox, Stack, Widget};

struct Hosted {
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
}

impl Hosted {
    fn mount(navigator: &Navigator) -> Self {
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            navigator,
            &runtime.spawner().scope(),
        )));
        runtime
            .register_builder(runtime.tree().root().unwrap(), {
                let outlet = outlet.clone();
                move || Stack::new([outlet.borrow().widget()]).into()
            })
            .unwrap();
        runtime.run_frame(bounds()).unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        let mut hosted = Self { runtime, outlet };
        hosted.draw();
        hosted
    }

    fn draw(&mut self) {
        RouteOutlet::present_frame(&self.outlet, &mut self.runtime, bounds()).unwrap();
    }
}

fn bounds() -> Constraints {
    Constraints::tight(Size::new(320., 240.))
}

/// pop_scope_test.dart:79
#[test]
fn a_root_veto_reports_the_same_opaque_result_object_and_does_not_pop() {
    #[derive(Debug)]
    struct Opaque;
    let attempted = Rc::new(Opaque);
    let calls = Rc::new(Cell::new(0));
    let scope = PopScope::new(SizedBox::expand())
        .can_pop(false)
        .on_pop_invoked_with_any_result({
            let attempted = attempted.clone();
            let calls = calls.clone();
            move |did_pop, result| {
                assert!(!did_pop);
                let reported = result.unwrap().downcast_ref::<Rc<Opaque>>().unwrap();
                assert!(Rc::ptr_eq(reported, &attempted));
                calls.set(calls.get() + 1);
            }
        });
    let nav = Navigator::new();
    let home = nav.push(Route::new("/", scope));
    let mut hosted = Hosted::mount(&nav);
    let uncommitted = nav.maybe_pop_with_result(attempted.clone()).err().unwrap();
    assert!(Rc::ptr_eq(&uncommitted, &attempted));
    hosted.draw();
    assert_eq!(calls.get(), 1);
    assert_eq!(nav.current().unwrap().id, home);
}

/// pop_scope_test.dart:107
#[test]
fn a_loose_scope_reads_a_narrow_route_result_without_changing_its_type() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let scope = PopScope::new(SizedBox::expand())
        .can_pop(false)
        .on_pop_invoked_with_any_result({
            let calls = calls.clone();
            move |did_pop, result| {
                calls
                    .borrow_mut()
                    .push((did_pop, *result.unwrap().downcast_ref::<i32>().unwrap()));
            }
        });
    let allow = scope.controller();
    let nav = Navigator::new();
    let home = nav.push(Route::new("/", SizedBox::expand()));
    let mut hosted = Hosted::mount(&nav);
    let pending = nav.push_with_result::<i32>(PageRouteBuilder::new("/detail", scope).build());
    let id = pending.id();
    let mut future = Box::pin(pending.wait());
    let mut cx = Context::from_waker(Waker::noop());
    hosted.draw();

    assert_eq!(nav.maybe_pop_with_result(13_i32).err().unwrap(), 13);
    assert_eq!(*calls.borrow(), [(false, 13)]);
    assert_eq!(nav.current().unwrap().id, id);
    assert_eq!(future.as_mut().poll(&mut cx), Poll::Pending);

    allow.set_can_pop(true);
    assert_eq!(nav.maybe_pop_with_result(13_i32).unwrap().id, id);
    assert_eq!(*calls.borrow(), [(false, 13), (true, 13)]);
    assert_eq!(future.as_mut().poll(&mut cx), Poll::Ready(Some(13)));
    assert_eq!(nav.current().unwrap().id, home);
}

#[test]
fn a_panicking_scope_cannot_break_the_accepted_typed_result_delivery() {
    use incular_navigation::RouteLifetime;

    let nav = Navigator::new();
    nav.push(Route::new("/", SizedBox::expand()));
    let mut hosted = Hosted::mount(&nav);
    let lifetime = Rc::new(RefCell::new(None::<RouteLifetime>));
    let pending = nav.push_with_result::<String>(Route::new(
        "/detail",
        PopScope::new(SizedBox::expand()).on_pop_invoked_with_any_result({
            let lifetime = lifetime.clone();
            move |did_pop, result| {
                assert!(did_pop);
                assert!(!lifetime.borrow().as_ref().unwrap().is_live());
                assert_eq!(
                    result.unwrap().downcast_ref::<String>().unwrap(),
                    "confirmed"
                );
                panic!("application pop callback")
            }
        }),
    ));
    *lifetime.borrow_mut() = nav.lifetime_of(pending.id());
    let mut future = Box::pin(pending.wait());
    hosted.draw();
    let result = catch_unwind(AssertUnwindSafe(|| {
        nav.maybe_pop_with_result("confirmed".to_owned())
    }));
    let Err(error) = result else {
        panic!("the actual application panic should resume")
    };
    assert_eq!(
        error.downcast_ref::<&str>(),
        Some(&"application pop callback")
    );
    assert_eq!(nav.current().unwrap().name, "/");
    let mut cx = Context::from_waker(Waker::noop());
    assert_eq!(
        future.as_mut().poll(&mut cx),
        Poll::Ready(Some("confirmed".to_owned()))
    );
}
