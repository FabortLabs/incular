//! Flutter's `Hero` flights (`widgets/heroes.dart`) between the pages of a
//! navigator. Expected rectangles are worked out from Flutter's maths: the
//! flight follows the route animation through `Curves.fastOutSlowIn`
//! (`Cubic(0.4, 0, 0.2, 1)`, 0.025724 at 0.1 and 0.775580 at 0.5) and a
//! linear `RectTween` unless a `createRectTween` is given.

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular::prelude::{
    Color, ColoredBox, Directionality, Hero, HeroController, HeroFlightDirection, HeroMode,
    HeroRectTween, Navigator, Offset, Positioned, Rect, Route, Size, SizedBox, Stack,
    TextDirection, Widget,
};
use incular_config::Constraints;
use incular_core::{Transform, time::Instant};
use incular_navigation::{HeroControllerScope, PageRouteBuilder};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::{RouteOutlet, Runtime};

const WIDTH: f32 = 200.;
const HEIGHT: f32 = 300.;
const FROM: Color = Color::rgba(255, 0, 0, 255);
const TO: Color = Color::rgba(0, 0, 255, 255);
const SHUTTLE: Color = Color::rgba(0, 255, 0, 255);
const DURATION: Duration = Duration::from_millis(300);
/// `Curves.fastOutSlowIn` at 0.1 and 0.5.
const CURVE_AT_TENTH: f32 = 0.025_724;
const CURVE_AT_HALF: f32 = 0.775_580;

fn painted(list: &DisplayList, color: Color) -> Vec<Rect> {
    // Published frames keep content behind picture references and
    // translation slots; expand them so only transforms remain.
    let list = list.expanded();
    let mut transforms = vec![Transform::IDENTITY];
    let mut rects = Vec::new();
    for command in list.commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                let current = *transforms.last().unwrap();
                transforms.push(current.then(*transform));
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            PaintCommand::Rect { rect, color: c } if *c == color => {
                rects.push(transforms.last().unwrap().transform_rect_bbox(*rect));
            }
            PaintCommand::RRect {
                rrect,
                brush: Brush::Solid(c),
            } if *c == color => {
                rects.push(transforms.last().unwrap().transform_rect_bbox(rrect.rect));
            }
            _ => {}
        }
    }
    rects
}

fn assert_rect(actual: Rect, expected: Rect) {
    let close = |a: f32, b: f32| (a - b).abs() < 0.1;
    assert!(
        close(actual.origin.x, expected.origin.x)
            && close(actual.origin.y, expected.origin.y)
            && close(actual.size.width, expected.size.width)
            && close(actual.size.height, expected.size.height),
        "expected {expected:?}, got {actual:?}"
    );
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

/// A page with `hero` at `at`.
fn page(at: Rect, hero: Widget) -> Widget {
    SizedBox::from_dimensions(
        Some(WIDTH),
        Some(HEIGHT),
        Some(Stack::new([Widget::from(
            Positioned::new(hero)
                .left(at.origin.x)
                .top(at.origin.y)
                .width(at.size.width)
                .height(at.size.height),
        )])),
    )
    .into()
}

/// A box filling its hero.
fn fill(color: Color) -> Widget {
    ColoredBox::new(color, SizedBox::expand()).into()
}

fn hero_box(tag: &str, color: Color) -> Hero {
    Hero::new(tag, fill(color))
}

/// A frame-driven app: the navigator's routes presented by a
/// [`RouteOutlet`] under the controller's scope, as an application mounts
/// them. Each pushed page animates linearly over [`DURATION`] from the
/// first frame after the push.
struct Harness {
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    navigator: Navigator,
    clock: Instant,
}

impl Harness {
    fn new(navigator: Navigator, controller: &HeroController) -> Self {
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &navigator,
            &runtime.spawner().scope(),
        )));
        let root = runtime.tree().root().unwrap();
        let app = Directionality::new(
            TextDirection::Ltr,
            HeroControllerScope::new(controller.clone(), outlet.borrow().widget()),
        );
        runtime
            .schedule_update(root, Stack::new([Widget::from(app)]).into())
            .unwrap();
        let clock = Instant::now();
        runtime.run_frame_at(bounds(), clock).unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        let mut harness = Self {
            runtime,
            outlet,
            navigator,
            clock,
        };
        harness.frame_at(clock);
        harness
    }

    fn frame_at(&mut self, at: Instant) -> DisplayList {
        self.clock = at;
        RouteOutlet::present_frame_at(&self.outlet, &mut self.runtime, bounds(), at)
            .unwrap()
            .0
    }

    /// A frame 16ms after the last one.
    fn frame(&mut self) -> DisplayList {
        self.frame_at(self.clock + Duration::from_millis(16))
    }
}

fn bounds() -> Constraints {
    Constraints::tight(Size::new(WIDTH, HEIGHT))
}

