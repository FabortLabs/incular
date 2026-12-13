//! Flutter 3.50.0 drag target admission and release callback behavior.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Column, DragDropContext, DragTarget, DragTargetDetails, Draggable, Widget, internal::Key,
};

#[derive(Debug, PartialEq)]
enum Event {
    Offer(DragTargetDetails<i32>),
    OfferPayload(i32),
    Drop(i32),
    Details(i32, Offset),
    End {
        accepted: bool,
        velocity: Offset,
        offset: Offset,
    },
    Cancel(Offset, Offset),
    Complete,
}

#[derive(Clone, Copy)]
enum Admission {
    Default,
    RejectPayload,
    RejectDetails,
    AcceptDetails,
}

fn exercise(admission: Admission, centered: bool) {
    let context = DragDropContext::new();
    let events = Rc::new(RefCell::new(Vec::new()));
    let shape = |key, height| Widget::box_(Size::new(84., height), Color::BLACK).with_key(key);
    let source = Draggable::new(context.clone(), 1, shape("source", 14.))
        .feedback_widget(shape("feedback", 14.))
        .on_drag_end({
            let events = events.clone();
            move |details| {
                events.borrow_mut().push(Event::End {
                    accepted: details.was_accepted,
                    velocity: details.velocity.pixels_per_second,
                    offset: details.offset,
                })
            }
        })
        .on_drag_completed({
            let events = events.clone();
            move || events.borrow_mut().push(Event::Complete)
        })
        .on_draggable_canceled({
            let events = events.clone();
            move |velocity, offset| {
                events
                    .borrow_mut()
                    .push(Event::Cancel(velocity.pixels_per_second, offset))
            }
        });
    let target = DragTarget::new(context, shape("target", 100.))
        .on_drop({
            let events = events.clone();
            move |data| events.borrow_mut().push(Event::Drop(data))
        })
        .on_accept_with_details({
            let events = events.clone();
            move |data, offset| events.borrow_mut().push(Event::Details(data, offset))
        });
    let target = match admission {
        Admission::Default => target,
        Admission::RejectPayload => {
            let events = events.clone();
            target.on_will_accept(move |payload| {
                events.borrow_mut().push(Event::OfferPayload(payload));
                false
            })
        }
        Admission::RejectDetails | Admission::AcceptDetails => {
            let events = events.clone();
            target.on_will_accept_with_details(move |details| {
                events.borrow_mut().push(Event::Offer(details));
                matches!(admission, Admission::AcceptDetails)
            })
        }
    };
    let root =
        Column::new([source.into(), Widget::from(target)]).text_direction(TextDirection::Ltr);
    let mut runtime = Runtime::new(root.into()).unwrap();
    let constraints = Constraints::tight(Size::new(800., 600.));
    let clock = Instant::now();
    let has =
        |runtime: &Runtime, key: &str| runtime.tree().element_with_key(&Key::from(key)).is_some();
    let send = |runtime: &mut Runtime, step, phase, position| {
        let now = clock + Duration::from_millis(step);
        let _ = runtime.handle_input_at(InputEvent::Pointer { phase, position }, now);
        runtime.run_frame_at(constraints, now).unwrap();
    };

    runtime.run_frame_at(constraints, clock).unwrap();
    let source = if centered {
        Offset::new(400., 7.)
    } else {
        Offset::new(358., 0.)
    };
    let target = Offset::new(400., 64.);
    let feedback = if centered {
        Offset::new(358., 57.)
    } else {
        target
    };
    assert!(has(&runtime, "source") && has(&runtime, "target") && !has(&runtime, "feedback"));
    assert!(events.borrow().is_empty());
    send(&mut runtime, 16, PointerPhase::Down, source);
    assert!(has(&runtime, "source") && has(&runtime, "target") && has(&runtime, "feedback"));
    assert!(events.borrow().is_empty());
    send(&mut runtime, 32, PointerPhase::Move, target);
    assert!(has(&runtime, "source") && has(&runtime, "target") && has(&runtime, "feedback"));
    let mut expected = match admission {
        Admission::Default => vec![],
        Admission::RejectPayload => vec![Event::OfferPayload(1)],
        Admission::RejectDetails | Admission::AcceptDetails => {
            vec![Event::Offer(DragTargetDetails {
                data: 1,
                offset: feedback,
            })]
        }
    };
    assert_eq!(*events.borrow(), expected);
    let was_accepted = matches!(admission, Admission::Default | Admission::AcceptDetails);
    if was_accepted {
        expected.extend([Event::Drop(1), Event::Details(1, feedback)]);
    }
    expected.push(Event::End {
        accepted: was_accepted,
        velocity: Offset::ZERO,
        offset: feedback,
    });
    expected.push(if was_accepted {
        Event::Complete
    } else {
        Event::Cancel(Offset::ZERO, feedback)
    });
    send(&mut runtime, 48, PointerPhase::Up, target);
    assert!(has(&runtime, "source") && has(&runtime, "target") && !has(&runtime, "feedback"));
    assert_eq!(*events.borrow(), expected);
}

