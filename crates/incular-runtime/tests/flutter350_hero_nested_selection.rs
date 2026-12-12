//! Real nested Navigator selection for Heroes sharing a tag.

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, EdgeInsets};
use incular_core::{Color, FlutterError, Offset, Size, time::Instant};
use incular_navigation::{HeroController, HeroControllerScope, Navigator, PageRouteBuilder, Route};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    ColoredBox, Curve, Hero, HeroMode, Offstage, Padding, Positioned, SizedBox, Stack, Widget,
    internal::Key,
};

const HOME: Color = Color::rgba(58, 124, 214, 255);
const TOP: Color = Color::rgba(208, 76, 51, 255);
const BOTTOM: Color = Color::rgba(172, 99, 44, 255);
const OTHER: Color = Color::rgba(170, 38, 176, 255);
const FLIGHT: Color = Color::rgba(51, 143, 79, 255);
const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn paints(list: &DisplayList, expected: Color) -> bool {
    list.expanded()
        .commands()
        .iter()
        .any(|command| match command {
            PaintCommand::Rect { color, .. } => *color == expected,
            PaintCommand::RRect {
                brush: Brush::Solid(color),
                ..
            } => *color == expected,
            _ => false,
        })
}

fn hero(name: &'static str, color: Color, x: f32, size: f32) -> Widget {
    let child = Widget::from(ColoredBox::new(color, SizedBox::square(size))).with_key(name);
    let hero = Hero::new("shared", child)
        .curve(Curve::Linear)
        .flight_shuttle_builder(|_, _| {
            Widget::from(ColoredBox::new(FLIGHT, SizedBox::expand())).with_key("outer shuttle")
        });
    Stack::new([Widget::from(Positioned::new(hero).left(x).top(25.))]).into()
}

struct Hosted {
    nav: Navigator,
    outlet: Rc<RefCell<RouteOutlet>>,
}

impl Hosted {
    fn new(runtime: &Runtime) -> Self {
        let nav = Navigator::new();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &nav,
            &runtime.spawner().scope(),
        )));
        Self { nav, outlet }
    }

    fn nested(&self) -> Widget {
        RouteOutlet::nested_widget(&self.outlet)
    }
}

struct Scene {
    runtime: Runtime,
    outer: Hosted,
    clock: Instant,
}

impl Scene {
    fn new() -> Self {
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outer = Hosted::new(&runtime);
        let scoped =
            HeroControllerScope::new(HeroController::new(), outer.outlet.borrow().widget());
        runtime
            .schedule_update(
                runtime.tree().root().unwrap(),
                Stack::new([Widget::from(scoped)]).into(),
            )
            .unwrap();
        let clock = Instant::now();
        runtime
            .run_frame_at(Constraints::tight(VIEW), clock)
            .unwrap();
        RouteOutlet::attach(&outer.outlet, &mut runtime).unwrap();
        Self {
            runtime,
            outer,
            clock,
        }
    }

    fn nested(&mut self) -> Hosted {
        let hosted = Hosted::new(&self.runtime);
        RouteOutlet::attach_nested(&self.outer.outlet, &hosted.outlet).unwrap();
        hosted
    }

    fn frame(&mut self, millis: u64) -> DisplayList {
        let result = RouteOutlet::present_frame_at(
            &self.outer.outlet,
            &mut self.runtime,
            Constraints::tight(VIEW),
            self.clock + Duration::from_millis(millis),
        )
        .unwrap()
        .0;
        self.runtime.tree().verify_invariants().unwrap();
        result
    }

    fn has(&self, key: &str) -> bool {
        self.runtime
            .tree()
            .element_with_key(&Key::from(key))
            .is_some()
    }

    fn shuttle(&self) -> (Offset, Size) {
        let tree = self.runtime.tree();
        let id = tree
            .element_with_key(&Key::from("outer shuttle"))
            .expect("the outer overlay mounted its shuttle");
        let (transform, size) = tree.element_geometry(id).unwrap();
        (transform.transform_point(Offset::ZERO), size)
    }
}

fn reports(run: impl FnOnce()) {
    let diagnostics = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let diagnostics = diagnostics.clone();
            move |details| {
                diagnostics
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        run,
    );
    assert!(
        diagnostics.borrow().is_empty(),
        "{:?}",
        diagnostics.borrow()
    );
}

