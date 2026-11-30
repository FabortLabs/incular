//! Real mounted Hero visibility on the preparation, flight, and settled frames.

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size, time::Instant};
use incular_navigation::{HeroController, HeroControllerScope, Navigator, PageRouteBuilder, Route};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    ColoredBox, GestureDetector, Hero, HitTestBehavior, Positioned, SizedBox, Stack, Widget,
    internal::Key,
};

const BLUE: Color = Color::rgba(0x21, 0x96, 0xf3, 0xff);
const ORANGE: Color = Color::rgba(0xff, 0x57, 0x22, 0xff);
const PURPLE: Color = Color::rgba(0x80, 0x20, 0xd0, 0xff);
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

fn route_page(
    name: &'static str,
    color: Color,
    x: f32,
    nav: &Navigator,
    next: Option<(&'static str, Color, f32)>,
) -> Widget {
    let endpoint = Widget::from(ColoredBox::new(color, SizedBox::square(40.))).with_key(name);
    let hero = Hero::new("shared", endpoint).flight_shuttle_builder(|_, _| {
        Widget::from(ColoredBox::new(SHUTTLE, SizedBox::expand())).with_key("flight")
    });
    let mut children = vec![Widget::from(Positioned::new(hero).left(x).top(20.))];
    if let Some((next, next_color, next_x)) = next {
        let nav = nav.clone();
        // On the second page the same input position opens the third.
        let button = GestureDetector::new(SizedBox::square(40.))
            .behavior(HitTestBehavior::Opaque)
            .on_tap(move || {
                let after = (next == "second").then_some(("third", PURPLE, 170.));
                let child = route_page(next, next_color, next_x, &nav, after);
                // No explicit fade: the initial hidden frame must come
                // from the Hero preparation, not the route's transition style.
                nav.push(PageRouteBuilder::new(next, child).build());
            });
        children.push(Positioned::new(button).left(300.).top(20.).into());
    }
    Stack::new(children).into()
}

struct Scene {
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    nav: Navigator,
    clock: Instant,
}

impl Scene {
    fn new() -> Self {
        let nav = Navigator::new();
        let controller = HeroController::new();
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &nav,
            &runtime.spawner().scope(),
        )));
        let root = runtime.tree().root().unwrap();
        nav.push(Route::new(
            "first",
            route_page("first", BLUE, 10., &nav, Some(("second", ORANGE, 100.))),
        ));
        runtime
            .schedule_update(
                root,
                Stack::new([Widget::from(HeroControllerScope::new(
                    controller,
                    outlet.borrow().widget(),
                ))])
                .into(),
            )
            .unwrap();
        let clock = Instant::now();
        runtime
            .run_frame_at(Constraints::tight(VIEW), clock)
            .unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        Self {
            runtime,
            outlet,
            nav,
            clock,
        }
    }

    fn frame(&mut self, millis: u64) -> DisplayList {
        let list = RouteOutlet::present_frame_at(
            &self.outlet,
            &mut self.runtime,
            Constraints::tight(VIEW),
            self.clock + Duration::from_millis(millis),
        )
        .unwrap()
        .0;
        self.runtime.tree().verify_invariants().unwrap();
        list
    }

    fn tap_next(&mut self) {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = self.runtime.handle_input(InputEvent::Pointer {
                phase,
                position: Offset::new(310., 30.),
            });
        }
    }

    fn has(&self, name: &str) -> bool {
        self.runtime
            .tree()
            .element_with_key(&Key::from(name))
            .is_some()
    }

    fn laid_out(&self, name: &str) -> Size {
        let tree = self.runtime.tree();
        tree.element_geometry(tree.element_with_key(&Key::from(name)).unwrap())
            .unwrap()
            .1
    }
}

/// heroes_test.dart:396
#[test]
fn consecutive_pushes_measure_invisibly_then_paint_only_the_shuttle_until_settled() {
    let mut scene = Scene::new();
    assert!(paints(&scene.frame(0), BLUE));
    assert!(scene.has("first") && !scene.has("second"));
    for (start, source, destination, source_color, destination_color) in [
        (1, "first", "second", BLUE, ORANGE),
        (350, "second", "third", ORANGE, PURPLE),
    ] {
        scene.tap_next();
        assert_eq!(scene.nav.current().unwrap().name, destination);
        let preparing = scene.frame(start);
        assert!(
            scene.has(source),
            "the source is still mounted on preparation"
        );
        assert_eq!(scene.laid_out(destination), Size::new(40., 40.));
        assert!(paints(&preparing, source_color));
        assert!(
            !paints(&preparing, destination_color),
            "the destination must not paint on the measurement frame"
        );
        assert!(!paints(&preparing, SHUTTLE));
        for time in [start + 16, start + 32] {
            let flight = scene.frame(time);
            assert!(scene.has("flight") && paints(&flight, SHUTTLE));
            assert!(!paints(&flight, source_color) && !paints(&flight, destination_color));
        }
        let settled = scene.frame(start + 320);
        assert!(!scene.has("flight"));
        assert!(!paints(&settled, SHUTTLE) && !paints(&settled, source_color));
        assert!(scene.has(destination) && paints(&settled, destination_color));
    }
}

/// heroes_test.dart:675
#[test]
fn the_original_hero_stays_mounted_but_does_not_paint_after_the_push() {
    let mut scene = Scene::new();
    assert!(paints(&scene.frame(0), BLUE));
    scene.tap_next();
    scene.frame(1);
    assert!(paints(&scene.frame(17), SHUTTLE));
    let settled = scene.frame(330);
    assert!(scene.has("first") && scene.has("second"));
    assert!(!scene.has("flight") && !paints(&settled, BLUE));
    assert!(paints(&settled, ORANGE));
}
