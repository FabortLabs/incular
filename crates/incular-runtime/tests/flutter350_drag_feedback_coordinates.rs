//! Mounted feedback coordinates follow the pointer in its actual overlay.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerDeviceKind, PointerPhase, Size};
use incular_navigation::Overlay;
use incular_runtime::Runtime;
use incular_widgets::{
    Align, Column, Directionality, DragDropContext, DragTarget, Draggable, Positioned, Stack,
    Transform, Widget, internal::Key,
};

#[derive(Clone, Copy)]
enum Scene {
    Offset(f32),
    Scaled,
    RotatedInView,
    RotatedAtFlutterViewportEdge,
}

struct Host {
    runtime: Runtime,
    time: Instant,
    starts: Rc<Cell<u32>>,
    drops: Rc<Cell<u32>>,
}
impl Host {
    fn mount(scene: Scene) -> Self {
        let starts = Rc::new(Cell::new(0));
        let drops = Rc::new(Cell::new(0));
        let context = DragDropContext::new();
        let source = Draggable::new(context.clone(), 42, shape("source", 84., 14.))
            .feedback_widget(shape("feedback", 112., 14.))
            .on_start({
                let starts = starts.clone();
                move |_| starts.set(starts.get() + 1)
            });
        let base: Widget = if matches!(scene, Scene::Offset(_)) {
            let target = DragTarget::new(context, shape("target", 84., 100.))
                .on_drop({
                    let drops = drops.clone();
                    move |_| drops.set(drops.get() + 1)
                })
                .on_accept_with_details({
                    let drops = drops.clone();
                    move |_, _| drops.set(drops.get() + 1)
                });
            Column::new([Widget::from(source), Widget::from(target)])
                .text_direction(TextDirection::Ltr)
                .into()
        } else {
            Align::new(Alignment::TOP_LEFT, source).into()
        };
        let overlay = Overlay::wrap(base).with_key("overlay");
        let root: Widget = match scene {
            Scene::Offset(offset) => Stack::new([Positioned::new(overlay)
                .left(offset)
                .top(offset)
                .right(0.)
                .bottom(0.)])
            .into(),
            Scene::Scaled => Transform::scale(0.5, overlay).into(),
            Scene::RotatedInView => {
                let rotation = incular_core::Transform::translation(Offset::new(400., 550.))
                    .then(incular_core::Transform::rotation(1.))
                    .then(incular_core::Transform::translation(Offset::new(
                        -400., -300.,
                    )));
                Transform::new(rotation, overlay).into()
            }
            Scene::RotatedAtFlutterViewportEdge => Transform::rotation(1., overlay).into(),
        };
        let mut host = Self {
            runtime: Runtime::new(Directionality::new(TextDirection::Ltr, root).into()).unwrap(),
            time: Instant::now(),
            starts,
            drops,
        };
        host.frame();
        host
    }

    fn frame(&mut self) {
        self.runtime
            .run_frame_at(Constraints::tight(Size::new(800., 600.)), self.time)
            .unwrap();
        self.time += Duration::from_millis(16);
    }

    fn send(&mut self, phase: PointerPhase, position: Offset) {
        let _ = self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                kind: PointerDeviceKind::Touch,
                phase,
                position,
                buttons: u32::from(!matches!(phase, PointerPhase::Up | PointerPhase::Cancel)),
                button: None,
                sample: Default::default(),
            },
            self.time,
        );
        self.frame();
    }

    fn project(&self, key: &str, local: Offset) -> Option<Offset> {
        let tree = self.runtime.tree();
        let element = tree.element_with_key(&Key::from(key))?;
        Some(tree.element_local_to_global(element, local, None).unwrap())
    }
}

fn shape(key: &'static str, width: f32, height: f32) -> Widget {
    Widget::box_(Size::new(width, height), Color::BLACK).with_key(key)
}

