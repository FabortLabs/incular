//! Movement and abort of real mounted Hero endpoints under scrolling.

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Size, time::Instant};
use incular_navigation::{HeroController, HeroControllerScope, Navigator, PageRouteBuilder, Route};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    Align, Alignment, ColoredBox, Curve, Directionality, Hero, KeepAlive, ListView, Positioned,
    ScrollController, SizedBox, Stack, Widget, internal::Key,
};

const FIRST: Color = Color::rgba(30, 145, 211, 255);
const SECOND: Color = Color::rgba(217, 104, 22, 255);
const AB: Color = Color::rgba(44, 151, 82, 255);
const BC: Color = Color::rgba(172, 54, 185, 255);
const VIEW: Size = Size {
    width: 400.,
    height: 600.,
};

fn fills(command: &PaintCommand, color: Color) -> bool {
    match command {
        PaintCommand::Rect { color: actual, .. } => *actual == color,
        PaintCommand::RRect {
            brush: Brush::Solid(actual),
            ..
        } => *actual == color,
        _ => false,
    }
}

fn alpha_of(list: &DisplayList, color: Color) -> Option<f32> {
    let mut alphas = Vec::new();
    for command in list.expanded().commands() {
        match command {
            PaintCommand::PushOpacity { alpha, .. } => alphas.push(*alpha),
            PaintCommand::PopOpacity => {
                alphas.pop();
            }
            entry if fills(entry, color) => return Some(alphas.iter().copied().product()),
            _ => {}
        }
    }
    None
}

fn hero(tag: &'static str, name: &'static str, color: Color, size: f32) -> Hero {
    let identity = Key::String(format!("{name} endpoint"));
    let child = Widget::from(ColoredBox::new(color, SizedBox::square(size))).with_key(identity);
    let flight_color = if tag == "BC" { BC } else { AB };
    Hero::new(tag, child)
        .curve(Curve::Linear)
        .flight_shuttle_builder(move |_, _| {
            Widget::from(ColoredBox::new(flight_color, SizedBox::expand()))
                .with_key(Key::String(format!("{tag} shuttle")))
        })
}

fn placed(children: impl IntoIterator<Item = (Hero, f32)>) -> Widget {
    Stack::new(
        children
            .into_iter()
            .map(|(hero, top)| Widget::from(Positioned::new(hero).left(10.).top(top))),
    )
    .into()
}

fn scroll_target(controller: ScrollController, keep: bool) -> Widget {
    ListView::builder(3, move |index| -> Widget {
        match index {
            0 => SizedBox::new().height(100.).into(),
            1 => {
                let hero = Align::new(Alignment::TOP_LEFT, hero("AB", "arrival", SECOND, 200.));
                let slot =
                    Widget::from(SizedBox::new().height(200.).child(hero)).with_key("arrival slot");
                if keep {
                    KeepAlive::new(true, slot).into()
                } else {
                    slot
                }
            }
            2 => SizedBox::new().height(800.).into(),
            _ => unreachable!(),
        }
    })
    .add_automatic_keep_alives(false)
    .cache_extent(0.)
    .controller(controller)
    .into()
}

struct Scene {
    nav: Navigator,
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    start: Instant,
}

impl Scene {
    fn new() -> Self {
        Self::with_home(placed([(hero("AB", "source", FIRST, 100.), 200.)]))
    }

