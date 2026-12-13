//! Flutter 3.50.0 draggable routing across incompatible targets and scroll axes.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Axis, Constraints, EdgeInsets, TextDirection};
use incular_core::{
    Color, DragStartBehavior, InputEvent, Offset, PointerDeviceKind, PointerPhase, Rect, Size,
};
use incular_runtime::Runtime;
use incular_widgets::{
    Column, Directionality, DragDropContext, DragTarget, Draggable, IgnorePointer, ListView,
    LongPressDraggable, ScrollController, Stack, Widget, internal::Key,
};

struct Host {
    runtime: Runtime,
    now: Instant,
}
impl Host {
    fn mount(root: impl Into<Widget>) -> Self {
        let mut host = Self {
            runtime: Runtime::new(Directionality::new(TextDirection::Ltr, root).into()).unwrap(),
            now: Instant::now(),
        };
        host.frame();
        host
    }
    fn frame(&mut self) {
        self.runtime
            .run_frame_at(Constraints::tight(Size::new(800., 600.)), self.now)
            .unwrap();
        self.now += Duration::from_millis(16);
    }
    fn send(&mut self, phase: PointerPhase, point: Offset) {
        let _ = self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                phase,
                position: point,
                pointer: 1,
                device: 1,
                kind: PointerDeviceKind::Touch,
                buttons: u32::from(!matches!(phase, PointerPhase::Up | PointerPhase::Cancel)),
                button: None,
                sample: Default::default(),
            },
            self.now,
        );
        self.frame();
    }
    fn bounds(&self, key: &str) -> Option<Rect> {
        let tree = self.runtime.tree();
        tree.element_bounds(tree.element_with_key(&Key::from(key))?)
    }
    fn center(&self, key: &str) -> Offset {
        let rect = self.bounds(key).unwrap();
        rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.)
    }
}

fn shape(key: &'static str, width: f32, height: f32) -> Widget {
    Widget::box_(Size::new(width, height), Color::WHITE).with_key(key)
}

#[test]
fn drag_targets_of_another_payload_type_do_not_block_the_matching_target() {
    type Delivery<T> = Rc<RefCell<Vec<(T, Option<Offset>)>>>;
    fn target<T: Copy + 'static>(
        context: &DragDropContext<T>,
        deliveries: &Delivery<T>,
        name: &'static str,
    ) -> Widget {
        DragTarget::new(context.clone(), IgnorePointer::new(shape(name, 98., 100.)))
            .on_drop({
                let deliveries = deliveries.clone();
                move |data| deliveries.borrow_mut().push((data, None))
            })
            .on_accept_with_details({
                let deliveries = deliveries.clone();
                move |data, offset| deliveries.borrow_mut().push((data, Some(offset)))
            })
            .into()
    }
    let integers = DragDropContext::<i32>::new();
    let doubles = DragDropContext::<f64>::new();
    let int_log = Delivery::default();
    let double_log = Delivery::default();
    let int_source = Draggable::new(integers.clone(), 1, shape("int source", 126., 14.))
        .feedback_widget(shape("int feedback", 154., 14.));
    let double_source = Draggable::new(doubles.clone(), 1., shape("double source", 168., 14.))
        .feedback_widget(shape("double feedback", 196., 14.));
    let targets = Stack::new([
        target(&integers, &int_log, "int target"),
        target(&doubles, &double_log, "double target"),
    ]);
    let mut host = Host::mount(
        Column::new([
            int_source.into(),
            double_source.into(),
            Widget::from(targets),
        ])
        .text_direction(TextDirection::Ltr),
    );
    let point = host.center("int target");
    assert_eq!(point, host.center("double target"));
    for (int, src, feedback, excluded) in [
        (false, "double source", "double feedback", "int feedback"),
        (true, "int source", "int feedback", "double feedback"),
    ] {
        assert!(int_log.borrow().is_empty() && double_log.borrow().is_empty());
        assert!(host.bounds(feedback).is_none() && host.bounds(excluded).is_none());
        host.send(PointerPhase::Down, host.center(src));
        assert!(host.bounds(feedback).is_some() && host.bounds(excluded).is_none());
        host.send(PointerPhase::Move, point);
        assert!(host.bounds(feedback).is_some() && host.bounds(excluded).is_none());
        assert!(int_log.borrow().is_empty() && double_log.borrow().is_empty());
        host.send(PointerPhase::Up, point);
        assert!(host.bounds(feedback).is_none() && host.bounds(excluded).is_none());
        if int {
            assert_eq!(
                *int_log.borrow(),
                [(1, None), (1, Some(Offset::new(337., 71.)))]
            );
            assert!(double_log.borrow().is_empty());
        } else {
            assert_eq!(
                *double_log.borrow(),
                [(1., None), (1., Some(Offset::new(316., 71.)))]
            );
            assert!(int_log.borrow().is_empty());
            double_log.borrow_mut().clear();
        }
    }
}

