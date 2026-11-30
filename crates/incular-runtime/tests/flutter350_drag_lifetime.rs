//! The captured contact and its feedback may have different lifetimes.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerDeviceKind, PointerPhase, Size};
use incular_navigation::Overlay;
use incular_runtime::Runtime;
use incular_widgets::{
    Align, Column, Directionality, DragDropContext, DragTarget, Draggable, GestureDetector, Widget,
    internal::Key,
};

struct Host {
    runtime: Runtime,
    now: Instant,
}

impl Host {
    fn mount(widget: Widget) -> Self {
        let mut host = Self {
            runtime: Runtime::new(Directionality::new(TextDirection::Ltr, widget).into()).unwrap(),
            now: Instant::now(),
        };
        host.frame();
        host
    }

    fn frame(&mut self) {
        self.runtime
            .run_frame_at(Constraints::tight(Size::new(800., 600.)), self.now)
            .unwrap();
        self.runtime.tree().verify_invariants().unwrap();
        self.now += Duration::from_millis(16);
    }

    fn pointer(&mut self, phase: PointerPhase, position: Offset) {
        let _ = self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                position,
                phase,
                kind: PointerDeviceKind::Touch,
                buttons: u32::from(!matches!(phase, PointerPhase::Up | PointerPhase::Cancel)),
                button: None,
                sample: Default::default(),
            },
            self.now,
        );
        self.frame();
    }

    fn point(&self, key: &str, local: Offset) -> Option<Offset> {
        let tree = self.runtime.tree();
        let element = tree.element_with_key(&Key::from(key))?;
        Some(tree.element_local_to_global(element, local, None).unwrap())
    }
}

fn shape(key: &'static str, width: f32, height: f32) -> Widget {
    Widget::box_(Size::new(width, height), Color::BLACK).with_key(key)
}

#[test]
fn tearing_down_a_pending_drag_recognizer_leaves_no_stale_tap_or_contact() {
    let context = DragDropContext::<i32>::new();
    let mounted = Rc::new(Cell::new(0_u64));
    let taps = Rc::new(Cell::new(0));
    let source = Draggable::without_data(context.clone(), shape("source", 800., 600.))
        .feedback_widget(shape("feedback", 100., 100.));
    let with_overlay = Overlay::wrap(GestureDetector::new(source).on_tap({
        let taps = taps.clone();
        move || taps.set(taps.get() + 1)
    }));
    let root = Widget::stateful_builder(mounted.clone(), {
        let mounted = mounted.clone();
        move |_| {
            if mounted.get() == 0 {
                with_overlay.clone()
            } else {
                shape("replacement", 800., 600.)
            }
        }
    });
    let mut host = Host::mount(root);
    let press = Offset::new(10., 10.);
    host.pointer(PointerPhase::Down, press);
    assert_eq!(taps.get(), 0);
    mounted.set(1);
    host.frame();
    assert_eq!(taps.get(), 0);
    assert!(host.point("replacement", Offset::ZERO).is_some());
    assert!(host.point("source", Offset::ZERO).is_none());
    host.pointer(PointerPhase::Up, press);
    assert_eq!(taps.get(), 0);
    assert!(!context.is_dragging());
}

#[test]
fn removing_the_entire_overlay_hides_feedback_and_keeps_queued_moves_safe() {
    let context = DragDropContext::new();
    let mounted = Rc::new(Cell::new(0_u64));
    let source = Draggable::new(context.clone(), 42, shape("source", 84., 14.))
        .feedback_widget(shape("feedback", 112., 14.));
    let with_overlay = Overlay::wrap(Align::new(Alignment::TOP_LEFT, source));
    let root = Widget::stateful_builder(mounted.clone(), {
        let mounted = mounted.clone();
        move |_| {
            if mounted.get() == 0 {
                with_overlay.clone()
            } else {
                shape("replacement", 800., 600.)
            }
        }
    });
    let mut host = Host::mount(root);
    let press = host.point("source", Offset::new(42., 7.)).unwrap();
    let moved = press + Offset::new(100., 100.);
    host.pointer(PointerPhase::Down, press);
    host.pointer(PointerPhase::Move, moved);
    assert!(host.point("feedback", Offset::ZERO).is_some());
    mounted.set(1);
    host.frame();
    host.pointer(PointerPhase::Move, press);
    assert!(host.point("replacement", Offset::ZERO).is_some());
    assert!(host.point("feedback", Offset::ZERO).is_none());
    host.pointer(PointerPhase::Up, press);
    assert!(!context.is_dragging());
}

