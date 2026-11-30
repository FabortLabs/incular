//! Input delivered after a Navigator push but before the next build.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size,
};
use incular_navigation::{Navigator, Route};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    Align, Alignment, Directionality, GestureDetector, HitTestBehavior, Listener, Positioned, Row,
    SizedBox, Stack, TapRegionSurface, TextDirection, Widget,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

struct Scene {
    navigator: Navigator,
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    log: Rc<RefCell<Vec<&'static str>>>,
    cancelled: Rc<Cell<usize>>,
}

impl Scene {
    fn mount() -> Self {
        let navigator = Navigator::new();
        let log = Rc::new(RefCell::new(Vec::new()));
        let cancelled = Rc::new(Cell::new(0));
        let opening = {
            let (navigator, log) = (navigator.clone(), log.clone());
            move || {
                log.borrow_mut().push("left");
                navigator.push(second_route(log.clone()));
            }
        };
        let right = {
            let log = log.clone();
            move || log.borrow_mut().push("right")
        };
        let target = |name, on_tap: Box<dyn Fn()>| {
            Widget::from(
                GestureDetector::new(SizedBox::square(80.))
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap(on_tap),
            )
            .with_key(name)
        };
        navigator.push(Route::new(
            "/",
            Directionality::new(
                TextDirection::Ltr,
                Align::new(
                    Alignment::TOP_LEFT,
                    Row::new([
                        target("left", Box::new(opening)),
                        Widget::from(
                            Listener::new(target("right", Box::new(right))).on_pointer_cancel({
                                let cancelled = cancelled.clone();
                                move |_| cancelled.set(cancelled.get() + 1)
                            }),
                        ),
                    ]),
                ),
            ),
        ));
        let mut runtime = Runtime::new(TapRegionSurface::new(SizedBox::shrink()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &navigator,
            &runtime.spawner().scope(),
        )));
        let root = runtime.tree().root().unwrap();
        runtime
            .register_builder(root, {
                let outlet = outlet.clone();
                let outside = target(
                    "outside",
                    Box::new({
                        let log = log.clone();
                        move || log.borrow_mut().push("outside")
                    }),
                );
                move || {
                    let outside =
                        Widget::from(Positioned::new(outside.clone()).left(500.).top(20.));
                    TapRegionSurface::new(
                        SizedBox::from_size(VIEW)
                            .child(Stack::new([outlet.borrow().widget(), outside])),
                    )
                    .into()
                }
            })
            .unwrap();
        runtime.run_frame(Constraints::tight(VIEW)).unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        RouteOutlet::present_frame(&outlet, &mut runtime, Constraints::tight(VIEW)).unwrap();
        Self {
            navigator,
            runtime,
            outlet,
            log,
            cancelled,
        }
    }

    fn point(&self, key: &'static str) -> Offset {
        let tree = self.runtime.tree();
        let rect = tree
            .element_with_key(&key.into())
            .and_then(|id| tree.element_bounds(id))
            .expect("mounted target");
        rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.)
    }

    fn contact(&mut self, pointer: u64, phase: PointerPhase, position: Offset) {
        let buttons = if phase == PointerPhase::Down {
            PRIMARY_POINTER_BUTTON
        } else {
            0
        };
        let _ = self.runtime.handle_input(InputEvent::PointerWithMetadata {
            pointer,
            device: 1,
            kind: PointerDeviceKind::Touch,
            buttons,
            button: Some(PRIMARY_POINTER_BUTTON),
            sample: PointerSampleMetadata::EMPTY,
            phase,
            position,
        });
    }

    fn tap(&mut self, pointer: u64, position: Offset) {
        self.contact(pointer, PointerPhase::Down, position);
        self.contact(pointer, PointerPhase::Up, position);
    }

    fn assert_push_is_not_built(&self) {
        assert_eq!(self.navigator.current().unwrap().name, "/second");
        assert!(
            self.runtime
                .tree()
                .element_with_key(&"second route".into())
                .is_none()
        );
        assert!(
            self.runtime
                .tree()
                .element_with_key(&"right".into())
                .is_some()
        );
    }

    fn present(&mut self) {
        RouteOutlet::present_frame(&self.outlet, &mut self.runtime, Constraints::tight(VIEW))
            .unwrap();
        assert!(
            self.runtime
                .tree()
                .element_with_key(&"second route".into())
                .is_some()
        );
    }
}

fn second_route(log: Rc<RefCell<Vec<&'static str>>>) -> Route {
    Route::new(
        "/second",
        Align::new(
            Alignment::TOP_LEFT,
            Widget::from(
                GestureDetector::new(SizedBox::square(80.))
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap(move || log.borrow_mut().push("second")),
            )
            .with_key("second route"),
        ),
    )
}

/// navigator_test.dart:544
#[test]
fn new_gestures_cannot_activate_the_departing_route_before_build() {
    let mut scene = Scene::mount();
    let (left, right) = (scene.point("left"), scene.point("right"));
    scene.tap(1, right);
    assert_eq!(
        *scene.log.borrow(),
        ["right"],
        "control: hit before navigation"
    );
    scene.log.borrow_mut().clear();

    scene.tap(1, left);
    assert_eq!(*scene.log.borrow(), ["left"]);
    scene.assert_push_is_not_built();
    scene.tap(2, right);
    assert_eq!(*scene.log.borrow(), ["left"]);
    scene.present();
}

/// navigator_test.dart:659
#[test]
fn a_push_cancels_a_pending_gesture_on_the_departing_route() {
    let mut scene = Scene::mount();
    let (left, right) = (scene.point("left"), scene.point("right"));
    scene.contact(23, PointerPhase::Down, right);
    assert!(scene.log.borrow().is_empty());
    scene.tap(1, left);
    assert_eq!(*scene.log.borrow(), ["left"]);
    scene.assert_push_is_not_built();
    assert_eq!(scene.cancelled.get(), 1, "cancel before physical release");
    scene.contact(23, PointerPhase::Up, right);
    assert_eq!(scene.cancelled.get(), 1);
    assert_eq!(*scene.log.borrow(), ["left"]);
    scene.present();
}

#[test]
fn blocked_navigation_input_does_not_gate_unrelated_siblings_or_the_next_route() {
    let mut scene = Scene::mount();
    let (left, right, outside) = (
        scene.point("left"),
        scene.point("right"),
        scene.point("outside"),
    );
    scene.tap(1, left);
    scene.assert_push_is_not_built();
    scene.tap(2, right);
    scene.tap(3, outside);
    assert_eq!(*scene.log.borrow(), ["left", "outside"]);
    scene.present();
    let second = scene.point("second route");
    scene.tap(2, second);
    assert_eq!(*scene.log.borrow(), ["left", "outside", "second"]);
}

#[test]
fn presenting_after_an_out_of_band_push_cancels_the_departing_contact() {
    let mut scene = Scene::mount();
    let right = scene.point("right");
    scene.contact(23, PointerPhase::Down, right);
    scene.navigator.push(second_route(scene.log.clone()));
    scene.present();
    assert_eq!(scene.cancelled.get(), 1);
    scene.contact(23, PointerPhase::Up, right);
    assert_eq!(scene.cancelled.get(), 1);
    assert!(scene.log.borrow().is_empty());
}
