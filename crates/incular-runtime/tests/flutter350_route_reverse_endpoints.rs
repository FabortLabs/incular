use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_navigation::{Navigator, PageRouteBuilder, Route};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{Directionality, FadeTransition, Stack, Text, Widget};

struct Mounted {
    navigator: Navigator,
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    origin: Instant,
}

impl Mounted {
    fn new() -> Self {
        let navigator = Navigator::new();
        navigator.push(Route::new("/", Text::new("Open page")));
        Self::for_navigator(navigator)
    }

    fn for_navigator(navigator: Navigator) -> Self {
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &navigator,
            &runtime.spawner().scope(),
        )));
        runtime
            .register_builder(runtime.tree().root().unwrap(), {
                let outlet = outlet.clone();
                move || {
                    Stack::new([Widget::from(Directionality::new(
                        TextDirection::Ltr,
                        outlet.borrow().widget(),
                    ))])
                    .into()
                }
            })
            .unwrap();
        let origin = Instant::now();
        runtime.run_frame_at(Self::bounds(), origin).unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        let mut mounted = Self {
            navigator,
            runtime,
            outlet,
            origin,
        };
        mounted.draw(1);
        mounted
    }

    fn bounds() -> Constraints {
        Constraints::tight(Size::new(800., 600.))
    }

    fn draw(&mut self, ms: u64) -> DisplayList {
        RouteOutlet::present_frame_at(
            &self.outlet,
            &mut self.runtime,
            Self::bounds(),
            self.origin + Duration::from_millis(ms),
        )
        .unwrap()
        .0
    }

    fn reading(&self, label: &str) -> bool {
        self.runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some(label))
    }
}

#[derive(Clone, Copy)]
enum Content {
    Text,
    PaintedBox,
}

fn box_color() -> Color {
    Color::rgba(0, 255, 0, 255)
}

fn box_paints(list: &DisplayList) -> bool {
    list.commands().iter().any(|command| match command {
        PaintCommand::Rect { color, .. }
        | PaintCommand::RRect {
            brush: Brush::Solid(color),
            ..
        } => *color == box_color(),
        _ => false,
    })
}

fn verify_full_reverse(reverse: Option<u64>, content: Content) {
    let mut view = Mounted::new();
    let child = match content {
        Content::Text => Text::new("Page Two").into(),
        Content::PaintedBox => Widget::box_(Size::new(80., 80.), box_color()),
    };
    let child = child.with_key("outgoing");
    let page = PageRouteBuilder::new("/second", child);
    let page = match reverse {
        Some(reverse) => page.reverse_transition_duration(Duration::from_millis(reverse)),
        None => page,
    }
    .build();
    let native = page.transition.animation().unwrap();
    view.navigator.push(page);
    view.draw(2);
    view.draw(303);
    assert!(
        !view.reading("Open page"),
        "the settled opaque page actually covers its predecessor"
    );
    let key = "outgoing".into();
    let element = view.runtime.tree().element_with_key(&key).unwrap();

    let reverse = reverse.unwrap_or(300);
    view.navigator.pop().unwrap();
    let started = 304;
    for (elapsed, expected) in [(0, 1.), (reverse / 2, 0.5), (reverse, 0.)] {
        let list = view.draw(started + elapsed);
        match content {
            Content::Text => assert!(view.reading("Page Two")),
            Content::PaintedBox => assert!(box_paints(&list)),
        }
        assert_eq!(
            view.runtime.tree().element_with_key(&key),
            Some(element),
            "at {elapsed} ms"
        );
        assert!((native.value() - expected).abs() < 1e-6);
        assert!(native.is_animating());
    }
    let list = view.draw(started + reverse + 1);
    assert!(!view.reading("Page Two"));
    assert!(!box_paints(&list));
    assert_eq!(view.runtime.tree().element_with_key(&key), None);
    assert!(native.is_dismissed());
    assert!(view.reading("Open page"));
}

/// routes_test.dart:546
#[test]
fn default_page_reverse_keeps_the_text_at_the_exact_300ms_endpoint() {
    verify_full_reverse(None, Content::Text);
}