/// heroes_test.dart:2483
#[test]
fn an_outer_push_ignores_the_inactive_duplicate_on_one_nested_stack() {
    reports(|| {
        let mut scene = Scene::new();
        let inner = scene.nested();
        inner.nav.push(Route::new(
            "bottom",
            hero("bottom endpoint", BOTTOM, 8., 500.),
        ));
        scene
            .outer
            .nav
            .push(Route::new("nested home", inner.nested()));
        assert!(paints(&scene.frame(0), BOTTOM));
        inner
            .nav
            .push(PageRouteBuilder::new("top", hero("top endpoint", TOP, 90., 100.)).build());
        scene.frame(10);
        let inner_settled = scene.frame(330);
        assert!(paints(&inner_settled, TOP) && !paints(&inner_settled, BOTTOM));
        assert!(scene.has("top endpoint") && scene.has("bottom endpoint"));
        assert!(!scene.has("outer shuttle"));

        scene.outer.nav.push(
            PageRouteBuilder::new("no hero", ColoredBox::new(OTHER, SizedBox::expand())).build(),
        );
        scene.frame(340);
        scene.frame(360);
        let covering = scene.frame(660);
        assert!(paints(&covering, OTHER) && !paints(&covering, TOP) && !paints(&covering, BOTTOM));
        assert!(scene.has("top endpoint") && scene.has("bottom endpoint"));

        scene.outer.nav.pop().unwrap();
        scene.frame(680);
        let revealed = scene.frame(1000);
        assert!(paints(&revealed, TOP) && !paints(&revealed, BOTTOM) && !paints(&revealed, OTHER));
        assert!(scene.has("bottom endpoint"));
    });
}

/// A genuinely nested variant of heroes_test.dart:2559, exercising a nested
/// Navigator even when it uses a different HeroController.
#[test]
fn a_root_hero_can_fly_to_the_current_page_in_an_explicit_nested_scope() {
    reports(|| {
        let mut scene = Scene::new();
        scene
            .outer
            .nav
            .push(Route::new("home", hero("root endpoint", HOME, 15., 200.)));
        assert!(paints(&scene.frame(0), HOME));

        let inner = scene.nested();
        inner.nav.push(Route::new(
            "bottom",
            hero("inactive nested", BOTTOM, 10., 500.),
        ));
        inner
            .nav
            .push(Route::new("top", hero("active nested", TOP, 120., 100.)));
        let child = Padding::new(
            EdgeInsets {
                left: 80.,
                ..EdgeInsets::ZERO
            },
            HeroControllerScope::new(HeroController::new(), inner.nested()),
        );
        scene
            .outer
            .nav
            .push(PageRouteBuilder::new("nested branch", child).build());
        let preparing = scene.frame(10);
        assert!(paints(&preparing, HOME) && !paints(&preparing, TOP));
        assert!(scene.has("active nested"));
        assert!(paints(&scene.frame(10), FLIGHT));
        assert_eq!(
            scene.shuttle(),
            (Offset::new(15., 25.), Size::new(200., 200.))
        );
        assert!(paints(&scene.frame(160), FLIGHT));
        assert_eq!(
            scene.shuttle(),
            (Offset::new(107.5, 25.), Size::new(150., 150.))
        );
        let settled = scene.frame(330);
        assert!(paints(&settled, TOP) && !paints(&settled, BOTTOM) && !paints(&settled, FLIGHT));
        assert!(!scene.has("outer shuttle"));
    });
}

/// heroes_test.dart:2656, isolating the active and inactive nested branches
/// without reconstructing the Cupertino tab design.
#[test]
fn an_inactive_same_tag_nested_branch_never_contends_for_the_outer_shuttle() {
    reports(|| {
        let mut scene = Scene::new();
        let first = scene.nested();
        let active = scene.nested();
        first.nav.push(Route::new(
            "first",
            hero("first endpoint", BOTTOM, 5., 420.),
        ));
        active.nav.push(Route::new(
            "active",
            hero("active endpoint", TOP, 80., 100.),
        ));
        let inactive = HeroMode::new(false, Offstage::new(first.nested()));
        let siblings = Stack::new([Widget::from(inactive), active.nested()]);
        scene.outer.nav.push(Route::new("tabs", siblings));
        let initial = scene.frame(0);
        assert!(paints(&initial, TOP) && !paints(&initial, BOTTOM));
        assert!(scene.has("first endpoint"));

        scene.outer.nav.push(
            PageRouteBuilder::new(
                "outer destination",
                hero("outer endpoint", HOME, 200., 200.),
            )
            .build(),
        );
        scene.frame(10);
        let flight = scene.frame(160);
        assert!(paints(&flight, FLIGHT));
        assert_eq!(
            scene.shuttle(),
            (Offset::new(140., 25.), Size::new(150., 150.))
        );
        let settled = scene.frame(330);
        assert!(paints(&settled, HOME) && !paints(&settled, TOP) && !paints(&settled, BOTTOM));

        scene.outer.nav.pop().unwrap();
        scene.frame(350);
        let revealed = scene.frame(670);
        assert!(paints(&revealed, TOP) && !paints(&revealed, BOTTOM));
        assert!(scene.has("first endpoint") && scene.has("active endpoint"));
    });
}
