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
        nav.push(Route::new(
            "first",
            route_page("first", BLUE, 10., &nav, Some(("second", ORANGE, 100.))),
        ));
        Self::with_navigator(nav)
    }

    fn with_navigator(nav: Navigator) -> Self {
        let controller = HeroController::new();
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &nav,
            &runtime.spawner().scope(),
        )));
        let root = runtime.tree().root().unwrap();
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
        self.tap_at(Offset::new(310., 30.));
    }

    fn tap_at(&mut self, position: Offset) {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = self
                .runtime
                .handle_input(InputEvent::Pointer { phase, position });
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
        tree.element_geometry(
            tree.element_with_key(&Key::from(name))
                .unwrap_or_else(|| panic!("missing mounted {name}")),
        )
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

/// heroes_test.dart:615
#[test]
fn declarative_removal_while_a_popup_closes_reveals_the_original_hero() {
    use incular_navigation::{Page, PageKey, RoutePresentation};

    let nav = Navigator::new();
    nav.set_on_did_remove_page(|_| {});
    let make_page = |name, color, x| {
        let child = route_page(name, color, x, &nav, None);
        let transition = PageRouteBuilder::new(name, SizedBox::shrink())
            .build()
            .transition;
        Page::new(name, child)
            .key(PageKey::new(name).unwrap())
            .transition(transition)
    };
    let root = make_page("first", BLUE, 10.);
    let top = make_page("second", ORANGE, 100.);
    nav.set_declarative_pages([root.clone()]).unwrap();
    let mut scene = Scene::with_navigator(nav.clone());
    assert!(paints(&scene.frame(0), BLUE));

    nav.set_declarative_pages([root.clone(), top]).unwrap();
    scene.frame(1);
    assert!(paints(&scene.frame(17), SHUTTLE));
    let settled = scene.frame(330);
    assert!(paints(&settled, ORANGE));
    assert!(!paints(&settled, BLUE));

    let popup = nav.push_with_result::<()>(
        PageRouteBuilder::new("dialog", ColoredBox::new(PURPLE, SizedBox::square(80.)))
            .presentation(RoutePresentation::popup(None))
            .build(),
    );
    scene.frame(345);
    let open = scene.frame(670);
    assert!(paints(&open, PURPLE));
    assert!(!paints(&open, SHUTTLE));

    assert_eq!(nav.pop().unwrap().id, popup.id());
    nav.set_declarative_pages([root]).unwrap();
    scene.frame(671);
    scene.frame(705);
    let final_frame = scene.frame(1020);
    assert!(popup.is_complete());
    assert_eq!(nav.current().unwrap().name, "first");
    assert!(scene.has("first") && paints(&final_frame, BLUE));
    assert!(!scene.has("second") && !scene.has("flight"));
    assert!(!paints(&final_frame, ORANGE) && !paints(&final_frame, PURPLE));
}

/// heroes_test.dart:700
#[test]
fn replacing_the_destination_hero_instance_midflight_does_not_leak_an_overlay() {
    use incular_core::ValueNotifier;
    use incular_widgets::ValueListenableBuilder;

    let nav = Navigator::new();
    nav.push(Route::new(
        "first",
        route_page("first", BLUE, 10., &nav, None),
    ));
    let mut scene = Scene::with_navigator(nav.clone());
    assert!(paints(&scene.frame(0), BLUE));
    let replacement = ValueNotifier::new(false);
    let destination =
        ValueListenableBuilder::new(replacement.clone(), |_, replace, _| {
            let (x, name) = if replace {
                (140., "new endpoint")
            } else {
                (100., "old endpoint")
            };
            let endpoint =
                Widget::from(ColoredBox::new(ORANGE, SizedBox::square(40.))).with_key(name);
            let hero = Widget::from(Hero::new("shared", endpoint))
                .with_key(Key::Value(if replace { 2 } else { 1 }));
            Widget::from(Stack::new([Widget::from(
                Positioned::new(hero).left(x).top(20.),
            )]))
        });
    nav.push(PageRouteBuilder::new("second", destination).build());
    scene.frame(10);
    assert!(paints(&scene.frame(20), SHUTTLE));
    assert!(scene.has("flight"));

    assert!(replacement.set_value(true));
    scene.frame(30);
    scene.frame(46);
    let settled = scene.frame(350);
    assert!(scene.has("new endpoint"));
    assert!(!scene.has("old endpoint") && !scene.has("flight"));
    assert!(paints(&settled, ORANGE) && !paints(&settled, BLUE) && !paints(&settled, SHUTTLE));
}

const ALT_SHUTTLE: Color = Color::rgba(0xf0, 0x60, 0xcf, 0xff);

fn endpoint(color: Color, size: f32) -> Widget {
    ColoredBox::new(color, SizedBox::square(size)).into()
}

fn positioned_hero(hero: Hero, x: f32) -> Widget {
    Stack::new([Widget::from(Positioned::new(hero).left(x).top(20.))]).into()
}

fn verify_shuttle_precedence(from: bool, to: bool) {
    use incular_widgets::HeroFlightDirection;

    let calls = Rc::new(RefCell::new(Vec::new()));
    let make = |destination: bool, custom| {
        let color = if destination { ORANGE } else { BLUE };
        let shuttle = if destination { ALT_SHUTTLE } else { SHUTTLE };
        let hero = Hero::new("flight", endpoint(color, 40.));
        if custom {
            let calls = calls.clone();
            hero.flight_shuttle_builder(move |_, context| {
                calls
                    .borrow_mut()
                    .push((destination, context.direction, context.animation));
                endpoint(shuttle, 40.)
            })
        } else {
            hero
        }
    };

    let nav = Navigator::new();
    nav.push(Route::new("from", positioned_hero(make(false, from), 10.)));
    let mut scene = Scene::with_navigator(nav.clone());
    assert!(paints(&scene.frame(0), BLUE));
    nav.push(PageRouteBuilder::new("to", positioned_hero(make(true, to), 140.)).build());
    scene.frame(10);
    let midway = scene.frame(20);
    assert!(!paints(&midway, BLUE) && !paints(&midway, ORANGE));
    assert_eq!(paints(&midway, ALT_SHUTTLE), to);
    assert_eq!(paints(&midway, SHUTTLE), !to && from);
    let calls = calls.borrow();
    assert!(!calls.is_empty());
    assert!(calls.iter().all(|(destination, direction, animation)| {
        *destination == to
            && *direction == HeroFlightDirection::Push
            && (0. ..=1.).contains(animation)
    }));
}

/// heroes_test.dart:2114
#[test]
fn a_destination_hero_can_override_the_flight_shuttle() {
    verify_shuttle_precedence(false, true);
}

/// heroes_test.dart:2166
#[test]
fn the_source_shuttle_is_used_when_the_destination_has_no_builder() {
    verify_shuttle_precedence(true, false);
}

/// heroes_test.dart:2219
#[test]
fn the_destination_shuttle_takes_precedence_when_both_heroes_supply_one() {
    verify_shuttle_precedence(true, true);
}

/// heroes_test.dart:2287
#[test]
fn custom_launch_pads_paint_at_each_endpoint_while_the_default_child_flies() {
    let sizes = Rc::new(RefCell::new(Vec::new()));
    let make = |is_destination| {
        let (body_color, pad_color, size) = if is_destination {
            (ORANGE, ALT_SHUTTLE, 62.)
        } else {
            (BLUE, PURPLE, 40.)
        };
        let sizes = sizes.clone();
        Hero::new("same", endpoint(body_color, size)).placeholder_builder(move |_, measured, _| {
            sizes.borrow_mut().push((is_destination, measured));
            endpoint(pad_color, size)
        })
    };
    let nav = Navigator::new();
    nav.push(Route::new("first", positioned_hero(make(false), 10.)));
    let mut scene = Scene::with_navigator(nav.clone());
    assert!(paints(&scene.frame(0), BLUE));
    nav.push(PageRouteBuilder::new("next", positioned_hero(make(true), 130.)).build());
    scene.frame(10);
    let in_flight = scene.frame(20);
    assert!(!paints(&in_flight, BLUE));
    assert!(
        paints(&in_flight, ORANGE),
        "the default shuttle is the destination child"
    );
    assert!(paints(&in_flight, PURPLE) && paints(&in_flight, ALT_SHUTTLE));
    let sizes = sizes.borrow();
    assert!(sizes.contains(&(false, Size::new(40., 40.))));
    assert!(sizes.contains(&(true, Size::new(62., 62.))));
}

/// heroes_test.dart:881
#[test]
fn source_destination_and_flying_hero_are_not_interactive_during_navigation() {
    let taps = Rc::new(RefCell::new(Vec::new()));
    let make = |name, color| {
        let taps = taps.clone();
        Hero::new(
            "same",
            GestureDetector::new(endpoint(color, 80.))
                .behavior(HitTestBehavior::Opaque)
                .on_tap(move || taps.borrow_mut().push(name)),
        )
    };
    let nav = Navigator::new();
    nav.push(Route::new(
        "first",
        positioned_hero(make("first", BLUE), 10.),
    ));
    let mut scene = Scene::with_navigator(nav.clone());
    let source = Offset::new(20., 34.);
    let destination = Offset::new(170., 34.);
    assert!(paints(&scene.frame(0), BLUE));
    scene.tap_at(source);
    assert_eq!(taps.take(), ["first"]);

    nav.push(PageRouteBuilder::new("next", positioned_hero(make("second", ORANGE), 160.)).build());
    scene.tap_at(source);
    assert!(taps.borrow().is_empty());
    scene.frame(10);
    scene.tap_at(source);
    scene.tap_at(destination);
    assert!(
        taps.borrow().is_empty(),
        "neither route responds on the preparation frame"
    );

    for time in [20, 90, 160] {
        let frame = scene.frame(time);
        assert!(
            paints(&frame, ORANGE),
            "the destination content must actually fly"
        );
        scene.tap_at(source);
        scene.tap_at(destination);
        scene.tap_at(Offset::new(100., 50.));
        assert!(
            taps.borrow().is_empty(),
            "the flying child cannot receive taps"
        );
    }

    scene.frame(350);
    scene.tap_at(destination);
    assert_eq!(taps.take(), ["second"]);
}

fn sized_endpoint(name: &'static str, size: f32, body: Color, x: f32) -> Widget {
    let endpoint = endpoint(body, size).with_key(Key::String(format!("{name} endpoint")));
    let hero = Hero::new("sized", endpoint)
        .curve(incular_widgets::Curve::Linear)
        .flight_shuttle_builder(move |_, _| {
            Widget::from(ColoredBox::new(SHUTTLE, SizedBox::expand()))
                .with_key(Key::String(format!("{name} shuttle")))
        });
    positioned_hero(hero, x)
}

fn assert_height(scene: &Scene, key: &str, expected: f32) {
    let height = scene.laid_out(key).height;
    assert!(
        (height - expected).abs() < 0.02,
        "{key}: {height} vs {expected}"
    );
}

fn settled_two_heroes() -> Scene {
    let nav = Navigator::new();
    nav.push(Route::new("home", sized_endpoint("home", 100., BLUE, 10.)));
    let mut scene = Scene::with_navigator(nav.clone());
    assert!(paints(&scene.frame(0), BLUE));
    nav.push(
        PageRouteBuilder::new("details", sized_endpoint("details", 200., ORANGE, 130.)).build(),
    );
    scene.frame(1);
    assert!(paints(&scene.frame(17), SHUTTLE));
    assert!(paints(&scene.frame(331), ORANGE));
    assert!(!scene.has("details shuttle"));
    scene
}

/// heroes_test.dart:1064
#[test]
fn a_push_interrupted_by_pop_returns_through_the_same_mounted_shuttle_sizes() {
    let nav = Navigator::new();
    nav.push(Route::new("home", sized_endpoint("home", 100., BLUE, 10.)));
    let mut scene = Scene::with_navigator(nav.clone());
    assert!(paints(&scene.frame(0), BLUE));
    nav.push(
        PageRouteBuilder::new("details", sized_endpoint("details", 200., ORANGE, 130.)).build(),
    );
    scene.frame(1);
    assert_height(&scene, "details endpoint", 200.);
    scene.frame(1);
    assert_height(&scene, "details shuttle", 100.);
    let key = Key::from("details shuttle");
    let mounted = scene.runtime.tree().element_with_key(&key).unwrap();
    let midway = scene.frame(151);
    assert!(paints(&midway, SHUTTLE));
    assert!(!paints(&midway, BLUE) && !paints(&midway, ORANGE));
    assert_height(&scene, "details shuttle", 150.);

    nav.pop().unwrap();
    scene.frame(151);
    assert_height(&scene, "details shuttle", 150.);
    scene.frame(201);
    assert_height(&scene, "details shuttle", 133.33333);
    assert_eq!(scene.runtime.tree().element_with_key(&key), Some(mounted));
    scene.frame(300);
    assert_height(&scene, "details shuttle", 100.33333);
    assert!(paints(&scene.frame(302), BLUE));
    assert!(!scene.has("details shuttle") && !scene.has("details endpoint"));
}

/// heroes_test.dart:1137
#[test]
fn a_return_flight_redirected_by_a_new_push_keeps_the_current_size_and_shuttle() {
    let mut scene = settled_two_heroes();
    scene.nav.pop().unwrap();
    scene.frame(350);
    scene.frame(350);
    assert_height(&scene, "home shuttle", 200.);
    scene.frame(500);
    assert_height(&scene, "home shuttle", 150.);
    let home = Key::from("home shuttle");
    let existing = scene.runtime.tree().element_with_key(&home).unwrap();

    let new = scene.nav.push(
        PageRouteBuilder::new(
            "next details",
            sized_endpoint("next details", 200., ORANGE, 130.),
        )
        .build(),
    );
    scene.frame(500);
    scene.frame(500);
    assert_height(&scene, "home shuttle", 150.);
    let reversing = scene.frame(550);
    assert!(paints(&reversing, SHUTTLE));
    assert_height(&scene, "home shuttle", 158.33333);
    assert_eq!(scene.runtime.tree().element_with_key(&home), Some(existing));
    assert!(!scene.has("next details shuttle"));
    scene.frame(650);
    assert_height(&scene, "home shuttle", 175.);
    let final_frame = scene.frame(820);
    assert!(paints(&final_frame, ORANGE));
    assert_eq!(scene.nav.current().unwrap().id, new);
    assert!(!scene.has("home shuttle") && !scene.has("next details shuttle"));
}

/// heroes_test.dart:970
#[test]
fn overlapping_pops_do_not_leave_a_hero_after_a_long_frame_gap() {
    let mut scene = settled_two_heroes();
    scene
        .nav
        .push(PageRouteBuilder::new("third", sized_endpoint("third", 180., PURPLE, 175.)).build());
    scene.frame(350);
    assert!(paints(&scene.frame(675), PURPLE));

    scene.nav.pop().unwrap();
    scene.frame(690);
    scene.nav.pop().unwrap();
    scene.frame(3_600_690);
    let settled = scene.frame(3_601_005);
    assert_eq!(scene.nav.routes().len(), 1);
    assert!(paints(&settled, BLUE));
    assert!(!paints(&settled, ORANGE) && !paints(&settled, PURPLE) && !paints(&settled, SHUTTLE));
    assert!(!scene.has("home shuttle") && !scene.has("details shuttle"));
}

/// heroes_test.dart:1234
#[test]
fn removing_the_departing_hero_midway_through_a_pop_does_not_break_the_return() {
    use incular_core::ValueNotifier;
    use incular_widgets::ValueListenableBuilder;

    let nav = Navigator::new();
    nav.push(Route::new("home", sized_endpoint("home", 100., BLUE, 10.)));
    let mut scene = Scene::with_navigator(nav.clone());
    assert!(paints(&scene.frame(0), BLUE));
    let show_departing = ValueNotifier::new(true);
    let departing = ValueListenableBuilder::new(show_departing.clone(), |_, visible, _| {
        if visible {
            sized_endpoint("details", 200., ORANGE, 130.)
        } else {
            SizedBox::square(200.).into()
        }
    });
    nav.push(PageRouteBuilder::new("details", departing).build());
    scene.frame(1);
    scene.frame(11);
    assert_height(&scene, "details shuttle", 103.33333);
    scene.frame(331);
    assert_height(&scene, "details endpoint", 200.);
    nav.pop().unwrap();
    scene.frame(400);
    scene.frame(410);
    assert_height(&scene, "home shuttle", 196.66667);
    assert!(show_departing.set_value(false));
    scene.frame(410);
    let final_frame = scene.frame(720);
    assert_height(&scene, "home endpoint", 100.);
    assert!(paints(&final_frame, BLUE) && !paints(&final_frame, SHUTTLE));
    assert!(!scene.has("details endpoint") && !scene.has("home shuttle"));
}

fn exercise_hero_mode(mode: impl Fn(Widget) -> Widget, flies: bool) {
    let nav = Navigator::new();
    nav.push(Route::new(
        "home",
        mode(sized_endpoint("home", 100., BLUE, 10.)),
    ));
    let mut scene = Scene::with_navigator(nav.clone());
    assert!(paints(&scene.frame(0), BLUE));
    nav.push(
        PageRouteBuilder::new("details", sized_endpoint("details", 150., ORANGE, 130.)).build(),
    );
    let first = scene.frame(1);
    assert!(paints(&first, BLUE) && !paints(&first, ORANGE));
    assert!(scene.has("details endpoint"));
    let midway = scene.frame(21);
    assert_eq!(paints(&midway, SHUTTLE), flies);
    assert_eq!(scene.has("details shuttle"), flies);
    assert_eq!(paints(&midway, BLUE), !flies);
    assert_eq!(paints(&midway, ORANGE), !flies);
    let settled = scene.frame(331);
    assert!(paints(&settled, ORANGE) && !paints(&settled, BLUE) && !paints(&settled, SHUTTLE));
}

/// heroes_test.dart:3504
#[test]
fn hero_mode_enabled_leaves_the_descendant_eligible_for_flight() {
    exercise_hero_mode(
        |child| incular_widgets::HeroMode::new(true, child).into(),
        true,
    );
}

/// heroes_test.dart:3573
#[test]
fn hero_mode_disabled_keeps_the_source_in_its_normal_parent() {
    exercise_hero_mode(
        |child| incular_widgets::HeroMode::new(false, child).into(),
        false,
    );
}

#[test]
fn an_enabled_inner_hero_mode_cannot_reenable_a_disabled_outer_subtree() {
    use incular_widgets::HeroMode;
    exercise_hero_mode(
        |child| HeroMode::new(false, HeroMode::new(true, child)).into(),
        false,
    );
}

#[test]
fn toggling_hero_mode_before_navigation_keeps_the_child_mounted_and_excludes_it() {
    use incular_core::ValueNotifier;
    use incular_widgets::{HeroMode, ValueListenableBuilder};

    let enabled = ValueNotifier::new(true);
    let source = ValueListenableBuilder::new(enabled.clone(), |_, enabled, _| {
        HeroMode::new(enabled, sized_endpoint("home", 100., BLUE, 10.)).into()
    });
    let nav = Navigator::new();
    nav.push(Route::new("home", source));
    let mut scene = Scene::with_navigator(nav.clone());
    assert!(paints(&scene.frame(0), BLUE));
    let key = Key::from("home endpoint");
    let mounted = scene.runtime.tree().element_with_key(&key).unwrap();

    assert!(enabled.set_value(false));
    assert!(paints(&scene.frame(1), BLUE));
    assert_eq!(scene.runtime.tree().element_with_key(&key), Some(mounted));
    nav.push(
        PageRouteBuilder::new("details", sized_endpoint("details", 150., ORANGE, 130.)).build(),
    );
    scene.frame(2);
    let live = scene.frame(22);
    assert!(paints(&live, BLUE) && paints(&live, ORANGE) && !paints(&live, SHUTTLE));
    assert_eq!(scene.runtime.tree().element_with_key(&key), Some(mounted));
}