/// Pushes an animated page and presents the frame that starts its
/// animation, as Flutter's offstage first frame does. Returns that time.
fn push(harness: &mut Harness, child: Widget) -> Instant {
    harness.navigator.push(
        PageRouteBuilder::new("next", child)
            .transition_duration(DURATION)
            .build(),
    );
    let start = harness.clock + Duration::from_millis(16);
    harness.frame_at(start);
    start
}

#[test]
fn a_hero_flies_along_the_curved_route_animation_to_its_new_place() {
    let navigator = Navigator::new();
    let from = rect(10., 20., 40., 40.);
    let to = rect(100., 150., 80., 60.);
    navigator.push(Route::new(
        "home",
        page(from, hero_box("photo", FROM).into()),
    ));
    let controller = HeroController::new();
    let mut harness = Harness::new(navigator, &controller);
    assert_rect(painted(&harness.frame(), FROM)[0], from);

    let start = push(&mut harness, page(to, hero_box("photo", TO).into()));
    let list = harness.frame_at(start + DURATION / 10);
    // The shuttle is the destination's child; both heroes hold their place
    // hidden.
    assert!(painted(&list, FROM).is_empty());
    let shuttles = painted(&list, TO);
    assert_eq!(shuttles.len(), 1);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let at = |t: f32| {
        rect(
            lerp(10., 100., t),
            lerp(20., 150., t),
            lerp(40., 80., t),
            lerp(40., 60., t),
        )
    };
    assert_rect(shuttles[0], at(CURVE_AT_TENTH));

    let list = harness.frame_at(start + DURATION / 2);
    assert_rect(painted(&list, TO)[0], at(CURVE_AT_HALF));

    // The frame after the end (when the route animation completes) the
    // destination hero shows itself; the departing hero
    // keeps its placeholder under the new page.
    let list = harness.frame_at(start + DURATION + Duration::from_millis(16));
    assert_eq!(painted(&list, TO), [to]);
    assert!(painted(&list, FROM).is_empty());
    let routes = harness.navigator.routes();
    let tag = "photo".into();
    assert!(routes[0].heroes().is_in_flight(&tag));
    assert!(!routes[1].heroes().is_in_flight(&tag));
}

#[test]
fn the_destination_hero_create_rect_tween_wins_over_the_controller() {
    // The controller's tween would stay at the start; the destination's
    // jumps to the end.
    let navigator = Navigator::new();
    let from = rect(0., 0., 20., 20.);
    let to = rect(120., 200., 60., 40.);
    navigator.push(Route::new(
        "home",
        page(from, hero_box("card", FROM).into()),
    ));
    let controller = HeroController::with_create_rect_tween(|begin, end| {
        HeroRectTween::custom(begin, end, |begin, _, _| begin)
    });
    let mut harness = Harness::new(navigator, &controller);
    let hero = hero_box("card", TO)
        .create_rect_tween(|begin, end| HeroRectTween::custom(begin, end, |_, end, _| end));
    let start = push(&mut harness, page(to, hero.into()));
    let list = harness.frame_at(start + DURATION / 2);
    assert_rect(painted(&list, TO)[0], to);
}

#[test]
fn the_controller_create_rect_tween_applies_without_a_hero_tween() {
    let navigator = Navigator::new();
    let from = rect(0., 0., 20., 20.);
    let to = rect(120., 200., 60., 40.);
    navigator.push(Route::new(
        "home",
        page(from, hero_box("card", FROM).into()),
    ));
    // An arc-like tween: the width follows the progress, the origin waits
    // for the end.
    let controller = HeroController::with_create_rect_tween(|begin, end| {
        HeroRectTween::custom(begin, end, |begin, end, t| {
            Rect::from_origin_size(
                begin.origin,
                Size::new(
                    begin.size.width + (end.size.width - begin.size.width) * t,
                    begin.size.height,
                ),
            )
        })
    });
    let mut harness = Harness::new(navigator, &controller);
    let start = push(&mut harness, page(to, hero_box("card", TO).into()));
    let list = harness.frame_at(start + DURATION / 2);
    assert_rect(
        painted(&list, TO)[0],
        rect(0., 0., 20. + 40. * CURVE_AT_HALF, 20.),
    );
}

#[test]
fn the_shuttle_builder_gets_the_flight_and_both_children() {
    let navigator = Navigator::new();
    let from = rect(10., 10., 30., 30.);
    let to = rect(110., 210., 50., 50.);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let departing = hero_box("avatar", FROM).flight_shuttle_builder(|_, _| fill(Color::BLACK));
    navigator.push(Route::new("home", page(from, departing.into())));
    let controller = HeroController::new();
    let mut harness = Harness::new(navigator, &controller);
    // The destination's builder wins over the departing hero's.
    let destination = hero_box("avatar", TO).flight_shuttle_builder({
        let seen = seen.clone();
        move |_, flight| {
            seen.borrow_mut().push((
                flight.direction,
                flight.animation,
                flight.from_child.clone(),
                flight.to_child.clone(),
            ));
            fill(SHUTTLE)
        }
    });
    let start = push(&mut harness, page(to, destination.into()));
    let list = harness.frame_at(start + DURATION / 2);
    assert!(painted(&list, Color::BLACK).is_empty());
    let shuttle = painted(&list, SHUTTLE);
    let lerp = |a: f32, b: f32| a + (b - a) * CURVE_AT_HALF;
    assert_rect(
        shuttle[0],
        rect(
            lerp(10., 110.),
            lerp(10., 210.),
            lerp(30., 50.),
            lerp(30., 50.),
        ),
    );
    let seen = seen.borrow();
    let (direction, animation, from_child, to_child) = seen.last().expect("built");
    assert_eq!(*direction, HeroFlightDirection::Push);
    assert!((animation - CURVE_AT_HALF).abs() < 1e-3);
    assert!(*from_child == fill(FROM));
    assert!(*to_child == fill(TO));
}