    fn with_home(home: Widget) -> Self {
        let nav = Navigator::new();
        nav.push(Route::new("home", home));
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &nav,
            &runtime.spawner().scope(),
        )));
        let scope = HeroControllerScope::new(HeroController::new(), outlet.borrow().widget());
        let root = Stack::new([Widget::from(Directionality::new(TextDirection::Ltr, scope))]);
        runtime
            .schedule_update(runtime.tree().root().unwrap(), root.into())
            .unwrap();
        let start = Instant::now();
        runtime
            .run_frame_at(Constraints::tight(VIEW), start)
            .unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        Self {
            nav,
            runtime,
            outlet,
            start,
        }
    }

    fn frame(&mut self, time: u64) -> DisplayList {
        let frame = RouteOutlet::present_frame_at(
            &self.outlet,
            &mut self.runtime,
            Constraints::tight(VIEW),
            self.start + Duration::from_millis(time),
        )
        .unwrap()
        .0;
        self.runtime.tree().verify_invariants().unwrap();
        frame
    }

    fn has(&self, key: &str) -> bool {
        self.runtime
            .tree()
            .element_with_key(&Key::from(key))
            .is_some()
    }

    fn y(&self, key: &str) -> f32 {
        let tree = self.runtime.tree();
        let element = tree
            .element_with_key(&Key::from(key))
            .unwrap_or_else(|| panic!("missing {key}"));
        tree.element_geometry(element)
            .unwrap()
            .0
            .transform_point(Offset::ZERO)
            .y
    }

    fn push_scroll(&mut self, keep: bool) -> ScrollController {
        assert_eq!(alpha_of(&self.frame(0), FIRST), Some(1.));
        let controller = ScrollController::new();
        self.nav
            .push(PageRouteBuilder::new("scroll", scroll_target(controller.clone(), keep)).build());
        self.frame(10);
        assert_eq!(alpha_of(&self.frame(10), AB), Some(1.));
        assert!((self.y("AB shuttle") - 200.).abs() < 0.001);
        self.frame(110);
        assert!((self.y("AB shuttle") - 166.66667).abs() < 0.02);
        controller
    }
}

/// heroes_test.dart:1349
#[test]
fn the_shuttle_retargets_to_the_destination_after_real_scroll_layout() {
    let mut scene = Scene::new();
    let controller = scene.push_scroll(false);
    assert!(controller.jump_to(25.));
    scene.frame(110);
    let flying = scene.frame(120);
    assert_eq!(alpha_of(&flying, AB), Some(1.));
    assert!((scene.y("AB shuttle") - 154.16667).abs() < 0.02);
    let settled = scene.frame(330);
    assert_eq!(alpha_of(&settled, SECOND), Some(1.));
    assert_eq!(scene.y("arrival endpoint"), 75.);
    assert!(!scene.has("AB shuttle"));
}

/// heroes_test.dart:1453
#[test]
fn evicting_the_scroll_destination_fades_the_flight_along_its_last_path() {
    let mut scene = Scene::new();
    let controller = scene.push_scroll(false);
    assert!(controller.jump_to(400.));
    scene.frame(110);
    let departing = scene.frame(120);
    assert!(
        !scene.has("arrival slot"),
        "zero cache evicts the out-of-view row"
    );
    assert!(alpha_of(&departing, AB).is_some());
    assert!((scene.y("AB shuttle") - 163.33333).abs() < 0.02);
    let fading = scene.frame(205);
    let alpha = alpha_of(&fading, AB).expect("the shuttle fades rather than vanishing immediately");
    assert!(alpha > 0. && alpha < 1.);
    let settled = scene.frame(330);
    assert_eq!(alpha_of(&settled, AB), None);
    assert!(!scene.has("AB shuttle") && !scene.has("arrival slot"));
}

/// heroes_test.dart:1544
#[test]
fn an_unmatched_aborted_flight_fades_while_the_next_tag_keeps_flying() {
    let mut scene = Scene::new();
    scene.frame(0);
    scene.nav.push(
        PageRouteBuilder::new(
            "middle",
            placed([
                (hero("AB", "middle AB", SECOND, 200.), 100.),
                (hero("BC", "middle BC", FIRST, 150.), 350.),
            ]),
        )
        .build(),
    );
    scene.frame(10);
    assert_eq!(alpha_of(&scene.frame(10), AB), Some(1.));
    scene.frame(210);
    assert!(scene.y("AB shuttle") > 100.);
    scene.nav.push(
        PageRouteBuilder::new("last", placed([(hero("BC", "last BC", SECOND, 150.), 0.)])).build(),
    );
    scene.frame(210);
    scene.frame(210);
    let overlapping = scene.frame(260);
    let alpha_ab = alpha_of(&overlapping, AB).expect("the aborted flight is still painting");
    assert!(alpha_ab > 0. && alpha_ab < 1.);
    assert_eq!(alpha_of(&overlapping, BC), Some(1.));
    let after_old = scene.frame(311);
    assert_eq!(alpha_of(&after_old, AB), None);
    assert_eq!(alpha_of(&after_old, BC), Some(1.));
    let settled = scene.frame(530);
    assert_eq!(alpha_of(&settled, BC), None);
    assert_eq!(alpha_of(&settled, SECOND), Some(1.));
    assert_eq!(scene.y("last BC endpoint"), 0.);
}

