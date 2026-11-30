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
