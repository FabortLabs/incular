//! Input delivered after a Navigator push but before the next build.

use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size,
};
use incular_navigation::{Navigator, Route};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    Align, Alignment, Directionality, GestureDetector, HitTestBehavior, Row, SizedBox,
    TapRegionSurface, TextDirection, Widget,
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
}

impl Scene {
    fn mount() -> Self {
        let navigator = Navigator::new();
        let log = Rc::new(RefCell::new(Vec::new()));
        let opening = {
            let (navigator, log) = (navigator.clone(), log.clone());
            move || {
                log.borrow_mut().push("left");
                navigator.push(Route::new(
                    "/second",
                    Widget::from(SizedBox::expand()).with_key("second route"),
                ));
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
                        target("right", Box::new(right)),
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
                move || {
                    TapRegionSurface::new(SizedBox::from_size(VIEW).child(outlet.borrow().widget()))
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

/// navigator_test.dart:544
#[test]
#[ignore = "known gap: the old route still accepts pointer input until the next build"]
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
#[ignore = "known gap: the old route still accepts pointer input until the next build"]
fn a_push_cancels_a_pending_gesture_on_the_departing_route() {
    let mut scene = Scene::mount();
    let (left, right) = (scene.point("left"), scene.point("right"));
    scene.contact(23, PointerPhase::Down, right);
    assert!(scene.log.borrow().is_empty());
    scene.tap(1, left);
    assert_eq!(*scene.log.borrow(), ["left"]);
    scene.assert_push_is_not_built();
    scene.contact(23, PointerPhase::Up, right);
    assert_eq!(*scene.log.borrow(), ["left"]);
    scene.present();
}