/// routes_test.dart:599
#[test]
fn customized_page_reverse_keeps_the_text_at_the_exact_150ms_endpoint() {
    verify_full_reverse(Some(150), Content::Text);
}

/// routes_test.dart:1321
#[test]
fn default_transition_reverse_matches_the_forward_duration_for_keyed_painted_content() {
    verify_full_reverse(None, Content::PaintedBox);
}

/// routes_test.dart:1378
#[test]
fn customized_transition_reverse_does_not_wait_for_the_forward_duration() {
    verify_full_reverse(Some(150), Content::PaintedBox);
}

fn first_opacity(list: &DisplayList) -> f32 {
    list.commands()
        .iter()
        .find_map(|command| match command {
            PaintCommand::PushOpacity { alpha, .. } => Some(*alpha),
            _ => None,
        })
        .unwrap()
}

/// routes_test.dart:1431
#[test]
fn an_interrupted_transition_reverses_from_its_current_opacity_without_a_jump() {
    let mut view = Mounted::new();
    let child = Widget::box_(Size::new(80., 80.), box_color()).with_key("outgoing");
    let route = PageRouteBuilder::new("/second", child)
        .transitions_builder(|animation, _, child| {
            FadeTransition::from_animation(animation.clone(), child)
        })
        .reverse_transition_duration(Duration::from_millis(150))
        .build();
    let animation = route.transition.animation().unwrap();
    view.navigator.push(route);
    view.draw(2);
    let before = first_opacity(&view.draw(202));
    assert_eq!(before, 170. / 255.);
    let key = "outgoing".into();
    let element = view.runtime.tree().element_with_key(&key).unwrap();
    view.navigator.pop().unwrap();
    assert_eq!(first_opacity(&view.draw(202)), before);
    assert!((animation.value() - 2. / 3.).abs() < 1e-6);

    view.draw(302);
    assert_eq!(view.runtime.tree().element_with_key(&key), Some(element));
    assert!(animation.is_animating());
    view.draw(303);
    assert!(view.runtime.tree().element_with_key(&key).is_none());
    assert!(animation.is_dismissed());
}

fn animated_page(name: &'static str) -> Route {
    PageRouteBuilder::new(name, Widget::from(Text::new(name)).with_key(name)).build()
}

fn verify_detached_secondary(secondary: &incular_animation::ProxyAnimation) {
    let parent = secondary
        .parent()
        .expect("always-dismissed animation stays connected");
    assert!(parent.controllers().is_empty());
    assert_eq!(parent.value(), 0.);
    assert_eq!(
        parent.status(),
        incular_animation::AnimationStatus::Dismissed
    );
}

fn verify_secondary_following_pop_or_remove(remove: bool) {
    let mut view = Mounted::new();
    let first = animated_page("Page One");
    let first_animation = first.transition.route_animation().unwrap().clone();
    view.navigator.push(first);
    view.draw(2);
    view.draw(303);
    assert_eq!(first_animation.animation().value(), 1.);
    verify_detached_secondary(&first_animation.secondary_animation());

    let second = animated_page("Page Two");
    let second_animation = second.transition.route_animation().unwrap().clone();
    let id = view.navigator.push(second);
    view.draw(304);
    view.draw(605);
    assert_eq!(second_animation.animation().value(), 1.);
    verify_detached_secondary(&second_animation.secondary_animation());
    let predecessor = first_animation.secondary_animation();
    let verify_link = || {
        let parent = predecessor.parent().unwrap();
        assert!(parent.controllers() == [second_animation.animation()]);
        assert_eq!(parent.value(), second_animation.animation().value());
    };
    verify_link();

    if remove {
        view.navigator.remove_route(id).unwrap();
        view.draw(606);
        assert!(!view.reading("Page Two"));
        assert!(view.reading("Page One"));
    } else {
        view.navigator.pop().unwrap();
        view.draw(606);
        view.draw(706);
        verify_link();
        assert!((predecessor.parent().unwrap().value() - 2. / 3.).abs() < 1e-6);
        view.draw(907);
        assert_eq!(second_animation.animation().value(), 0.);
    }
    verify_detached_secondary(&predecessor);
}

