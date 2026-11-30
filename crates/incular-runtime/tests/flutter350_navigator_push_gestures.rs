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
    Align, Alignment, Directionality, GestureDetector, HitTestBehavior, IgnorePointer, Listener,
    Positioned, Row, SizedBox, Stack, TapRegionSurface, TextDirection, Widget,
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
        Self::mount_with_observer(None)
    }

    fn mount_with_observer(observer: Option<Rc<Cell<usize>>>) -> Self {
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
                    let mut children = vec![outlet.borrow().widget(), outside];
                    if let Some(observer) = &observer {
                        let observer = observer.clone();
                        children.push(
                            Positioned::new(
                                Listener::new(IgnorePointer::new(SizedBox::square(80.)))
                                    .behavior(HitTestBehavior::Translucent)
                                    .on_pointer_down(move |_| observer.set(observer.get() + 1)),
                            )
                            .left(80.)
                            .top(0.)
                            .into(),
                        );
                    }
                    TapRegionSurface::new(SizedBox::from_size(VIEW).child(Stack::new(children)))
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
fn a_translucent_sibling_still_receives_down_above_a_stale_route() {
    let observed = Rc::new(Cell::new(0));
    let mut scene = Scene::mount_with_observer(Some(observed.clone()));
    let (left, right) = (scene.point("left"), scene.point("right"));
    scene.tap(1, right);
    assert_eq!(observed.get(), 1);
    let hit = scene.runtime.tree().pointer_hit_test(right);
    assert_eq!(
        scene
            .runtime
            .tree()
            .pointer_hit_metadata::<incular_widgets::internal::RouteInputFence>(&hit)
            .count(),
        1,
        "the independent listener and route share the hit path before navigation",
    );
    scene.log.borrow_mut().clear();

    scene.tap(2, left);
    scene.assert_push_is_not_built();
    scene.tap(3, right);
    assert_eq!(
        observed.get(),
        2,
        "the unrelated hit path still receives input"
    );
    assert_eq!(*scene.log.borrow(), ["left"]);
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

#[test]
fn widgets_app_named_navigation_fences_new_and_held_pointer_contacts() {
    use std::cell::Cell;

    use incular_widgets::{WidgetsApp, WidgetsAppController};

    let events = Rc::new(RefCell::new(Vec::new()));
    let cancels = Rc::new(Cell::new(0));
    let controller = Rc::new(RefCell::new(None::<WidgetsAppController>));
    let left: Widget = GestureDetector::new(SizedBox::square(80.))
        .behavior(HitTestBehavior::Opaque)
        .on_tap({
            let (controller, events) = (controller.clone(), events.clone());
            move || {
                events.borrow_mut().push("left");
                controller
                    .borrow()
                    .as_ref()
                    .unwrap()
                    .push_route("/second")
                    .unwrap();
            }
        })
        .into();
    let right: Widget = Listener::new(
        GestureDetector::new(SizedBox::square(80.))
            .behavior(HitTestBehavior::Opaque)
            .on_tap({
                let events = events.clone();
                move || events.borrow_mut().push("right")
            }),
    )
    .on_pointer_cancel({
        let cancels = cancels.clone();
        move |_| cancels.set(cancels.get() + 1)
    })
    .into();
    let app = WidgetsApp::new(Align::new(
        Alignment::TOP_LEFT,
        Row::new([left.with_key("app left"), right.with_key("app right")]),
    ))
    .route("/second", || {
        Widget::from(SizedBox::expand()).with_key("app second")
    });
    *controller.borrow_mut() = Some(app.controller());
    let mut runtime = Runtime::new(app.into()).unwrap();
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    let point = |runtime: &Runtime, key: &'static str| {
        let tree = runtime.tree();
        let rect = tree
            .element_bounds(tree.element_with_key(&key.into()).unwrap())
            .unwrap();
        rect.origin + Offset::new(40., 40.)
    };
    let contact = |runtime: &mut Runtime, pointer, phase, position| {
        let _ = runtime.handle_input(InputEvent::PointerWithMetadata {
            pointer,
            device: 1,
            kind: PointerDeviceKind::Touch,
            buttons: if phase == PointerPhase::Down {
                PRIMARY_POINTER_BUTTON
            } else {
                0
            },
            button: Some(PRIMARY_POINTER_BUTTON),
            sample: PointerSampleMetadata::EMPTY,
            phase,
            position,
        });
    };
    let left = point(&runtime, "app left");
    let right = point(&runtime, "app right");
    contact(&mut runtime, 23, PointerPhase::Down, right);
    assert!(events.borrow().is_empty());
    contact(&mut runtime, 1, PointerPhase::Down, left);
    contact(&mut runtime, 1, PointerPhase::Up, left);
    assert_eq!(*events.borrow(), ["left"]);
    assert_eq!(
        controller
            .borrow()
            .as_ref()
            .unwrap()
            .current_route()
            .location(),
        "/second"
    );
    assert!(
        runtime
            .tree()
            .element_with_key(&"app second".into())
            .is_none()
    );

    contact(&mut runtime, 42, PointerPhase::Down, right);
    contact(&mut runtime, 42, PointerPhase::Up, right);
    contact(&mut runtime, 23, PointerPhase::Up, right);
    assert_eq!(*events.borrow(), ["left"]);
    assert_eq!(cancels.get(), 1);
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    assert!(
        runtime
            .tree()
            .element_with_key(&"app second".into())
            .is_some()
    );
}