#[test]
fn rejecting_by_payload_still_ends_with_the_last_feedback_origin() {
    exercise(Admission::RejectPayload, false);
}

#[test]
fn rejecting_by_details_ends_and_cancels_without_calling_either_drop_callback() {
    exercise(Admission::RejectDetails, false);
}

#[test]
fn a_default_target_calls_both_drop_handlers_and_ends_successfully() {
    exercise(Admission::Default, true);
}

#[test]
fn details_based_acceptance_receives_the_feedback_origin_not_the_pointer() {
    exercise(Admission::AcceptDetails, true);
}

#[test]
fn both_admission_predicates_cannot_be_used_in_either_order() {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    let make_target =
        || DragTarget::<i32>::new(DragDropContext::new(), incular_widgets::SizedBox::shrink());
    for payload_first in [true, false] {
        let error = catch_unwind(AssertUnwindSafe(|| {
            if payload_first {
                make_target()
                    .on_will_accept(|_| true)
                    .on_will_accept_with_details(|_| false)
            } else {
                make_target()
                    .on_will_accept_with_details(|_| true)
                    .on_will_accept(|_| false)
            }
        }))
        .err()
        .expect("ambiguous configuration must fail");
        assert_eq!(
            error.downcast_ref::<&str>().copied(),
            Some("a DragTarget cannot use both payload and details acceptance predicates")
        );
    }
}

type RejectedDrops = Rc<RefCell<Vec<(Offset, Offset)>>>;

struct RejectionHost {
    runtime: Runtime,
    context: DragDropContext<i32>,
    declines: RejectedDrops,
    clock: Instant,
}

impl RejectionHost {
    const SOURCE: Offset = Offset::new(358., 0.);
    const TARGET: Offset = Offset::new(400., 64.);

    fn mount() -> Self {
        let context = DragDropContext::new();
        let declines = RejectedDrops::default();
        let shape = |key, height| Widget::box_(Size::new(84., height), Color::BLACK).with_key(key);
        let source = Draggable::new(context.clone(), 1, shape("source", 14.))
            .feedback_widget(shape("feedback", 14.))
            .on_draggable_canceled({
                let declines = declines.clone();
                move |velocity, offset| {
                    declines
                        .borrow_mut()
                        .push((velocity.pixels_per_second, offset))
                }
            });
        let target = DragTarget::builder(context.clone(), move |candidates, rejected| {
            assert!(candidates.is_empty());
            assert!(rejected.is_empty() || rejected == [1]);
            shape(
                if rejected.is_empty() {
                    "target"
                } else {
                    "rejected"
                },
                100.,
            )
        })
        .on_will_accept(|_| false)
        .on_drop(|_| panic!("rejected data was dropped"))
        .on_accept_with_details(|_, _| panic!("rejected data was dropped with details"));
        let root = Column::new([Widget::from(source), Widget::from(target)])
            .text_direction(TextDirection::Ltr);
        let mut host = Self {
            runtime: Runtime::new(root.into()).unwrap(),
            context,
            declines,
            clock: Instant::now(),
        };
        host.frame(0);
        host
    }

