//! Mounted Flutter 3.50.0 Navigator result completion on route removal.
use incular_config::Constraints;
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size,
};
use incular_navigation::{Navigator, PendingRoute, Route};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    Center, GestureDetector, HitTestBehavior, SizedBox, TapRegionSurface, Widget, internal::Key,
};
use std::{
    cell::RefCell,
    future::Future,
    rc::Rc,
    task::{Context, Poll, Waker},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

struct Host {
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
}

impl Host {
    fn new(navigator: &Navigator) -> Self {
        let mut runtime = Runtime::new(TapRegionSurface::new(SizedBox::shrink()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            navigator,
            &runtime.spawner().scope(),
        )));
        let mounted = outlet.clone();
        let root = runtime.tree().root().unwrap();
        runtime
            .register_builder(root, move || {
                TapRegionSurface::new(SizedBox::from_size(VIEW).child(mounted.borrow().widget()))
                    .into()
            })
            .unwrap();
        runtime.run_frame(Constraints::tight(VIEW)).unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        Self { runtime, outlet }
    }

    fn frame(&mut self) {
        RouteOutlet::present_frame(&self.outlet, &mut self.runtime, Constraints::tight(VIEW))
            .unwrap();
    }

    fn tap(&mut self, name: &'static str) {
        let id = self
            .runtime
            .tree()
            .element_with_key(&Key::from(name))
            .unwrap();
        let rect = self.runtime.tree().element_bounds(id).unwrap();
        let position = rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.);
        for (phase, buttons) in [
            (PointerPhase::Down, PRIMARY_POINTER_BUTTON),
            (PointerPhase::Up, 0),
        ] {
            let _ = self.runtime.handle_input(InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                kind: PointerDeviceKind::Touch,
                buttons,
                button: Some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::EMPTY,
                phase,
                position,
            });
        }
    }
}

fn page(name: &'static str, action: impl Fn() + 'static) -> Route {
    let gesture = GestureDetector::new(SizedBox::square(120.))
        .behavior(HitTestBehavior::Opaque)
        .on_tap(action);
    Route::new(
        name,
        Center::new(Widget::from(gesture).with_key(Key::from(name))),
    )
}

#[test]
fn removing_the_awaited_route_completes_its_caller_with_the_supplied_result() {
    let navigator = Navigator::new();
    let captured = Rc::new(RefCell::new(None::<PendingRoute<String>>));
    let root = navigator.push(page("/", {
        let navigator = navigator.clone();
        let captured = captured.clone();
        move || *captured.borrow_mut() = Some(navigator.push_with_result(page("/A", || {})))
    }));
    let mut host = Host::new(&navigator);
    host.frame();
    host.tap("/");
    host.frame();
    let current = captured
        .borrow_mut()
        .take()
        .expect("real tap pushed the awaited route");
    assert_eq!(navigator.current().unwrap().id, current.id());
    let mut call = Box::pin(current.wait());
    let mut context = Context::from_waker(Waker::noop());
    assert_eq!(call.as_mut().poll(&mut context), Poll::Pending);
    assert!(
        navigator
            .remove_route_with_result(current.id(), "B".to_owned())
            .is_ok()
    );
    assert_eq!(
        call.as_mut().poll(&mut context),
        Poll::Ready(Some("B".to_owned()))
    );
    assert_eq!(navigator.current().unwrap().name, "/");
    host.frame();
    assert!(
        host.runtime
            .tree()
            .element_with_key(&Key::from("/"))
            .is_some()
    );
    let _ = navigator.remove_route(root);
}

#[test]
fn removing_the_route_below_a_new_top_completes_only_the_lower_caller() {
    let navigator = Navigator::new();
    let lower = Rc::new(RefCell::new(None::<PendingRoute<String>>));
    let upper = Rc::new(RefCell::new(None::<PendingRoute<String>>));
    let root = navigator.push(page("/", {
        let navigator = navigator.clone();
        let lower = lower.clone();
        let upper = upper.clone();
        move || {
            let nested = navigator.clone();
            let upper = upper.clone();
            *lower.borrow_mut() = Some(navigator.push_with_result(page("/A", move || {
                *upper.borrow_mut() = Some(nested.push_with_result(page("/B", || {})));
            })));
        }
    }));
    let mut host = Host::new(&navigator);
    host.frame();
    host.tap("/");
    host.frame();
    let lower = lower.borrow_mut().take().expect("tap mounted /A");
    let mut lower_call = Box::pin(lower.wait());
    let mut context = Context::from_waker(Waker::noop());
    assert_eq!(lower_call.as_mut().poll(&mut context), Poll::Pending);

    host.tap("/A");
    let upper = upper.borrow_mut().take().expect("tap pushed /B");
    // Like the original, remove /A before pumping the newly pushed top.
    assert!(
        navigator
            .remove_route_below_with_result(upper.id(), "A".to_owned())
            .is_ok()
    );
    assert_eq!(
        lower_call.as_mut().poll(&mut context),
        Poll::Ready(Some("A".to_owned()))
    );
    assert!(!upper.is_complete());
    assert_eq!(navigator.current().unwrap().id, upper.id());
    host.frame();
    assert!(
        host.runtime
            .tree()
            .element_with_key(&Key::from("/B"))
            .is_some()
    );
    let _ = navigator.remove_route(root);
}

#[test]
fn replacing_the_awaited_route_completes_it_with_no_value() {
    let navigator = Navigator::new();
    let captured = Rc::new(RefCell::new(None::<PendingRoute<String>>));
    let root = navigator.push(page("/", {
        let navigator = navigator.clone();
        let captured = captured.clone();
        move || *captured.borrow_mut() = Some(navigator.push_with_result(page("/A", || {})))
    }));
    let mut host = Host::new(&navigator);
    host.frame();
    host.tap("/");
    host.frame();
    let pending = captured.borrow_mut().take().expect("tap mounted /A");
    let mut completion = Box::pin(pending.wait());
    let mut context = Context::from_waker(Waker::noop());
    assert_eq!(completion.as_mut().poll(&mut context), Poll::Pending);
    let previous = navigator
        .replace_route(pending.id(), page("/B", || {}))
        .unwrap();
    assert_eq!(previous.id, pending.id());
    assert_eq!(completion.as_mut().poll(&mut context), Poll::Ready(None));
    assert_eq!(navigator.current().unwrap().name, "/B");
    host.frame();
    assert!(
        host.runtime
            .tree()
            .element_with_key(&Key::from("/B"))
            .is_some()
    );
    let _ = navigator.remove_route(root);
}
