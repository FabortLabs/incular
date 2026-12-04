use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_navigation::{Navigator, PageRouteBuilder, Route};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{Directionality, FadeTransition, Stack, Text, TickerMode, Widget};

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
        Self::for_navigator_with_ticker(navigator, None)
    }

    fn for_navigator_with_ticker(navigator: Navigator, ticker: Option<Rc<Cell<bool>>>) -> Self {
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &navigator,
            &runtime.spawner().scope(),
        )));
        runtime
            .register_builder(runtime.tree().root().unwrap(), {
                let outlet = outlet.clone();
                move || {
                    let child = Widget::from(Directionality::new(
                        TextDirection::Ltr,
                        outlet.borrow().widget(),
                    ));
                    let child = match &ticker {
                        Some(enabled) => TickerMode::new(enabled.get(), child).into(),
                        None => child,
                    };
                    Stack::new([child]).into()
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
    list.expanded()
        .commands()
        .iter()
        .any(|command| match command {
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
    list.expanded()
        .commands()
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

fn verify_pages_with_the_same_transition(allow_snapshotting: bool) {
    let mut view = Mounted::new();
    let first = PageRouteBuilder::new("/first", Text::new("First"))
        .allow_snapshotting(allow_snapshotting)
        .build();
    let observer = first.transition.route_animation().unwrap().clone();
    assert!(observer.received_transition().is_none());
    view.navigator.push(first);
    view.draw(2);
    view.draw(303);
    assert!(observer.received_transition().is_none());

    view.navigator.push(
        PageRouteBuilder::new("/second", Text::new("Second"))
            .allow_snapshotting(allow_snapshotting)
            .build(),
    );
    view.draw(304);
    view.draw(605);
    assert!(view.reading("Second"));
    assert!(observer.received_transition().is_none());
    view.navigator.pop().unwrap();
    view.draw(606);
    view.draw(907);
    assert!(view.reading("First"));
    assert!(observer.received_transition().is_none());
}

/// routes_test.dart:2149
#[test]
fn identical_default_transitions_do_not_install_a_delegate() {
    verify_pages_with_the_same_transition(true);
}

/// routes_test.dart:2198
#[test]
fn identical_live_transitions_do_not_install_a_delegate_after_pop() {
    verify_pages_with_the_same_transition(false);
}

#[test]
fn a_neutral_delegate_translates_the_retained_page_and_suppresses_its_own_secondary() {
    use incular_animation::LinearTween;
    use incular_core::Offset;
    use incular_navigation::{DelegatedTransition, ModalRoute};
    use incular_widgets::SlideTransition;

    let mut view = Mounted::new();
    let outgoing = Widget::box_(Size::new(800., 600.), box_color()).with_key("delegated child");
    let first = PageRouteBuilder::new("/first", outgoing)
        .allow_snapshotting(false)
        .transitions_builder(|_, secondary, child| {
            SlideTransition::from_animation(
                secondary.clone().drive(LinearTween {
                    begin: Offset::ZERO,
                    end: Offset::new(0., 0.5),
                }),
                child,
            )
        })
        .build();
    let observer = first.transition.route_animation().unwrap().clone();
    view.navigator.push(first);
    view.draw(2);
    view.draw(303);
    let key = "delegated child".into();
    let element = view.runtime.tree().element_with_key(&key).unwrap();
    let snapped = Rc::new(RefCell::new(Vec::new()));
    let delegate = DelegatedTransition::new({
        let snapped = snapped.clone();
        move |context, _, secondary, allow_snapshotting, child| {
            let modal = ModalRoute::of(context).unwrap();
            assert_eq!(modal.settings().name(), "/first");
            snapped.borrow_mut().push(allow_snapshotting);
            Some(SlideTransition::from_animation(
                secondary.clone().drive(LinearTween {
                    begin: Offset::ZERO,
                    end: Offset::new(-0.5, 0.),
                }),
                child,
            ))
        }
    });
    let second = PageRouteBuilder::new("/second", Text::new("Second"))
        .transition_duration(Duration::from_millis(100))
        .reverse_transition_duration(Duration::from_millis(100))
        .delegated_transition(delegate.clone())
        .build();
    let controller = second.transition.animation().unwrap();
    view.navigator.push(second);
    view.draw(304);
    view.draw(354);
    assert!(observer.received_transition() == Some(delegate));
    let tree = view.runtime.tree();
    assert_eq!(tree.element_with_key(&key), Some(element));
    assert_eq!(
        tree.element_bounds(element).unwrap().origin,
        Offset::new(-200., 0.)
    );
    assert!(!snapped.borrow().is_empty());
    assert!(snapped.borrow().iter().all(|&allow| !allow));

    view.draw(405);
    view.navigator.pop().unwrap();
    view.draw(406);
    view.draw(456);
    assert_eq!(controller.value(), 0.5, "outgoing animation");
    assert_eq!(
        observer.secondary_animation().parent().unwrap().value(),
        0.5,
        "delegated animation"
    );
    let tree = view.runtime.tree();
    assert_eq!(tree.element_with_key(&key), Some(element));
    assert_eq!(
        tree.element_bounds(element).unwrap().origin,
        Offset::new(-200., 0.)
    );
    view.draw(507);
    let tree = view.runtime.tree();
    assert_eq!(tree.element_with_key(&key), Some(element));
    assert_eq!(tree.element_bounds(element).unwrap().origin, Offset::ZERO);
    verify_detached_secondary(&observer.secondary_animation());
    assert!(
        observer.received_transition().is_some(),
        "the idle callback stays cached"
    );
    view.navigator.push(animated_page("no delegate"));
    view.draw(508);
    assert!(observer.received_transition().is_none());
}

#[test]
fn a_declined_delegate_keeps_primary_but_suppresses_the_incompatible_secondary() {
    use incular_animation::LinearTween;
    use incular_core::Offset;
    use incular_navigation::DelegatedTransition;
    use incular_widgets::SlideTransition;

    let mut view = Mounted::new();
    let first = Widget::box_(Size::new(800., 600.), box_color()).with_key("still");
    let first = PageRouteBuilder::new("/first", first)
        .transitions_builder(|_, secondary, child| {
            SlideTransition::from_animation(
                secondary.clone().drive(LinearTween {
                    begin: Offset::ZERO,
                    end: Offset::new(0., 0.5),
                }),
                child,
            )
        })
        .build();
    view.navigator.push(first);
    view.draw(2);
    view.draw(303);
    let delegate = DelegatedTransition::new(|_, _, _, _, _| None);
    view.navigator.push(
        PageRouteBuilder::new("/second", Text::new("Second"))
            .transition_duration(Duration::from_millis(100))
            .delegated_transition(delegate)
            .build(),
    );
    view.draw(304);
    view.draw(354);
    let tree = view.runtime.tree();
    let element = tree.element_with_key(&"still".into()).unwrap();
    assert_eq!(tree.element_bounds(element).unwrap().origin, Offset::ZERO);
}

#[test]
fn a_shared_transition_delegate_is_not_installed_on_its_own_page() {
    use incular_navigation::DelegatedTransition;

    let mut view = Mounted::new();
    let delegate = DelegatedTransition::new(|_, _, _, _, _| {
        panic!("a page must not receive its own transition");
    });
    let first = PageRouteBuilder::new("/first", Text::new("First"))
        .delegated_transition(delegate.clone())
        .build();
    let first_animation = first.transition.route_animation().unwrap().clone();
    view.navigator.push(first);
    view.draw(2);
    view.draw(303);
    view.navigator.push(
        PageRouteBuilder::new("/second", Text::new("Second"))
            .delegated_transition(delegate)
            .build(),
    );
    view.draw(304);
    view.draw(404);
    assert!(first_animation.received_transition().is_none());
}

#[test]
fn route_clocks_follow_the_navigator_scope_rather_than_their_readers() {
    let gate = Rc::new(Cell::new(false));
    let navigator = Navigator::new();
    navigator.push(Route::new("/", Text::new("Home")));
    let mut view = Mounted::for_navigator_with_ticker(navigator, Some(gate.clone()));
    let route = PageRouteBuilder::new("/second", Text::new("Second"))
        .transition_duration(Duration::from_millis(100))
        .build();
    let controller = route.transition.animation().unwrap();
    view.navigator.push(route);
    view.draw(2);
    view.draw(52);
    assert_eq!(controller.value(), 0.);
    assert!(controller.is_animating());
    gate.set(true);
    let outlet = view.outlet.clone();
    view.runtime
        .register_builder(view.runtime.tree().root().unwrap(), move || {
            let mounted = Directionality::new(TextDirection::Ltr, outlet.borrow().widget());
            Stack::new([TickerMode::new(gate.get(), mounted)]).into()
        })
        .unwrap();
    view.runtime
        .run_frame_at(Mounted::bounds(), view.origin + Duration::from_millis(53))
        .unwrap();
    view.draw(54);
    view.draw(104);
    assert_eq!(controller.value(), 0.5);
}

/// page_transitions_test.dart:221
#[test]
fn pop_result_precedes_visual_disposal_and_each_waiter_can_observe_it() {
    use incular_navigation::RouteLifecycle;
    use std::{
        future::Future,
        pin::pin,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        task::{Context, Poll, Wake, Waker},
    };

    #[derive(Default)]
    struct Wakes(AtomicUsize);
    impl Wake for Wakes {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    let mut view = Mounted::new();
    let disposals = Rc::new(Cell::new(0));
    let key = incular_widgets::internal::Key::from("page with completion");
    let route = PageRouteBuilder::new(
        "/page",
        Widget::from(Text::new("page")).with_key(key.clone()),
    )
    .build()
    .on_lifecycle({
        let disposals = disposals.clone();
        move |event| {
            if matches!(event, RouteLifecycle::Disposed) {
                disposals.set(disposals.get() + 1);
            }
        }
    });
    let (result, completed) = view.navigator.push_with_result_and_completion::<()>(route);
    let mut pop_wait = pin!(result.wait());
    let mut dispose_wait = pin!(completed.wait());
    let mut other_wait = pin!(completed.wait());
    let wakes = Arc::new(Wakes::default());
    let waker = Waker::from(wakes.clone());
    let mut cx = Context::from_waker(&waker);

    for timestamp in [None, Some(2), Some(102), Some(202), Some(1202)] {
        if let Some(ms) = timestamp {
            view.draw(ms);
        }
        assert_eq!(pop_wait.as_mut().poll(&mut cx), Poll::Pending);
        assert_eq!(dispose_wait.as_mut().poll(&mut cx), Poll::Pending);
        assert_eq!(other_wait.as_mut().poll(&mut cx), Poll::Pending);
        assert_eq!(disposals.get(), 0);
        assert_eq!(wakes.0.load(Ordering::Relaxed), 0);
    }

    assert!(view.runtime.tree().element_with_key(&key).is_some());
    assert_eq!(view.navigator.pop().unwrap().name, "/page");
    assert_eq!(disposals.get(), 0);
    view.draw(1203);
    assert_eq!(pop_wait.as_mut().poll(&mut cx), Poll::Ready(None));

    for timestamp in [1203, 1303, 1403] {
        view.draw(timestamp);
        assert!(view.runtime.tree().element_with_key(&key).is_some());
        assert_eq!(dispose_wait.as_mut().poll(&mut cx), Poll::Pending);
        assert_eq!(other_wait.as_mut().poll(&mut cx), Poll::Pending);
        assert_eq!(disposals.get(), 0);
        assert_eq!(wakes.0.load(Ordering::Relaxed), 1);
    }

    view.draw(2403);
    assert!(view.runtime.tree().element_with_key(&key).is_none());
    assert_eq!(disposals.get(), 1);
    assert_eq!(wakes.0.load(Ordering::Relaxed), 3);
    assert_eq!(dispose_wait.as_mut().poll(&mut cx), Poll::Ready(()));
    assert_eq!(other_wait.as_mut().poll(&mut cx), Poll::Ready(()));
    assert!(completed.is_complete());
    assert_eq!(pin!(completed.wait()).poll(&mut cx), Poll::Ready(()));
    view.draw(2600);
    assert_eq!(disposals.get(), 1);
}

#[test]
fn reusing_an_installed_route_value_keeps_each_presentation_completion_independent() {
    let nav = Navigator::new();
    let route = Route::new("/shared", Text::new("shared"));
    let (first, first_completed) = nav.push_with_result_and_completion::<()>(route);
    let installed = nav.current().unwrap();
    let (second, second_completed) = nav.push_with_result_and_completion::<()>(installed);
    assert_ne!(first.id(), second.id());
    assert!(!first_completed.is_complete());
    assert!(!second_completed.is_complete());

    nav.pop().unwrap();
    assert!(second.is_complete());
    assert!(second_completed.is_complete());
    assert!(!first.is_complete());
    assert!(!first_completed.is_complete());

    nav.pop().unwrap();
    assert!(first.is_complete());
    assert!(first_completed.is_complete());
}

#[test]
fn tapped_custom_page_route_builds_live_fade_and_scale_until_it_covers_home() {
    use incular_animation::{Curve, TweenValue};
    use incular_core::{
        InputEvent, Offset, PointerDeviceKind, PointerPhase, PointerSampleMetadata,
    };
    use incular_widgets::{Center, ColoredBox, GestureDetector, ScaleTransition, SizedBox};

    let navigator = Navigator::new();
    let callback_inputs = Rc::new(RefCell::new(Vec::new()));
    let route = |name: &str, child: Widget| {
        PageRouteBuilder::new(name, child)
            .transitions_builder({
                let callback_inputs = callback_inputs.clone();
                move |primary, secondary, child| {
                    callback_inputs
                        .borrow_mut()
                        .push((primary.clone(), secondary.clone()));
                    let scale = primary
                        .clone()
                        .curved(Curve::EaseInOut)
                        .drive(TweenValue::new(0.5, 1.0));
                    FadeTransition::from_animation(
                        primary.clone(),
                        ScaleTransition::from_animation(scale, child),
                    )
                }
            })
            .build()
    };
    let blue = Color::rgba(33, 150, 243, 255);
    let paints = |picture: &DisplayList, ink| {
        picture
            .expanded()
            .commands()
            .iter()
            .any(|command| match command {
                PaintCommand::Rect { color, .. } | PaintCommand::HardEdgeRect { color, .. } => {
                    *color == ink
                }
                _ => false,
            })
    };
    let green = Color::rgba(76, 175, 80, 255);
    let incoming = route(
        "/second",
        Center::new(Widget::box_(Size::new(200., 50.), green).with_key("page-two")).into(),
    );
    let home = Widget::from(
        GestureDetector::new(
            SizedBox::new()
                .width(200.)
                .height(50.)
                .child(ColoredBox::new(blue, Text::new("Navigate"))),
        )
        .on_tap({
            let navigator = navigator.clone();
            let incoming = RefCell::new(Some(incoming));
            move || {
                navigator.push(incoming.borrow_mut().take().expect("one tap"));
            }
        }),
    )
    .with_key("home-button");
    navigator.push(route("/", Center::new(home).into()));
    let mut mounted = Mounted::for_navigator(navigator);
    assert!(mounted.reading("Navigate"));
    assert!(
        mounted
            .runtime
            .tree()
            .element_with_key(&"page-two".into())
            .is_none()
    );

    for (offset, phase) in [(2, PointerPhase::Down), (3, PointerPhase::Up)] {
        let _ = mounted.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                kind: PointerDeviceKind::Touch,
                buttons: u32::from(phase == PointerPhase::Down),
                button: Some(1),
                sample: PointerSampleMetadata::default(),
                phase,
                position: Offset::new(400., 300.),
            },
            mounted.origin + Duration::from_millis(offset),
        );
    }
    let first = mounted.draw(4);
    assert!(paints(&first, blue));
    let incoming_key = "page-two".into();
    let page = mounted
        .runtime
        .tree()
        .element_with_key(&incoming_key)
        .unwrap();
    let (primary, secondary) = callback_inputs.borrow().last().unwrap().clone();
    assert_eq!(primary.value(), 0.);
    assert_eq!(secondary.value(), 0.);

    let picture = mounted.draw(54);
    let alpha = primary.value();
    assert!((alpha - 1. / 6.).abs() < 1e-6);
    assert!(picture.expanded().commands().iter().any(|command| matches!(
        command, PaintCommand::PushOpacity { alpha: opacity, .. } if (*opacity - (alpha * 255.).round() / 255.).abs() < 1e-6
    )));
    let x = |local| {
        mounted
            .runtime
            .tree()
            .element_local_to_global(page, local, None)
            .unwrap()
            .x
    };
    let scale = (x(Offset::new(200., 0.)) - x(Offset::ZERO)) / 200.;
    assert!((scale - (0.5 + Curve::EaseInOut.transform(alpha) * 0.5)).abs() < 1e-5);
    assert!((x(Offset::new(100., 0.)) - 400.).abs() < 1e-4);
    assert!(paints(&picture, blue) && paints(&picture, green));

    let settled = mounted.draw(305);
    assert!(paints(&settled, green) && !paints(&settled, blue));
    assert_eq!(primary.value(), 1.);
    assert!(!mounted.reading("Navigate"));
    assert_eq!(
        mounted.runtime.tree().element_with_key(&incoming_key),
        Some(page)
    );
}