fn exercise_affinity(axis: Axis) {
    let context = DragDropContext::new();
    let log = Rc::new(RefCell::new(Vec::new()));
    let controller = ScrollController::new();
    let dimension = |key, extent| match axis {
        Axis::Horizontal => shape(key, extent, 600.),
        Axis::Vertical => shape(key, 800., extent),
    };
    let target = DragTarget::new(context.clone(), dimension("target", 14.))
        .on_drop({
            let log = log.clone();
            move |value| log.borrow_mut().push(Some(value))
        })
        .on_accept_with_details({
            let log = log.clone();
            move |_, _| log.borrow_mut().push(None)
        });
    let draggable = |name, value, affinity| {
        Draggable::new(context.clone(), value, dimension(name, 14.))
            .affinity(affinity)
            .feedback_widget(shape("feedback", 112., 14.))
            .into()
    };
    let mut children = vec![
        Widget::from(target),
        dimension("gap", 400.),
        draggable("H", 1, Axis::Horizontal),
        draggable("V", 2, Axis::Vertical),
    ];
    children.extend((0..4).map(|index| {
        let name = ["tail 1", "tail 2", "tail 3", "tail 4"][index];
        dimension(name, 500.)
    }));
    let list = ListView::new(children)
        .scroll_direction(axis)
        .drag_start_behavior(DragStartBehavior::Down)
        .padding(EdgeInsets::ZERO)
        .controller(controller.clone());
    let mut host = Host::mount(list);
    let (matching, across) = match axis {
        Axis::Horizontal => (("H", 1), ("V", 2)),
        Axis::Vertical => (("V", 2), ("H", 1)),
    };
    let target = host.center("target");
    let cross_end = |rect: Rect| {
        rect.origin
            + match axis {
                Axis::Horizontal => Offset::new(0., rect.size.height),
                Axis::Vertical => Offset::new(rect.size.width, 0.),
            }
    };
    for (source, value, cross_first) in [
        (matching.0, matching.1, false),
        (across.0, across.1, true),
        (matching.0, matching.1, true),
    ] {
        let rect = host.bounds(source).unwrap();
        let start = if cross_first {
            rect.origin
        } else {
            host.center(source)
        };
        host.send(PointerPhase::Down, start);
        if cross_first {
            host.send(PointerPhase::Move, cross_end(rect));
        }
        host.send(PointerPhase::Move, target);
        assert!(log.borrow().is_empty());
        host.send(PointerPhase::Up, target);
        assert_eq!(
            *log.borrow(),
            [Some(value), None],
            "{axis:?} scrolling, source {source}, cross_first={cross_first}, start={start:?}, scroll {}, target={:?}",
            controller.offset(),
            host.bounds("target")
        );
        log.borrow_mut().clear();
        assert_eq!(controller.offset(), 0.);
        assert_eq!(host.center("target"), target);
    }
    host.send(PointerPhase::Down, host.center(across.0));
    host.send(PointerPhase::Move, target);
    host.send(PointerPhase::Up, target);
    assert!(log.borrow().is_empty());
    assert!(controller.offset() > 14.);
    if let Some(bounds) = host.bounds("target") {
        match axis {
            Axis::Horizontal => assert!(bounds.origin.x + bounds.size.width <= 0.),
            Axis::Vertical => assert!(bounds.origin.y + bounds.size.height <= 0.),
        }
    }
}

#[test]
fn draggable_affinity_competes_with_vertical_scrolling_on_the_correct_axis() {
    exercise_affinity(Axis::Vertical);
}

#[test]
fn draggable_affinity_competes_with_horizontal_scrolling_on_the_correct_axis() {
    exercise_affinity(Axis::Horizontal);
}

#[test]
fn a_held_long_press_draggable_drops_then_ends_and_completes_once() {
    #[derive(Debug, PartialEq)]
    enum Event {
        Drop(i32),
        Details(i32, Offset),
        End(bool, Offset, Offset),
        Completed,
    }

    let context = DragDropContext::new();
    let events = Rc::<RefCell<Vec<Event>>>::default();
    let source = LongPressDraggable::new(context.clone(), 1, shape("source", 84., 14.))
        .feedback_widget(shape("feedback", 112., 14.))
        .on_drag_end({
            let events = events.clone();
            move |details| {
                events.borrow_mut().push(Event::End(
                    details.was_accepted,
                    details.velocity.pixels_per_second,
                    details.offset,
                ))
            }
        })
        .on_drag_completed({
            let events = events.clone();
            move || events.borrow_mut().push(Event::Completed)
        });
    let target = DragTarget::new(context, shape("target", 84., 100.))
        .on_drop({
            let events = events.clone();
            move |data| events.borrow_mut().push(Event::Drop(data))
        })
        .on_accept_with_details({
            let events = events.clone();
            move |data, offset| events.borrow_mut().push(Event::Details(data, offset))
        });
    let mut host = Host::mount(
        Column::new([Widget::from(source), Widget::from(target)])
            .text_direction(TextDirection::Ltr),
    );
    let start = host.center("source");
    let end = host.center("target");
    let down = host.now;
    assert!(host.bounds("feedback").is_none() && events.borrow().is_empty());
    host.send(PointerPhase::Down, start);
    assert!(host.bounds("feedback").is_none() && events.borrow().is_empty());
    host.now = down + Duration::from_millis(499);
    host.frame();
    assert!(host.bounds("feedback").is_none() && events.borrow().is_empty());
    host.now = down + Duration::from_millis(500);
    host.frame();
    assert!(host.bounds("feedback").is_some() && events.borrow().is_empty());
    host.send(PointerPhase::Move, end);
    assert!(host.bounds("feedback").is_some() && events.borrow().is_empty());
    host.send(PointerPhase::Up, end);
    assert!(host.bounds("feedback").is_none());
    assert!(host.bounds("source").is_some() && host.bounds("target").is_some());
    let offset = Offset::new(358., 57.);
    assert_eq!(
        *events.borrow(),
        [
            Event::Drop(1),
            Event::Details(1, offset),
            Event::End(true, Offset::ZERO, offset),
            Event::Completed,
        ]
    );
}