#[test]
fn placeholders_and_hero_mode() {
    let navigator = Navigator::new();
    let from = rect(10., 10., 30., 30.);
    let to = rect(110., 210., 50., 50.);
    let placeholder = Color::rgba(9, 9, 9, 255);
    let departing =
        hero_box("a", FROM).placeholder_builder(move |_, size, _| Widget::box_(size, placeholder));
    let page_one = Stack::new([
        page(from, departing.into()),
        // A disabled hero does not fly.
        page(
            rect(10., 100., 30., 30.),
            HeroMode::new(false, hero_box("b", FROM)).into(),
        ),
    ]);
    navigator.push(Route::new("home", page_one));
    let controller = HeroController::new();
    let mut harness = Harness::new(navigator, &controller);
    let page_two = Stack::new([
        page(to, hero_box("a", TO).into()),
        page(rect(110., 100., 30., 30.), hero_box("b", TO).into()),
    ]);
    let start = push(&mut harness, page_two.into());
    let list = harness.frame_at(start + DURATION / 2);
    // The departing hero shows its placeholder at its own size.
    assert_eq!(painted(&list, placeholder), [from]);
    // "b" stays where it is on both pages; only "a" has a shuttle.
    let mut blue = painted(&list, TO);
    blue.sort_by(|a, b| a.origin.y.total_cmp(&b.origin.y));
    assert_eq!(blue.len(), 2);
    assert_rect(blue[0], rect(110., 100., 30., 30.));
    assert_eq!(painted(&list, FROM), [rect(10., 100., 30., 30.)]);
}

#[test]
fn heroes_do_not_fly_without_a_route_animation_or_on_pop() {
    let navigator = Navigator::new();
    let from = rect(10., 10., 30., 30.);
    let to = rect(110., 210., 50., 50.);
    navigator.push(Route::new("home", page(from, hero_box("x", FROM).into())));
    let controller = HeroController::new();
    let mut harness = Harness::new(navigator.clone(), &controller);
    // No transition: the route animation is complete, so nothing flies.
    navigator.push(Route::new("plain", page(to, hero_box("x", TO).into())));
    let list = harness.frame();
    // Both heroes stay in their pages: the destination shows its own hero
    // at once and neither keeps a placeholder. The covered page is
    // offstage, as Flutter's opaque route makes it.
    assert_eq!(painted(&list, TO), [to]);
    let tag = "x".into();
    assert!(
        navigator
            .routes()
            .iter()
            .all(|route| !route.heroes().is_in_flight(&tag))
    );
    navigator.pop();
    let list = harness.frame();
    assert_eq!(painted(&list, FROM), [from]);

    // After a flight the departing hero keeps its placeholder. A pop flies
    // the hero back along the popped route's reverse animation
    // (navigation-005): the source hero shows only once that reverse
    // completes.
    let start = push(&mut harness, page(to, hero_box("x", TO).into()));
    harness.frame_at(start + DURATION / 2);
    let list = harness.frame_at(start + DURATION + Duration::from_millis(16));
    assert!(painted(&list, FROM).is_empty());
    navigator.pop();
    let reverse = start + DURATION + Duration::from_millis(100);
    harness.frame_at(reverse);
    // Flutter's default shuttle is the destination hero's child, so the
    // home hero flies back while the popping one holds a placeholder. The
    // pop flight runs `curve.flipped` over the reversing route animation
    // inside a `ReverseAnimation`: at route value 0.5 that is again
    // `fastOutSlowIn(0.5)` along the tween from the popped page's hero.
    let list = harness.frame_at(reverse + DURATION / 2);
    assert!(painted(&list, TO).is_empty());
    let shuttle = painted(&list, FROM);
    assert_eq!(shuttle.len(), 1, "only the shuttle shows the home hero");
    let lerp = |a: f32, b: f32| a + (b - a) * CURVE_AT_HALF;
    assert_rect(
        shuttle[0],
        rect(
            lerp(110., 10.),
            lerp(210., 10.),
            lerp(50., 30.),
            lerp(50., 30.),
        ),
    );
    let list = harness.frame_at(reverse + DURATION + Duration::from_millis(16));
    assert_eq!(painted(&list, FROM), [from]);
    assert!(painted(&list, TO).is_empty());
}