/// heroes_test.dart:3649
#[test]
fn a_kept_alive_offscreen_source_does_not_start_a_new_flight() {
    let controller = ScrollController::new();
    let mut scene = Scene::with_home(scroll_target(controller.clone(), true));
    assert_eq!(alpha_of(&scene.frame(0), SECOND), Some(1.));
    assert!(controller.jump_to(400.));
    let offscreen = scene.frame(15);
    assert_eq!(alpha_of(&offscreen, SECOND), None);
    assert!(
        scene.has("arrival slot"),
        "the out-of-view child is genuinely retained"
    );

    scene.nav.push(
        PageRouteBuilder::new(
            "new top",
            placed([(hero("AB", "new top", FIRST, 100.), 200.)]),
        )
        .build(),
    );
    scene.frame(30);
    let started = scene.frame(60);
    assert!(alpha_of(&started, AB).is_none() && !scene.has("AB shuttle"));
    assert_eq!(alpha_of(&scene.frame(350), FIRST), Some(1.));
}

/// heroes_test.dart:3698
#[test]
fn a_kept_alive_landing_box_becoming_unpaintable_fades_the_existing_return() {
    let controller = ScrollController::new();
    let mut scene = Scene::with_home(scroll_target(controller.clone(), true));
    assert_eq!(alpha_of(&scene.frame(0), SECOND), Some(1.));
    scene.nav.push(
        PageRouteBuilder::new(
            "new top",
            placed([(hero("AB", "new top", FIRST, 100.), 200.)]),
        )
        .build(),
    );
    scene.frame(10);
    assert_eq!(alpha_of(&scene.frame(330), FIRST), Some(1.));

    scene.nav.pop().unwrap();
    scene.frame(350);
    assert_eq!(alpha_of(&scene.frame(350), AB), Some(1.));
    assert!(controller.jump_to(400.));
    scene.frame(350);
    scene.frame(360);
    let fading = scene.frame(460);
    assert!(scene.has("arrival slot"), "the child never unmounted");
    let alpha = alpha_of(&fading, AB).expect("shuttle is still present");
    assert!(alpha > 0. && alpha < 1., "actual opacity: {alpha}");
    let settled = scene.frame(680);
    assert_eq!(alpha_of(&settled, SECOND), None);
    assert_eq!(alpha_of(&settled, AB), None);
    assert!(!scene.has("AB shuttle"));
}

/// heroes_test.dart:3770
#[test]
fn redirecting_a_flight_to_a_kept_alive_offscreen_destination_does_not_leak_it() {
    let controller = ScrollController::new();
    let mut scene = Scene::with_home(scroll_target(controller.clone(), true));
    scene.frame(0);
    assert!(controller.jump_to(400.));
    scene.frame(15);
    assert!(scene.has("arrival slot"));
    for (name, color, launch, settle) in [("middle", FIRST, 30, 350), ("last", BC, 370, 700)] {
        scene.nav.push(
            PageRouteBuilder::new(name, placed([(hero("AB", name, color, 100.), 200.)])).build(),
        );
        scene.frame(launch);
        assert_eq!(alpha_of(&scene.frame(settle), color), Some(1.));
    }
    scene.nav.pop().unwrap();
    scene.frame(720);
    assert_eq!(alpha_of(&scene.frame(730), AB), Some(1.));
    scene.nav.pop().unwrap();
    scene.frame(730);
    let continuing = scene.frame(740);
    assert!(alpha_of(&continuing, AB).is_some());
    let settled = scene.frame(1060);
    assert_eq!(scene.nav.current().unwrap().name, "home");
    assert!(scene.has("arrival slot"));
    assert_eq!(alpha_of(&settled, SECOND), None);
    assert_eq!(alpha_of(&settled, AB), None);
    assert!(!scene.has("AB shuttle"));
}
