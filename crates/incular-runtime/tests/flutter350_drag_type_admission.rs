//! Real pointer drags across typed or explicitly erased admission paths.
use std::{
    any::Any,
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Column, DragDropContext, DragTarget, Draggable, IgnorePointer, Stack, Widget,
};

const SOURCE: Offset = Offset::new(400., 7.);
const TARGET: Offset = Offset::new(400., 64.);
const ANCHORED: Offset = Offset::new(358., 57.);
const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn shape(key: &str, height: f32) -> Widget {
    Widget::box_(Size::new(84., height), Color::BLACK).with_key(key)
}

fn host(source: Widget, target: Widget) -> (Runtime, Instant) {
    let scene = Column::new([source, target]).text_direction(TextDirection::Ltr);
    let mut runtime = Runtime::new(scene.into()).unwrap();
    let now = Instant::now();
    runtime.run_frame_at(Constraints::tight(VIEW), now).unwrap();
    (runtime, now)
}

fn drag(runtime: &mut Runtime, clock: Instant, start_ms: u64, on_hover: impl FnOnce(&Runtime)) {
    for (delta, phase, position) in [
        (0, PointerPhase::Down, SOURCE),
        (16, PointerPhase::Move, TARGET),
    ] {
        let at = clock + Duration::from_millis(start_ms + delta);
        let _ = runtime.handle_input_at(InputEvent::Pointer { phase, position }, at);
        runtime.run_frame_at(Constraints::tight(VIEW), at).unwrap();
    }
    on_hover(runtime);
    let at = clock + Duration::from_millis(start_ms + 32);
    let _ = runtime.handle_input_at(
        InputEvent::Pointer {
            phase: PointerPhase::Up,
            position: TARGET,
        },
        at,
    );
    runtime.run_frame_at(Constraints::tight(VIEW), at).unwrap();
    assert!(
        runtime
            .tree()
            .element_with_key(&"feedback".into())
            .is_none()
    );
}

#[test]
fn two_drags_pass_through_an_incompatible_upper_target_and_drop_once_each() {
    #[derive(Debug)]
    struct Base;
    #[derive(Clone)]
    struct Extended;
    let payload = Rc::new(Base);
    let context = DragDropContext::new();
    let other = DragDropContext::<Extended>::new();
    let higher_checks = Rc::new(Cell::new(0));
    let received = Rc::new(RefCell::new(Vec::new()));
    let details = Rc::new(RefCell::new(Vec::new()));
    let source = Draggable::new(context.clone(), payload.clone(), shape("source", 14.))
        .feedback_widget(shape("feedback", 14.));
    let lower = DragTarget::new(context.clone(), IgnorePointer::new(shape("lower", 100.)))
        .on_drop({
            let received = received.clone();
            move |value| received.borrow_mut().push(value)
        })
        .on_accept_with_details({
            let details = details.clone();
            move |value, offset| details.borrow_mut().push((value, offset))
        });
    let higher = DragTarget::new(other, IgnorePointer::new(shape("higher", 100.)))
        .on_will_accept({
            let checks = higher_checks.clone();
            move |_| {
                checks.set(checks.get() + 1);
                true
            }
        })
        .on_drop(|_| panic!("an unrelated typed route must not accept this payload"));
    let targets =
        Stack::new([Widget::from(lower), Widget::from(higher)]).text_direction(TextDirection::Ltr);
    let (mut runtime, base) = host(source.into(), targets.into());
    for start in [16, 80] {
        drag(&mut runtime, base, start, |runtime| {
            assert!(
                runtime
                    .tree()
                    .element_with_key(&"feedback".into())
                    .is_some()
            );
            assert_eq!(context.feedback().unwrap().position, ANCHORED);
            assert!(
                received.borrow().is_empty(),
                "hover must not release payload"
            );
        });
        assert!(!context.is_dragging());
        assert_eq!(higher_checks.get(), 0);
        let values = received.take();
        let reported = details.take();
        assert_eq!(values.len(), 1);
        assert!(Rc::ptr_eq(&values[0], &payload));
        assert_eq!(reported.len(), 1);
        assert!(Rc::ptr_eq(&reported[0].0, &payload));
        assert_eq!(reported[0].1, ANCHORED);
    }
}

type Payload = Rc<dyn Any>;

fn erased_drag(typed_predicate: bool, payload: Option<Payload>) -> (Vec<Option<bool>>, Vec<i32>) {
    let context = DragDropContext::<Payload>::new();
    let offered = Rc::new(RefCell::new(Vec::new()));
    let accepted = Rc::new(RefCell::new(Vec::new()));
    let source = match payload {
        Some(value) => Draggable::new(context.clone(), value, shape("source", 14.)),
        None => Draggable::without_data(context.clone(), shape("source", 14.)),
    }
    .feedback_widget(shape("feedback", 14.));
    let target = DragTarget::new(context.clone(), shape("target", 100.)).on_drop({
        let accepted = accepted.clone();
        move |value| {
            accepted
                .borrow_mut()
                .push(*value.downcast_ref::<i32>().unwrap())
        }
    });
    let target = if typed_predicate {
        target.on_will_accept_optional({
            let offered = offered.clone();
            move |value| {
                let is_int = value.as_ref().map(|value| value.is::<i32>());
                offered.borrow_mut().push(is_int);
                is_int == Some(true)
            }
        })
    } else {
        target
    };
    let (mut runtime, base) = host(source.into(), target.into());
    drag(&mut runtime, base, 16, |_| {
        assert!(accepted.borrow().is_empty())
    });
    assert!(!context.is_dragging());
    (offered.take(), accepted.take())
}

#[test]
fn an_explicitly_erased_integer_can_be_accepted_without_a_type_predicate() {
    assert_eq!(erased_drag(false, Some(Rc::new(1_i32))), (vec![], vec![1]));
}

#[test]
fn a_typed_predicate_can_inspect_the_actual_value_of_an_erased_source() {
    assert_eq!(
        erased_drag(true, Some(Rc::new(1_i32))),
        (vec![Some(true)], vec![1])
    );
    assert_eq!(
        erased_drag(true, Some(Rc::new(1.0_f32))),
        (vec![Some(false)], vec![])
    );
}

#[test]
fn a_payloadless_drag_reaches_optional_admission_but_does_not_drop() {
    assert_eq!(erased_drag(true, None), (vec![None], vec![]));
}