fn exercise_positioned_overlay(offset: f32) {
    let mut host = Host::mount(Scene::Offset(offset));
    let original = host.project("source", Offset::ZERO).unwrap();
    let start = host.project("source", Offset::new(42., 7.)).unwrap();
    let end = host.project("target", Offset::new(84., 100.)).unwrap();
    assert_eq!(
        host.project("overlay", Offset::ZERO),
        Some(Offset::new(offset, offset))
    );
    assert!(host.project("feedback", Offset::ZERO).is_none());
    assert_eq!(host.starts.get(), 0);
    host.send(PointerPhase::Down, start);
    assert_eq!(host.starts.get(), 1);
    assert_eq!(host.project("feedback", Offset::ZERO), Some(original));
    host.send(PointerPhase::Move, end);
    assert_eq!(host.drops.get(), 0);
    assert_eq!(host.starts.get(), 1);
    assert_eq!(
        host.project("feedback", Offset::ZERO),
        Some(original + (end - start))
    );
    host.send(PointerPhase::Up, end);
    assert!(host.project("feedback", Offset::ZERO).is_none());
}

#[test]
fn the_child_anchor_tracks_feedback_in_the_global_overlay() {
    exercise_positioned_overlay(0.);
}

#[test]
fn the_child_anchor_tracks_feedback_in_an_offset_overlay() {
    exercise_positioned_overlay(100.);
}

fn expect_near(actual: Option<Offset>, expected: Offset) {
    let actual = actual.expect("feedback mounted");
    assert!(
        (actual.x - expected.x).abs() < 0.0001 && (actual.y - expected.y).abs() < 0.0001,
        "{actual:?} expected {expected:?}"
    );
}

fn moving_from_the_transformed_top_left(scene: Scene) {
    let mut host = Host::mount(scene);
    let start = host.project("source", Offset::ZERO).unwrap();
    assert_eq!(host.project("overlay", Offset::ZERO), Some(start));
    assert!(host.project("feedback", Offset::ZERO).is_none());
    let outside = host.project("source", Offset::new(-0.01, -0.01)).unwrap();
    host.send(PointerPhase::Down, outside);
    assert_eq!(
        host.starts.get(),
        0,
        "the inclusive corner must not expand the hit box"
    );
    host.send(PointerPhase::Up, outside);
    let tree = host.runtime.tree();
    let source = tree.element_with_key(&Key::from("source")).unwrap();
    let projected_back = tree.element_global_to_local(source, start, None).unwrap();
    let near = host.project("source", Offset::new(0.01, 0.01)).unwrap();
    let corner_hit = tree.hit_test(start);
    let inside_hit = tree.hit_test(near);
    host.send(PointerPhase::Down, start);
    assert_eq!(
        host.starts.get(),
        1,
        "pointer at {start:?}, inverse {projected_back:?}, hit {corner_hit:?}, nearby inside hit {inside_hit:?}"
    );
    let end = start + Offset::new(100., 100.);
    host.send(PointerPhase::Move, end);
    expect_near(host.project("feedback", Offset::ZERO), end);
    host.send(PointerPhase::Up, end);
    assert!(host.project("feedback", Offset::ZERO).is_none());
}

#[test]
fn a_scaled_overlay_paints_feedback_at_the_pointer() {
    moving_from_the_transformed_top_left(Scene::Scaled);
}

#[test]
fn a_rotated_overlay_paints_feedback_at_the_pointer() {
    moving_from_the_transformed_top_left(Scene::RotatedInView);
}

