//! Pinned Flutter drag-and-drop behavior when taps compete with a drag.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerDeviceKind, PointerPhase, Size};
use incular_runtime::Runtime;
use incular_widgets::{Center, LongPressDraggable};
use incular_widgets::{
    Column, DragDropContext, DragTarget, Draggable, GestureDetector, HitTestBehavior,
    IgnorePointer, Stack, Widget, internal::Key,
};

#[derive(Clone, Copy)]
enum Scene {
    TargetOverButton,
    TappableSource,
    PlainSource,
}

type Events = Rc<RefCell<Vec<&'static str>>>;

struct Host {
    runtime: Runtime,
    events: Events,
    clock: Instant,
}

impl Host {
    fn mount(scene: Scene) -> Self {
        let context = DragDropContext::new();
        let events = Events::default();
        let shape = |key, height| Widget::box_(Size::new(84., height), Color::BLACK).with_key(key);
        let button = |child| {
            let events = events.clone();
            Widget::from(
                GestureDetector::new(child)
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap(move || {
                        events.borrow_mut().push("tap");
                    }),
            )
        };
        let source = if matches!(scene, Scene::TappableSource) {
            button(shape("button", 14.))
        } else {
            shape("source", 14.)
        };
        let source =
            Draggable::new(context.clone(), 1, source).feedback(move |_| shape("feedback", 14.));
        let target: Widget = if matches!(scene, Scene::TargetOverButton) {
            IgnorePointer::new(shape("target", 14.)).into()
        } else {
            shape("target", 100.)
        };
        let target = DragTarget::new(context, target)
            .on_drop({
                let events = events.clone();
                move |value| {
                    assert_eq!(value, 1);
                    events.borrow_mut().push("drop");
                }
            })
            .on_accept_with_details({
                let events = events.clone();
                move |value, _| {
                    assert_eq!(value, 1);
                    events.borrow_mut().push("details");
                }
            });
        let target: Widget = if matches!(scene, Scene::TargetOverButton) {
            Stack::new([button(shape("button", 14.)), target.into()]).into()
        } else {
            target.into()
        };
        let root = Column::new([source.into(), target]).text_direction(TextDirection::Ltr);
        Self::from_root(root.into(), events)
    }

    fn from_root(root: Widget, events: Events) -> Self {
        let mut host = Self {
            runtime: Runtime::new(root).unwrap(),
            events,
            clock: Instant::now(),
        };
        host.frame();
        host
    }

    fn frame(&mut self) {
        self.runtime
            .run_frame_at(Constraints::tight(Size::new(800., 600.)), self.clock)
            .unwrap();
        self.clock += Duration::from_millis(16);
    }

    fn point(&self, key: &str) -> Option<Offset> {
        let tree = self.runtime.tree();
        let rect = tree.element_bounds(tree.element_with_key(&Key::from(key))?)?;
        Some(rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.))
    }

    fn pointer(&mut self, pointer: u64, phase: PointerPhase, point: Offset) {
        let _ = self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer,
                device: 1,
                position: point,
                kind: PointerDeviceKind::Touch,
                phase,
                buttons: u32::from(!matches!(phase, PointerPhase::Up | PointerPhase::Cancel)),
                button: None,
                sample: Default::default(),
            },
            self.clock,
        );
        self.frame();
    }

    fn tap(&mut self, id: u64, point: Offset) {
        self.pointer(id, PointerPhase::Down, point);
        self.pointer(id, PointerPhase::Up, point);
    }

    fn take(&self) -> Vec<&'static str> {
        std::mem::take(&mut *self.events.borrow_mut())
    }
}

#[test]
fn translucent_drag_target_over_a_button_receives_drops_but_does_not_steal_taps() {
    let mut host = Host::mount(Scene::TargetOverButton);
    let source = host.point("source").unwrap();
    let button = host.point("button").unwrap();
    let target = host.point("target").unwrap();
    assert!(host.point("feedback").is_none());
    assert!(host.take().is_empty());
    assert_eq!(button, target);
    for point in [button, target] {
        host.tap(1, point);
        assert_eq!(host.take(), ["tap"]);
    }
    for simultaneous in [false, true] {
        host.pointer(1, PointerPhase::Down, source);
        host.pointer(1, PointerPhase::Move, target);
        assert!(host.take().is_empty());
        if simultaneous {
            host.tap(2, button);
            host.tap(3, target);
        }
        host.pointer(1, PointerPhase::Up, target);
        assert_eq!(
            host.take().as_slice(),
            if simultaneous {
                &["tap", "tap", "drop", "details"][..]
            } else {
                &["drop", "details"][..]
            }
        );
    }
}

#[test]
fn a_tappable_source_taps_on_release_or_drops_after_moving_but_never_both() {
    let mut host = Host::mount(Scene::TappableSource);
    let source = host.point("button").unwrap();
    let target = host.point("target").unwrap();
    assert!(host.take().is_empty());
    host.tap(1, source);
    assert_eq!(host.take(), ["tap"]);

    host.pointer(2, PointerPhase::Down, source);
    host.pointer(2, PointerPhase::Move, target);
    assert!(host.take().is_empty());
    host.pointer(2, PointerPhase::Up, target);
    assert_eq!(host.take(), ["drop", "details"]);
}

#[test]
fn a_regular_draggable_still_drops_after_a_twenty_second_hold() {
    let mut host = Host::mount(Scene::PlainSource);
    let source = host.point("source").unwrap();
    let target = host.point("target").unwrap();
    assert!(host.take().is_empty());
    host.tap(1, source);
    assert!(host.take().is_empty());

    host.pointer(2, PointerPhase::Down, source);
    host.clock += Duration::from_secs(20);
    host.frame();
    host.pointer(2, PointerPhase::Move, target);
    assert!(host.take().is_empty());
    host.pointer(2, PointerPhase::Up, target);
    assert_eq!(host.take(), ["drop", "details"]);
}