/// routes_test.dart:655
#[test]
fn a_predecessor_follows_the_popping_route_and_detaches_when_it_finishes() {
    verify_secondary_following_pop_or_remove(false);
}

/// routes_test.dart:710
#[test]
fn immediate_remove_detaches_the_predecessors_secondary_on_the_first_frame() {
    verify_secondary_following_pop_or_remove(true);
}

/// routes_test.dart:934
#[test]
fn two_initial_routes_are_linked_before_their_first_pop_and_through_its_reverse() {
    let navigator = Navigator::new();
    let first = animated_page("/");
    let first_animation = first.transition.route_animation().unwrap().clone();
    navigator.push(first);
    let second = animated_page("/a");
    let controller = second.transition.animation().unwrap();
    navigator.push(second);
    let mut view = Mounted::for_navigator(navigator);
    let secondary = first_animation.secondary_animation();
    let sample = || secondary.parent().unwrap().value();
    assert_eq!(sample(), 1.);
    assert_eq!(sample(), controller.value());
    view.navigator.pop().unwrap();
    view.draw(2);
    view.draw(32);
    assert!((sample() - 0.9).abs() < 1e-6);
    assert_eq!(sample(), controller.value());
    view.draw(303);
    assert_eq!(sample(), 0.);
    assert_eq!(sample(), controller.value());
    verify_detached_secondary(&secondary);
}

fn verify_replacement_handoff(interrupt: bool) {
    use incular_widgets::Curves;

    let mut view = Mounted::new();
    let first = animated_page("Page One");
    let secondary = first
        .transition
        .route_animation()
        .unwrap()
        .secondary_animation();
    view.navigator.push(first);
    view.draw(2);
    view.draw(303);
    verify_detached_secondary(&secondary);

    let second = animated_page("Page Two");
    let second_driver = second.transition.animation().unwrap();
    view.navigator.push(second);
    view.draw(304);
    view.draw(404);
    assert!(secondary.parent().unwrap().controllers() == [second_driver.clone()]);
    assert!((second_driver.value() - 1. / 3.).abs() < 1e-6);

    let third = PageRouteBuilder::new("Page Three", Text::new("Page Three"))
        .primary_animation_curve(Curves::EASE_OUT_EXPO)
        .build();
    let third_anim = third.transition.route_animation().unwrap().clone();
    let third_driver = third_anim.animation();
    view.navigator.replace(third).unwrap();
    view.draw(404);
    view.draw(if interrupt { 414 } else { 405 });

    let handoff = secondary.parent().unwrap();
    assert!(handoff.controllers() == [second_driver.clone(), third_driver.clone()]);
    assert_eq!(handoff.value(), second_driver.value());
    assert!(third_anim.primary_animation().value() < handoff.value());

    if interrupt {
        view.navigator.pop().unwrap();
        view.draw(414);
        let replacement = secondary.parent().unwrap();
        assert!(replacement.controllers() == [second_driver, third_driver]);
        assert!(
            handoff.controllers().is_empty(),
            "the interrupted train is disposed"
        );
        view.draw(715);
        verify_detached_secondary(&secondary);
        assert!(
            replacement.controllers().is_empty(),
            "the replacement train is disposed"
        );
    } else {
        view.draw(505);
        let reached = secondary.parent().unwrap();
        assert!(reached.controllers() == [third_driver]);
        assert_eq!(reached.value(), third_anim.primary_animation().value());
        assert!(
            handoff.controllers().is_empty(),
            "the previous train is disposed"
        );
        view.draw(705);
        view.navigator.pop().unwrap();
        view.draw(706);
        view.draw(1007);
        verify_detached_secondary(&secondary);
    }
}

/// routes_test.dart:799
#[test]
fn replacing_a_route_in_flight_hops_only_when_the_two_animations_cross() {
    verify_replacement_handoff(false);
}