    fn send(&mut self, millis: u64, phase: PointerPhase, position: Offset) {
        let _ = self.runtime.handle_input_at(
            InputEvent::Pointer { phase, position },
            self.clock + Duration::from_millis(millis),
        );
    }

    fn frame(&mut self, millis: u64) {
        self.runtime
            .run_frame_at(
                Constraints::tight(Size::new(800., 600.)),
                self.clock + Duration::from_millis(millis),
            )
            .unwrap();
    }

    fn step(&mut self, millis: u64, phase: PointerPhase, position: Offset) {
        self.send(millis, phase, position);
        self.frame(millis);
    }

    fn check_visibility(&self, feedback: bool, rejected: bool) {
        let has = |key| {
            self.runtime
                .tree()
                .element_with_key(&Key::from(key))
                .is_some()
        };
        assert!(has("source"));
        assert_eq!(has("feedback"), feedback);
        assert_eq!(has("rejected"), rejected);
        assert_eq!(has("target"), !rejected);
        assert_eq!(self.context.is_dragging(), feedback);
    }
}

#[test]
fn leaving_a_rejecting_target_rebuilds_the_live_target_without_the_rejected_payload() {
    let mut host = RejectionHost::mount();
    host.check_visibility(false, false);
    host.step(16, PointerPhase::Down, RejectionHost::SOURCE);
    host.check_visibility(true, false);
    host.step(32, PointerPhase::Move, RejectionHost::TARGET);
    host.check_visibility(true, true);
    host.step(48, PointerPhase::Move, RejectionHost::SOURCE);
    host.check_visibility(true, false);
    host.step(64, PointerPhase::Up, RejectionHost::SOURCE);
    host.check_visibility(false, false);
}

#[test]
fn two_rejected_drops_each_clear_feedback_and_the_target_for_the_next_gesture() {
    let mut host = RejectionHost::mount();
    host.check_visibility(false, false);
    for (index, base) in [0, 64].into_iter().enumerate() {
        host.step(base + 16, PointerPhase::Down, RejectionHost::SOURCE);
        host.check_visibility(true, false);
        host.step(base + 32, PointerPhase::Move, RejectionHost::TARGET);
        host.check_visibility(true, true);
        assert_eq!(host.declines.borrow().len(), index);
        host.step(base + 48, PointerPhase::Up, RejectionHost::TARGET);
        host.check_visibility(false, false);
        assert_eq!(host.declines.borrow().len(), index + 1);
    }
}

#[test]
fn a_rejected_fling_reports_the_measured_velocity_and_last_feedback_origin() {
    let mut host = RejectionHost::mount();
    host.check_visibility(false, false);
    let start = RejectionHost::SOURCE;
    host.send(0, PointerPhase::Down, start);
    // Flutter WidgetTester::flingFrom schedules 51 moves from i=0 to 50,
    // every 2 ms at 1,000 px/s, with the up event 2 ms after the last move.
    for i in 0..=50 {
        host.send(
            2 * i,
            PointerPhase::Move,
            start + Offset::new(0., 2. * i as f32),
        );
        if i % 9 == 8 {
            host.frame(2 * (i + 1));
        }
    }
    let end = start + Offset::new(0., 100.);
    host.step(102, PointerPhase::Up, end);
    host.check_visibility(false, false);
    let declines = host.declines.borrow();
    assert_eq!(declines.len(), 1);
    let (velocity, last_offset) = declines[0];
    assert!((velocity.x).abs() < 0.0000001, "{velocity:?}");
    assert!((velocity.y - 1000.).abs() < 0.0000001, "{velocity:?}");
    assert_eq!(last_offset, end);
}
