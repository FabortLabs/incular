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
    let mut future = std::pin::pin!(pending.wait());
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
    let mut future = std::pin::pin!(pending.wait());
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

mod form_navigation {
    use super::*;
    use incular_navigation::PopResult;
    use incular_runtime::Signal;
    use incular_widgets::{Builder, Form, GenericFormField, internal::Key};

    #[test]
    fn changing_form_permission_retains_the_registered_field_and_reports_typed_results() {
        let nav = Navigator::new();
        let home = nav.push(Route::new("/", SizedBox::expand()));
        let mut hosted = Hosted::mount(&nav);
        let form = Form::new();
        let field = form.register_value(Some(String::from("draft")));
        let field_key = Key::from("form draft");
        let allowed = Signal::new(false);
        let reports = Rc::new(RefCell::new(Vec::new()));
        let scene = Builder::new({
            let (form, field, field_key, allowed, reports) = (
                form.clone(),
                field.clone(),
                field_key.clone(),
                allowed.clone(),
                reports.clone(),
            );
            move |_| {
                let widget = GenericFormField::new(|_: Option<&String>| SizedBox::shrink())
                    .state(field.clone());
                form.clone()
                    .child(Widget::from(widget).with_key(field_key.clone()))
                    .can_pop(allowed.get())
                    .on_pop_invoked_with_any_result({
                        let reports = reports.clone();
                        move |did_pop, result| {
                            reports
                                .borrow_mut()
                                .push((did_pop, *result.unwrap().downcast_ref::<i32>().unwrap()));
                        }
                    })
                    .into()
            }
        });
        let route = nav.push_with_result::<i32>(PageRouteBuilder::new("/draft", scene).build());
        let id = route.id();
        let mut answer = std::pin::pin!(route.wait());
        hosted.draw();
        let element = hosted.runtime.tree().element_with_key(&field_key).unwrap();
        let registered = field.id().unwrap();
        assert_eq!(form.field_count(), 1);
        field.did_change("edited".to_owned());

        assert_eq!(nav.maybe_pop_with_result(13_i32).err(), Some(13));
        assert_eq!(reports.borrow().as_slice(), [(false, 13)]);
        assert_eq!(nav.current().unwrap().id, id);

        allowed.set(true);
        hosted.draw();
        assert_eq!(
            hosted.runtime.tree().element_with_key(&field_key),
            Some(element)
        );
        assert_eq!(field.id(), Some(registered));
        assert_eq!(field.value().as_deref(), Some("edited"));
        assert_eq!(form.field_count(), 1);
        assert_eq!(nav.maybe_pop_with_result(17_i32).unwrap().id, id);
        assert_eq!(reports.borrow().as_slice(), [(false, 13), (true, 17)]);
        assert_eq!(
            answer
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop())),
            Poll::Ready(Some(17))
        );
        assert_eq!(nav.current().unwrap().id, home);
    }

    #[test]
    fn form_result_observer_without_can_pop_does_not_block_the_route() {
        let nav = Navigator::new();
        nav.push(Route::new("/", SizedBox::expand()));
        let mut hosted = Hosted::mount(&nav);
        let reports = Rc::new(RefCell::new(Vec::new()));
        let form = Form::of_child(SizedBox::shrink()).on_pop_invoked_with_result({
            let reports = reports.clone();
            move |did_pop, result| reports.borrow_mut().push((did_pop, result))
        });
        let route = nav.push_with_result::<serde_json::Value>(Route::new("/draft", form));
        hosted.draw();
        let result = serde_json::json!({"saved": true});
        assert_eq!(
            nav.maybe_pop_with_result(result.clone()).unwrap().id,
            route.id()
        );
        assert_eq!(reports.borrow().as_slice(), [(true, Some(result))]);
    }

    #[test]
    fn form_awaits_each_legacy_confirmation_before_popping() {
        let nav = Navigator::new();
        let home = nav.push(Route::new("/", SizedBox::expand()));
        let mut hosted = Hosted::mount(&nav);
        let tickets = Rc::new(RefCell::new(Vec::<Rc<Cell<Option<bool>>>>::new()));
        let detail = nav.push(Route::new(
            "/draft",
            Form::of_child(SizedBox::shrink()).on_will_pop({
                let tickets = tickets.clone();
                move || {
                    let ticket = Rc::new(Cell::new(None));
                    tickets.borrow_mut().push(ticket.clone());
                    std::future::poll_fn(move |_| ticket.get().map_or(Poll::Pending, Poll::Ready))
                }
            }),
        ));
        hosted.draw();
        let mut cx = Context::from_waker(Waker::noop());
        for allow in [false, true] {
            let mut request = std::pin::pin!(nav.maybe_pop_async());
            assert!(request.as_mut().poll(&mut cx).is_pending());
            assert_eq!(nav.current().unwrap().id, detail);
            tickets.borrow().last().unwrap().set(Some(allow));
            let ready = request.as_mut().poll(&mut cx);
            if allow {
                assert!(
                    matches!(ready, Poll::Ready(PopResult::Popped(route)) if route.id == detail)
                );
                assert_eq!(nav.current().unwrap().id, home);
            } else {
                assert!(matches!(ready, Poll::Ready(PopResult::Blocked)));
                assert_eq!(nav.current().unwrap().id, detail);
            }
        }
        assert_eq!(tickets.borrow().len(), 2);
    }

    #[test]
    fn replacing_guard_families_does_not_remount_the_form_child_or_leave_a_stale_veto() {
        let nav = Navigator::new();
        let home = nav.push(Route::new("/", SizedBox::expand()));
        let mut hosted = Hosted::mount(&nav);
        let mode = Signal::new(0);
        let legacy_calls = Rc::new(Cell::new(0));
        let key = Key::from("persistent form child");
        let form = Form::of_child(Widget::from(SizedBox::shrink()).with_key(key.clone()));
        let scene = Builder::new({
            let (mode, legacy_calls) = (mode.clone(), legacy_calls.clone());
            move |_| {
                let form = form.clone();
                match mode.get() {
                    0 => form.can_pop(false),
                    1 => form.on_will_pop({
                        let legacy_calls = legacy_calls.clone();
                        move || {
                            legacy_calls.set(legacy_calls.get() + 1);
                            std::future::ready(false)
                        }
                    }),
                    _ => form,
                }
                .into()
            }
        });
        let detail = nav.push(Route::new("/draft", scene));
        hosted.draw();
        let child = hosted.runtime.tree().element_with_key(&key).unwrap();
        assert!(matches!(nav.maybe_pop(), PopResult::Blocked));

        mode.set(1);
        hosted.draw();
        assert_eq!(hosted.runtime.tree().element_with_key(&key), Some(child));
        assert!(matches!(
            pollster::block_on(nav.maybe_pop_async()),
            PopResult::Blocked
        ));
        assert_eq!(legacy_calls.get(), 1);
        assert_eq!(nav.current().unwrap().id, detail);

        mode.set(2);
        hosted.draw();
        assert_eq!(hosted.runtime.tree().element_with_key(&key), Some(child));
        assert!(
            matches!(pollster::block_on(nav.maybe_pop_async()), PopResult::Popped(route) if route.id == detail)
        );
        assert_eq!(legacy_calls.get(), 1);
        assert_eq!(nav.current().unwrap().id, home);
    }

    #[test]
    fn form_rejects_mixing_incompatible_navigation_handlers_in_either_order() {
        let mut builders = [
            catch_unwind(|| Form::new().can_pop(true).on_will_pop(|| async { true })),
            catch_unwind(|| Form::new().on_will_pop(|| async { true }).can_pop(true)),
            catch_unwind(|| {
                Form::new()
                    .on_pop_invoked(|_| {})
                    .on_pop_invoked_with_result(|_, _| {})
            }),
            catch_unwind(|| {
                Form::new()
                    .on_pop_invoked_with_result(|_, _| {})
                    .on_pop_invoked(|_| {})
            }),
        ];
        assert!(builders.iter_mut().all(|result| result.is_err()));
    }
}