#[test]
fn removing_only_a_source_keeps_its_feedback_and_captured_contact_until_drop() {
    let context = DragDropContext::new();
    let removed = Rc::new(Cell::new(0_u64));
    let trace = Rc::new(RefCell::new(Vec::new()));
    let source: Widget = Draggable::new(context.clone(), 1, shape("source", 84., 14.))
        .feedback_widget(shape("feedback", 112., 14.))
        .on_drag_end({
            let trace = trace.clone();
            move |_| trace.borrow_mut().push("mounted end")
        })
        .on_drag_completed({
            let trace = trace.clone();
            move || trace.borrow_mut().push("complete")
        })
        .into();
    let target: Widget = DragTarget::new(context.clone(), shape("target", 84., 100.))
        .on_drop({
            let trace = trace.clone();
            move |data| {
                assert_eq!(data, 1);
                trace.borrow_mut().push("drop");
            }
        })
        .on_accept_with_details({
            let trace = trace.clone();
            move |data, offset| {
                assert_eq!(data, 1);
                assert_eq!(offset, Offset::new(358., 43.));
                trace.borrow_mut().push("details");
            }
        })
        .into();
    let content = Widget::stateful_builder(removed.clone(), {
        let removed = removed.clone();
        move |_| {
            let children = if removed.get() == 0 {
                vec![source.clone(), target.clone()]
            } else {
                vec![target.clone()]
            };
            Column::new(children)
                .text_direction(TextDirection::Ltr)
                .into()
        }
    });
    let mut host = Host::mount(Overlay::wrap(content));
    assert!(trace.borrow().is_empty());
    assert!(host.point("feedback", Offset::ZERO).is_none());
    let press = host.point("source", Offset::new(42., 7.)).unwrap();
    host.pointer(PointerPhase::Down, press);
    assert_eq!(
        host.point("feedback", Offset::ZERO),
        Some(Offset::new(358., 0.))
    );
    assert!(trace.borrow().is_empty());

    removed.set(1);
    host.frame();
    assert!(host.point("source", Offset::ZERO).is_none());
    assert!(host.point("target", Offset::ZERO).is_some());
    assert_eq!(
        host.point("feedback", Offset::ZERO),
        Some(Offset::new(358., 0.))
    );
    assert!(trace.borrow().is_empty());

    let target = host.point("target", Offset::new(42., 50.)).unwrap();
    host.pointer(PointerPhase::Move, target);
    assert_eq!(
        host.point("feedback", Offset::ZERO),
        Some(Offset::new(358., 43.))
    );
    assert!(trace.borrow().is_empty());
    host.pointer(PointerPhase::Up, target);
    assert_eq!(*trace.borrow(), ["drop", "details", "complete"]);
    assert!(host.point("feedback", Offset::ZERO).is_none());
    assert!(host.point("source", Offset::ZERO).is_none());
    assert!(host.point("target", Offset::ZERO).is_some());
    assert!(!context.is_dragging());
}

fn exercise_overlay_selection(delayed: bool) {
    use incular_widgets::{LongPressDraggable, SizedBox};

    for root_overlay in [true, false] {
        let context = DragDropContext::new();
        let source = shape("source", 84., 14.);
        let feedback = shape("feedback", 112., 14.);
        let source: Widget = if delayed {
            LongPressDraggable::new(context.clone(), 1, source)
                .feedback_widget(feedback)
                .root_overlay(root_overlay)
                .into()
        } else {
            Draggable::new(context.clone(), 1, source)
                .feedback_widget(feedback)
                .root_overlay(root_overlay)
                .into()
        };
        let inner = Overlay::wrap(Align::new(Alignment::TOP_LEFT, source)).with_key("inner");
        let target = Widget::from(DragTarget::new(context, shape("target", 84., 300.)));
        let base = Column::new([SizedBox::new().height(200.).child(inner).into(), target])
            .text_direction(TextDirection::Ltr);
        let mut host = Host::mount(Overlay::wrap(base).with_key("outer"));
        let press = host.point("source", Offset::new(42., 7.)).unwrap();
        let end = host.point("target", Offset::new(42., 150.)).unwrap();
        let down = host.now;
        host.pointer(PointerPhase::Down, press);
        if delayed {
            host.now = down + Duration::from_millis(500);
            host.frame();
        }
        host.pointer(PointerPhase::Move, end);
        let tree = host.runtime.tree();
        let find = |key| tree.element_with_key(&Key::from(key)).unwrap();
        let mut parent = tree.parent(find("feedback"));
        let mut ancestry = Vec::new();
        while let Some(element) = parent {
            ancestry.push(element);
            parent = tree.parent(element);
        }
        assert!(ancestry.contains(&find("outer")));
        assert_eq!(ancestry.contains(&find("inner")), !root_overlay);
        host.pointer(PointerPhase::Up, end);
        assert!(host.point("feedback", Offset::ZERO).is_none());
    }
}

#[test]
fn a_regular_draggable_mounts_feedback_in_its_selected_overlay() {
    exercise_overlay_selection(false);
}

#[test]
fn a_long_press_draggable_mounts_feedback_in_its_selected_overlay() {
    exercise_overlay_selection(true);
}
