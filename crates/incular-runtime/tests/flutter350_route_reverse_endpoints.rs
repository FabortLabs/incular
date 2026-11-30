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