#[test]
fn a_drag_without_data_can_enter_and_drop_without_emitting_typed_target_callbacks() {
    for accepted in [true, false] {
        let context = DragDropContext::<i32>::new();
        let events = Events::default();
        let end = Rc::new(RefCell::new(Vec::new()));
        let history = Rc::new(RefCell::new(Vec::new()));
        let departures = Rc::new(RefCell::new(Vec::new()));
        let shape = |key, height| Widget::box_(Size::new(80., height), Color::BLACK).with_key(key);
        let source = Draggable::without_data(context.clone(), shape("source", 20.))
            .feedback_widget(shape("feedback", 20.))
            .on_drag_end({
                let end = end.clone();
                move |details| end.borrow_mut().push(details.was_accepted)
            });
        let mut target = DragTarget::nullable_builder(context.clone(), {
            let history = history.clone();
            move |candidates, rejected| {
                history.borrow_mut().push((candidates, rejected));
                shape("target", 100.)
            }
        })
        .on_leave_optional({
            let departures = departures.clone();
            move |data| departures.borrow_mut().push(data)
        })
        .on_update({
            let events = events.clone();
            move |_, _| events.borrow_mut().push("move")
        })
        .on_drop({
            let events = events.clone();
            move |_| events.borrow_mut().push("drop")
        })
        .on_accept_with_details({
            let events = events.clone();
            move |_, _| events.borrow_mut().push("details")
        });
        if !accepted {
            target = target.on_will_accept_optional(|data| {
                assert_eq!(data, None);
                false
            });
        }
        let root = Column::new([Widget::from(source), Widget::from(target)])
            .text_direction(TextDirection::Ltr);
        let mut host = Host::from_root(root.into(), events);
        let source = host.point("source").unwrap();
        let target = host.point("target").unwrap();
        let empty = (Vec::new(), Vec::new());
        let hovering = if accepted {
            (vec![None], Vec::new())
        } else {
            (Vec::new(), vec![None])
        };
        assert_eq!(history.borrow().last(), Some(&empty));
        assert!(host.point("feedback").is_none());
        assert!(host.take().is_empty());

        host.pointer(1, PointerPhase::Down, source);
        assert!(host.point("feedback").is_some());
        assert!(context.is_dragging());
        assert!(host.take().is_empty());
        host.pointer(1, PointerPhase::Move, target);
        assert_eq!(history.borrow().last(), Some(&hovering));
        assert!(host.take().is_empty());

        host.pointer(1, PointerPhase::Move, Offset::new(10., 200.));
        assert_eq!(history.borrow().last(), Some(&empty));
        assert_eq!(*departures.borrow(), [None]);
        host.pointer(1, PointerPhase::Move, target);
        assert_eq!(history.borrow().last(), Some(&hovering));
        host.pointer(1, PointerPhase::Up, target);
        assert_eq!(history.borrow().last(), Some(&empty));
        assert_eq!(*end.borrow(), [accepted]);
        assert!(host.take().is_empty());
        assert!(host.point("feedback").is_none());
        assert!(!context.is_dragging());
    }
}

#[test]
fn a_parent_tap_recognizer_does_not_disrupt_another_contacts_active_drag() {
    use incular_widgets::SizedBox;

    let events = Events::default();
    let context = DragDropContext::<i32>::new();
    let source = Draggable::without_data(
        context.clone(),
        SizedBox::expand().child(Widget::box_(Size::new(800., 600.), Color::WHITE)),
    )
    .feedback_widget(Widget::box_(Size::new(100., 100.), Color::BLACK).with_key("feedback"));
    let root = GestureDetector::new(source).on_tap({
        let events = events.clone();
        move || events.borrow_mut().push("tap")
    });
    let mut host = Host::from_root(root.into(), events);
    let first = Offset::new(10., 10.);
    let second = Offset::new(10., 20.);
    host.pointer(1, PointerPhase::Down, first);
    host.pointer(2, PointerPhase::Down, second);
    host.pointer(1, PointerPhase::Move, first + Offset::new(100., 0.));
    assert!(context.is_dragging());
    assert!(host.point("feedback").is_some());
    host.pointer(2, PointerPhase::Up, second);
    assert!(context.is_dragging());
    host.pointer(1, PointerPhase::Up, first + Offset::new(100., 0.));
    assert!(!context.is_dragging());
    assert!(host.point("feedback").is_none());
    host.runtime.tree().verify_invariants().unwrap();
}

#[test]
fn a_parent_tap_still_runs_above_a_long_press_draggable_that_carries_no_data() {
    let events = Events::default();
    let context = DragDropContext::<i32>::new();
    let source = LongPressDraggable::without_data(
        context.clone(),
        Widget::box_(Size::new(14., 14.), Color::WHITE).with_key("source"),
    )
    .feedback_widget(Widget::box_(Size::new(80., 14.), Color::BLACK).with_key("feedback"));
    let root = Center::new(GestureDetector::new(source).on_tap({
        let events = events.clone();
        move || events.borrow_mut().push("tap")
    }));
    let mut host = Host::from_root(root.into(), events);
    let source = host.point("source").unwrap();
    assert!(host.take().is_empty());
    host.tap(1, source);
    assert_eq!(host.take(), ["tap"]);
    assert!(!context.is_dragging());
    assert!(host.point("feedback").is_none());
}