#[test]
fn an_outside_view_corner_does_not_start_a_drag_even_with_a_rotated_source() {
    let mut host = Host::mount(Scene::RotatedAtFlutterViewportEdge);
    let start = host.project("source", Offset::ZERO).unwrap();
    assert_eq!(host.project("overlay", Offset::ZERO), Some(start));
    assert!(
        (start.x - 436.32037).abs() < 0.001 && (start.y + 198.67908).abs() < 0.001,
        "{start:?}"
    );
    assert!(start.y < 0.);
    let end = start + Offset::new(100., 100.);
    for (phase, position) in [
        (PointerPhase::Down, start),
        (PointerPhase::Move, end),
        (PointerPhase::Up, end),
    ] {
        host.send(phase, position);
        assert_eq!(host.starts.get(), 0);
        assert!(host.project("feedback", Offset::ZERO).is_none());
    }
    host.runtime.tree().verify_invariants().unwrap();
}

#[test]
fn the_default_child_anchor_uses_local_coordinates_in_a_scaled_overlay() {
    let mut host = Host::mount(Scene::Scaled);
    let top_left = host.project("source", Offset::ZERO).unwrap();
    let center = host.project("source", Offset::new(42., 7.)).unwrap();
    host.send(PointerPhase::Down, center);
    expect_near(host.project("feedback", Offset::ZERO), top_left);
    // Feedback paints in the same 0.5x overlay, not an untransformed layer.
    expect_near(
        host.project("feedback", Offset::new(112., 14.)),
        top_left + Offset::new(56., 7.),
    );
    host.send(PointerPhase::Up, center);
    assert!(host.project("feedback", Offset::ZERO).is_none());
}

#[test]
fn a_custom_anchor_runs_once_before_drag_started_and_places_payloadless_feedback() {
    for delayed in [false, true] {
        let context = DragDropContext::<i32>::new();
        let events = Rc::new(std::cell::RefCell::new(Vec::new()));
        let press = Offset::new(42., 7.);
        let custom = if delayed {
            Offset::new(8., 3.)
        } else {
            Offset::ZERO
        };
        let anchor = {
            let events = events.clone();
            move |context: &incular_widgets::BuildContext<'_>, view, local| {
                assert_eq!(context.text_direction(), Some(TextDirection::Ltr));
                assert_eq!(view, press);
                assert_eq!(local, press);
                events.borrow_mut().push("anchor");
                custom
            }
        };
        let started = {
            let events = events.clone();
            move || events.borrow_mut().push("start")
        };
        let source = shape("source", 84., 14.);
        let feedback = shape("feedback", 112., 14.);
        let source: Widget = if delayed {
            incular_widgets::LongPressDraggable::without_data(context.clone(), source)
                .feedback_widget(feedback)
                .drag_anchor_with(anchor)
                .on_drag_started(started)
                .into()
        } else {
            Draggable::without_data(context.clone(), source)
                .feedback_widget(feedback)
                .drag_anchor_with(anchor)
                .on_drag_started(started)
                .into()
        };
        let root = Overlay::wrap(Align::new(Alignment::TOP_LEFT, source));
        let mut host = Host {
            runtime: Runtime::new(Directionality::new(TextDirection::Ltr, root).into()).unwrap(),
            time: Instant::now(),
            starts: Rc::default(),
            drops: Rc::default(),
        };
        host.frame();
        let down = host.time;
        assert!(events.borrow().is_empty());
        host.send(PointerPhase::Down, press);
        if delayed {
            assert!(events.borrow().is_empty());
            assert!(host.project("feedback", Offset::ZERO).is_none());
            host.time = down + Duration::from_millis(500);
            host.frame();
        }
        assert_eq!(*events.borrow(), ["anchor", "start"]);
        assert!(context.is_dragging());
        assert_eq!(host.project("feedback", Offset::ZERO), Some(press - custom));
        let next = press + Offset::new(100., 100.);
        host.send(PointerPhase::Move, next);
        assert_eq!(host.project("feedback", Offset::ZERO), Some(next - custom));
        host.send(PointerPhase::Up, next);
        assert!(!context.is_dragging());
        assert!(host.project("feedback", Offset::ZERO).is_none());
        assert_eq!(*events.borrow(), ["anchor", "start"]);
    }
}
