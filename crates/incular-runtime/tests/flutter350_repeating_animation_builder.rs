//! Mounted comparisons to Flutter's repeating_animation_builder_test.dart.
use incular_animation::{Animatable, Curve, CurveTween, IntTween, TweenSequence, TweenValue};
use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    Center, Directionality, RepeatMode, RepeatingAnimationBuilder, SizedBox, Text, Widget,
};
use std::{cell::RefCell, rc::Rc, time::Duration};

struct Fixture {
    runtime: Runtime,
    start: Instant,
}

impl Fixture {
    fn new(widget: impl Into<Widget>) -> Self {
        let mut fixture = Self {
            runtime: Runtime::new(widget.into()).unwrap(),
            start: Instant::now(),
        };
        fixture.frame(0);
        fixture
    }

    fn frame(&mut self, millis: u64) -> DisplayList {
        self.runtime
            .run_frame_at(
                Constraints::tight(Size::new(800., 600.)),
                self.start + Duration::from_millis(millis),
            )
            .unwrap()
            .0
    }

    fn update(&mut self, widget: impl Into<Widget>, millis: u64) {
        let root = self.runtime.tree().root().unwrap();
        self.runtime.schedule_update(root, widget.into()).unwrap();
        self.frame(millis);
    }
}

fn record<T: 'static>(
    values: &Rc<RefCell<Vec<T>>>,
    animatable: impl Animatable<T> + 'static,
    duration: u64,
) -> RepeatingAnimationBuilder<T> {
    let values = values.clone();
    RepeatingAnimationBuilder::new(
        animatable,
        Duration::from_millis(duration),
        move |_, value, _| {
            values.borrow_mut().push(value);
            Widget::box_(Size::new(10., 10.), Color::BLACK)
        },
    )
}

fn near(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 0.000_1,
        "{actual} vs {expected}"
    );
}

fn last<T: Copy>(values: &RefCell<Vec<T>>) -> T {
    *values.borrow().last().expect("the builder ran")
}

#[test]
fn continuous_repeat_matches_the_late_first_cycle_and_half_second_cycle() {
    let values = Rc::new(RefCell::new(Vec::new()));
    let mut animation = Fixture::new(record(&values, TweenValue::new(0_f32, 1.), 100));
    near(last(&values), 0.);
    animation.frame(99);
    near(last(&values), 0.99);
    animation.frame(150);
    near(last(&values), 0.5);
}

#[test]
fn reverse_reaches_the_maximum_and_then_flips_direction() {
    let values = Rc::new(RefCell::new(Vec::new()));
    let widget = record(&values, TweenValue::new(0_f32, 1.), 100).repeat_mode(RepeatMode::Reverse);
    let mut animation = Fixture::new(widget);
    for step in 1..=20 {
        animation.frame(step * 20);
    }
    let values = values.borrow();
    near(values[0], 0.);
    assert!(values.contains(&1.));
    assert!(
        values
            .windows(2)
            .any(|pair| pair[1] < pair[0] && pair[0] > 0.5 && pair[1] < 0.9)
    );
}

#[test]
fn pausing_keeps_the_latest_value_and_unpausing_continues_from_it() {
    let values = Rc::new(RefCell::new(Vec::new()));
    let build = |paused| record(&values, IntTween::new(0, 100), 1_000).paused(paused);
    let mut animation = Fixture::new(build(false));
    animation.frame(500);
    assert_eq!(values.borrow().as_slice(), &[0, 50]);
    animation.update(build(true), 500);
    let held = last(&values);
    animation.frame(2_500);
    assert_eq!(last(&values), held);
    animation.update(build(false), 2_500);
    animation.frame(2_900);
    assert!(last(&values) > held);
}

#[test]
fn equal_endpoints_still_invoke_the_builder_on_every_tick() {
    let values = Rc::new(RefCell::new(Vec::new()));
    let mut animation = Fixture::new(record(&values, IntTween::new(100, 100), 1_000));
    assert_eq!(last(&values), 100);
    let previous = values.borrow().len();
    animation.frame(16);
    let values = values.borrow();
    assert!(values.len() > previous);
    assert!(values.iter().all(|&v| v == 100));
}

#[test]
fn equal_sequence_endpoints_do_not_hide_intermediate_motion() {
    let values = Rc::new(RefCell::new(Vec::new()));
    let sequence = TweenSequence::new()
        .push(TweenValue::new(0_f32, 1.), 1.)
        .push(TweenValue::new(1_f32, 0.), 1.);
    let mut animation = Fixture::new(record(&values, sequence, 120));
    animation.frame(40);
    near(last(&values), 2. / 3.);
    animation.frame(80);
    near(last(&values), 2. / 3.);
    animation.frame(120);
    near(last(&values), 0.);
}

#[test]
fn the_passed_child_stays_the_same_mounted_text_after_a_tick() {
    let child = Widget::from(Text::new("Child")).with_key("repeat child");
    let received = Rc::new(RefCell::new(Vec::new()));
    let history = received.clone();
    let widget = RepeatingAnimationBuilder::new(
        TweenValue::new(0_f32, 1.),
        Duration::from_secs(1),
        move |_, _, passed| {
            history.borrow_mut().push(passed.clone());
            passed.unwrap()
        },
    )
    .child(child.clone());
    let scene = Directionality::new(TextDirection::Ltr, widget);
    let mut animation = Fixture::new(scene);
    let key = "repeat child".into();
    let id = animation.runtime.tree().element_with_key(&key).unwrap();
    let paint = animation.frame(20);
    assert_eq!(animation.runtime.tree().element_with_key(&key), Some(id));
    assert!(
        received
            .borrow()
            .iter()
            .all(|got| got.as_ref() == Some(&child))
    );
    assert!(paint.expanded().commands().iter().any(|command| matches!(
        command, PaintCommand::GlyphRun { run, .. } if run.glyphs.len() == 5
    )));
}

#[test]
fn a_curve_only_animatable_moves_and_then_restarts() {
    let values = Rc::new(RefCell::new(Vec::new()));
    let mut animation = Fixture::new(record(&values, CurveTween(Curve::EaseIn), 100));
    near(last(&values), 0.);
    animation.frame(50);
    assert!(last(&values) > 0.);
    animation.frame(99);
    assert!(last(&values) > 0.9);
    animation.frame(109);
    assert!(last(&values) < 0.2);
}

#[test]
fn a_zero_area_repeating_builder_keeps_zero_geometry() {
    let values = Rc::new(RefCell::new(Vec::new()));
    let repeat = Widget::from(record(&values, CurveTween(Curve::EaseIn), 100)).with_key("zero");
    let scene = Center::new(SizedBox::new().width(0.).height(0.).child(repeat));
    let mut animation = Fixture::new(scene);
    for millis in [0, 18, 36] {
        animation.frame(millis);
        let tree = animation.runtime.tree();
        let id = tree.element_with_key(&"zero".into()).unwrap();
        assert_eq!(tree.element_bounds(id).unwrap().size, Size::ZERO);
    }
}
