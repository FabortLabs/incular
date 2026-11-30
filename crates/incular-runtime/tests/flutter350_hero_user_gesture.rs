//! Core widget Hero behavior during the Navigator's real back gesture lifecycle.

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{Color, Offset, Size, time::Instant};
use incular_navigation::{HeroController, HeroControllerScope, Navigator, PageRouteBuilder, Route};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    ColoredBox, Curve, Hero, Positioned, SizedBox, Stack, Widget, internal::Key,
};

const SOURCE: Color = Color::rgba(0x21, 0x96, 0xf3, 0xff);
const TOP: Color = Color::rgba(0xff, 0x57, 0x22, 0xff);
const SHUTTLE: Color = Color::rgba(0, 0x80, 0, 0xff);
const VIEW: Size = Size {
    width: 400.,
    height: 300.,
};

fn paints(list: &DisplayList, expected: Color) -> bool {
    list.commands().iter().any(|command| match command {
        PaintCommand::Rect { color, .. } => *color == expected,
        PaintCommand::RRect {
            brush: Brush::Solid(color),
            ..
        } => *color == expected,
        _ => false,
    })
}

fn endpoint(is_top: bool, opt_in: bool) -> Widget {
    let (name, size, x, color) = if is_top {
        ("top hero", 180., 130., TOP)
    } else {
        ("home hero", 100., 10., SOURCE)
    };
    let child = Widget::from(ColoredBox::new(color, SizedBox::square(size))).with_key(name);
    let hero = Hero::new("shared", child)
        .curve(Curve::Linear)
        .transition_on_user_gestures(opt_in)
        .flight_shuttle_builder(|_, _| {
            Widget::from(ColoredBox::new(SHUTTLE, SizedBox::expand())).with_key("gesture shuttle")
        });
    Stack::new([Widget::from(Positioned::new(hero).left(x).top(20.))]).into()
}

struct Scene {
    nav: Navigator,
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    time: Instant,
}

impl Scene {
    fn new(home_opt_in: bool, top_opt_in: bool) -> Self {
        let nav = Navigator::new();
        nav.push(Route::new("home", endpoint(false, home_opt_in)));
        let controller = HeroController::new();
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &nav,
            &runtime.spawner().scope(),
        )));
        runtime
            .schedule_update(
                runtime.tree().root().unwrap(),
                Stack::new([Widget::from(HeroControllerScope::new(
                    controller,
                    outlet.borrow().widget(),
                ))])
                .into(),
            )
            .unwrap();
        let time = Instant::now();
        runtime
            .run_frame_at(Constraints::tight(VIEW), time)
            .unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();

        let mut scene = Self {
            nav,
            runtime,
            outlet,
            time,
        };
        assert!(paints(&scene.frame(0), SOURCE));
        scene
            .nav
            .push(PageRouteBuilder::new("top", endpoint(true, top_opt_in)).build());
        scene.frame(1);
        assert!(
            paints(&scene.frame(17), SHUTTLE),
            "ordinary pushes still fly without an opt-in"
        );
        assert!(paints(&scene.frame(331), TOP));
        assert!(!scene.has_shuttle());
        scene
    }

    fn frame(&mut self, ms: u64) -> DisplayList {
        let list = RouteOutlet::present_frame_at(
            &self.outlet,
            &mut self.runtime,
            Constraints::tight(VIEW),
            self.time + Duration::from_millis(ms),
        )
        .unwrap()
        .0;
        self.runtime.tree().verify_invariants().unwrap();
        list
    }

    fn has_shuttle(&self) -> bool {
        self.runtime
            .tree()
            .element_with_key(&Key::from("gesture shuttle"))
            .is_some()
    }

    fn shuttle_x(&self) -> f32 {
        let tree = self.runtime.tree();
        let element = tree
            .element_with_key(&Key::from("gesture shuttle"))
            .expect("gesture flight mounted in the overlay");
        tree.element_geometry(element)
            .unwrap()
            .0
            .transform_point(Offset::ZERO)
            .x
    }
}

/// heroes_test.dart:2341
#[test]
fn the_default_and_one_sided_optional_heroes_stay_in_their_routes() {
    for (home, top) in [(false, false), (true, false), (false, true)] {
        let mut scene = Scene::new(home, top);
        assert!(scene.nav.handle_start_back_gesture(1.));
        scene.nav.handle_update_back_gesture_progress(0.62);
        let partial = scene.frame(350);
        assert!(paints(&partial, SOURCE) && paints(&partial, TOP));
        assert!(!scene.has_shuttle());
        scene.nav.handle_commit_back_gesture();
        let finishing = scene.frame(370);
        assert!(paints(&finishing, SOURCE) && paints(&finishing, TOP));
        assert!(!scene.has_shuttle() && !paints(&finishing, SHUTTLE));
        let settled = scene.frame(680);
        assert_eq!(scene.nav.current().unwrap().name, "home");
        assert!(paints(&settled, SOURCE) && !paints(&settled, TOP));
    }
}

/// heroes_test.dart:2385
#[test]
fn both_opted_in_heroes_fly_on_the_first_gesture_frame_and_track_the_finger() {
    let mut scene = Scene::new(true, true);
    assert!(scene.nav.handle_start_back_gesture(1.));
    scene.nav.handle_update_back_gesture_progress(0.75);
    let first = scene.frame(350);
    assert!(paints(&first, SHUTTLE));
    assert!(!paints(&first, SOURCE) && !paints(&first, TOP));
    assert!((scene.shuttle_x() - 100.).abs() < 0.02);

    scene.nav.handle_update_back_gesture_progress(0.25);
    let following = scene.frame(370);
    assert!(paints(&following, SHUTTLE));
    assert!((scene.shuttle_x() - 40.).abs() < 0.02);
    scene.nav.handle_commit_back_gesture();
    let finishing = scene.frame(390);
    assert!(paints(&finishing, SHUTTLE));
    let settled = scene.frame(700);
    assert!(paints(&settled, SOURCE));
    assert!(!scene.has_shuttle());
}

/// heroes_test.dart:3283 (unpanned and partially moved cancellation).
#[test]
fn canceling_two_unmoved_gestures_cleans_up_and_leaves_the_top_hero() {
    let mut scene = Scene::new(true, true);
    for moment in [350, 850] {
        assert!(scene.nav.handle_start_back_gesture(1.));
        scene.nav.handle_cancel_back_gesture();
        let restored = scene.frame(moment);
        assert_eq!(scene.nav.current().unwrap().name, "top");
        assert!(paints(&restored, TOP));
        assert!(!scene.has_shuttle() && !paints(&restored, SHUTTLE));
    }

    assert!(scene.nav.handle_start_back_gesture(1.));
    scene.nav.handle_update_back_gesture_progress(0.55);
    assert!(paints(&scene.frame(880), SHUTTLE));
    scene.nav.handle_cancel_back_gesture();
    scene.frame(901);
    let restored = scene.frame(1250);
    assert!(paints(&restored, TOP) && !paints(&restored, SOURCE));
    assert!(!scene.has_shuttle());
}