/// routes_test.dart:868
#[test]
fn popping_the_replacement_mid_handoff_disposes_both_temporary_connections() {
    verify_replacement_handoff(true);
}

/// routes_test.dart:1495
#[test]
fn gravity_can_finish_both_route_directions_despite_one_day_durations() {
    use incular_animation::GravitySimulation;

    let mut view = Mounted::new();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let child = Widget::box_(Size::new(80., 80.), box_color()).with_key("simulated");
    let one_day = Duration::from_secs(86_400);
    let route = PageRouteBuilder::new("/gravity", child)
        .transition_duration(one_day)
        .reverse_transition_duration(one_day)
        .simulation_builder({
            let calls = calls.clone();
            move |current, forward| {
                calls.borrow_mut().push((current, forward));
                Some(Rc::new(GravitySimulation::new(0., 0., 1., 1.)))
            }
        })
        .build();
    let controller = route.transition.animation().unwrap();
    view.navigator.push(route);
    view.draw(2);
    assert!(box_paints(&view.draw(502)));
    assert!(box_paints(&view.draw(1003)));
    assert!(controller.is_completed());
    assert!(!view.reading("Open page"));

    view.navigator.pop().unwrap();
    for ms in [1004, 1504, 1994] {
        assert!(box_paints(&view.draw(ms)));
    }
    assert!(!box_paints(&view.draw(2194)));
    assert!(
        view.runtime
            .tree()
            .element_with_key(&"simulated".into())
            .is_none()
    );
    assert!(controller.is_dismissed());
    assert!(view.reading("Open page"));
    assert_eq!(*calls.borrow(), [(0., true), (1., false)]);
}

struct ConstantVelocity {
    forward: bool,
}

impl incular_animation::Simulation for ConstantVelocity {
    fn position(&self, elapsed: Duration) -> f32 {
        let t = elapsed.as_secs_f32();
        if self.forward { t } else { 1. - t }
    }

    fn velocity(&self, _: Duration) -> f32 {
        if self.forward { 1. } else { -1. }
    }

    fn is_done(&self, elapsed: Duration) -> bool {
        !((0. ..=1.).contains(&self.position(elapsed)))
    }
}

/// routes_test.dart:1572
#[test]
fn the_simulation_value_drives_actual_fractional_translation_in_both_directions() {
    use incular_animation::LinearTween;
    use incular_core::Offset;
    use incular_widgets::SlideTransition;

    let mut view = Mounted::new();
    let child = Widget::box_(Size::new(800., 600.), box_color()).with_key("simulated");
    let route = PageRouteBuilder::new("/simulated", child)
        .transition_duration(Duration::from_secs(86_400))
        .reverse_transition_duration(Duration::from_secs(86_400))
        .simulation_builder(|_, forward| Some(Rc::new(ConstantVelocity { forward })))
        .transitions_builder(|animation, _, child| {
            SlideTransition::from_animation(
                animation.clone().drive(LinearTween {
                    begin: Offset::new(0., 1.),
                    end: Offset::ZERO,
                }),
                child,
            )
        })
        .build();
    view.navigator.push(route);
    let check = |view: &mut Mounted, time, y: f32| {
        view.draw(time);
        let tree = view.runtime.tree();
        let element = tree.element_with_key(&"simulated".into()).unwrap();
        let origin = tree.element_bounds(element).unwrap().origin;
        assert_eq!(origin.x, 0.);
        assert!((origin.y - y).abs() < 0.001, "at {time} ms: {origin:?}");
    };
    for (ms, y) in [(2, 600.), (502, 300.), (1002, 0.), (1003, 0.)] {
        check(&mut view, ms, y);
    }
    view.navigator.pop().unwrap();
    for (ms, y) in [(1004, 0.), (1504, 300.), (1994, 594.)] {
        check(&mut view, ms, y);
    }
    view.draw(2194);
    assert!(
        view.runtime
            .tree()
            .element_with_key(&"simulated".into())
            .is_none()
    );
}
