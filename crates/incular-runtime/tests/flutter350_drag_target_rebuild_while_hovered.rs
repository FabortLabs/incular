use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size};
use incular_navigation::{Overlay, OverlayEntry};
use incular_runtime::Runtime;
use incular_widgets::{
    Directionality, DragAnchorStrategy, DragDropContext, DragTarget, Draggable, HitTestBehavior,
    Positioned, Stack, Widget,
};

#[test]
fn an_entered_target_keeps_admission_and_uses_live_callbacks_after_rebuild() {
    for (initially_accepted, reenter) in
        [(false, false), (true, false), (false, true), (true, true)]
    {
        let context = DragDropContext::<i32>::new();
        let revision = Rc::new(Cell::new(1_u64));
        let calls = Rc::new(RefCell::new(Vec::<String>::new()));
        let admissions = Rc::new(RefCell::new(Vec::<u64>::new()));
        let source: Widget = Draggable::new(
            context.clone(),
            1,
            Widget::box_(Size::new(100., 80.), Color::WHITE),
        )
        .drag_anchor_strategy(DragAnchorStrategy::Pointer)
        .hit_test_behavior(HitTestBehavior::Opaque)
        .feedback_widget(Widget::box_(Size::new(20., 20.), Color::WHITE))
        .into();
        let build = {
            let context = context.clone();
            let revision = revision.clone();
            let calls = calls.clone();
            let admissions = admissions.clone();
            move |_: &incular_widgets::BuildContext<'_>| {
                let version = revision.get();
                let target = DragTarget::builder(context.clone(), move |candidate, rejected| {
                    let label = if let Some(data) = candidate.first() {
                        format!("candidate {version} {data}")
                    } else if let Some(data) = rejected.first() {
                        format!("rejected {version} {data}")
                    } else {
                        format!("idle {version}")
                    };
                    Widget::box_(Size::new(100., 80.), Color::WHITE).with_key(label.as_str())
                })
                .on_will_accept({
                    let admissions = admissions.clone();
                    move |_| {
                        admissions.borrow_mut().push(version);
                        if version == 1 {
                            initially_accepted
                        } else {
                            !initially_accepted
                        }
                    }
                })
                .on_update({
                    let calls = calls.clone();
                    move |data, _| calls.borrow_mut().push(format!("move {version} {data}"))
                })
                .on_leave({
                    let calls = calls.clone();
                    move |data| calls.borrow_mut().push(format!("leave {version} {data}"))
                })
                .on_drop({
                    let calls = calls.clone();
                    move |data| calls.borrow_mut().push(format!("accept {version} {data}"))
                });
                Stack::new([
                    Positioned::new(source.clone()).left(0.).top(0.),
                    Positioned::new(Widget::from(target).with_key("target"))
                        .left(200.)
                        .top(0.),
                ])
                .into()
            }
        };
        let overlay = Overlay::new();
        overlay.insert(OverlayEntry::new(Widget::stateful_builder(
            revision.clone(),
            build,
        )));
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, overlay.host()).into()).unwrap();
        let constraints = Constraints::tight(Size::new(400., 180.));
        let start = Instant::now();
        let frame = |runtime: &mut Runtime, ms| {
            runtime
                .run_frame_at(constraints, start + Duration::from_millis(ms))
                .unwrap();
        };
        let input = |runtime: &mut Runtime, phase, x, ms| {
            runtime.handle_input_at(
                InputEvent::Pointer {
                    phase,
                    position: Offset::new(x, 40.),
                },
                start + Duration::from_millis(ms),
            );
            frame(runtime, ms + 1);
        };
        let exists =
            |runtime: &Runtime, key: &str| runtime.tree().element_with_key(&key.into()).is_some();
        let kind = if initially_accepted {
            "candidate"
        } else {
            "rejected"
        };
        frame(&mut runtime, 0);
        let id = runtime.tree().element_with_key(&"target".into()).unwrap();
        input(&mut runtime, PointerPhase::Down, 50., 5);
        input(&mut runtime, PointerPhase::Move, 250., 20);
        assert_eq!(*admissions.borrow(), [1]);
        assert!(exists(&runtime, &format!("{kind} 1 1")));
        calls.borrow_mut().clear();

        revision.set(2);
        frame(&mut runtime, 30);
        assert_eq!(runtime.tree().element_with_key(&"target".into()), Some(id));
        let candidate_retained = exists(&runtime, &format!("{kind} 2 1"));
        input(&mut runtime, PointerPhase::Move, 260., 45);
        let accepted = initially_accepted != reenter;
        let (mut x, mut ms) = (260., 55);
        if reenter {
            input(&mut runtime, PointerPhase::Move, 360., ms);
            assert!(exists(&runtime, "idle 2"));
            ms += 10;
            x = 250.;
            input(&mut runtime, PointerPhase::Move, x, ms);
            let updated = if accepted { "candidate" } else { "rejected" };
            assert!(exists(&runtime, &format!("{updated} 2 1")));
            ms += 10;
        }
        if !accepted {
            x = 360.;
            input(&mut runtime, PointerPhase::Move, x, ms);
            ms += 10;
        }
        input(&mut runtime, PointerPhase::Up, x, ms);
        let mut expected_admission = vec![1];
        let mut expected_calls = vec!["move 2 1".to_string()];
        if reenter {
            expected_admission.push(2);
            expected_calls.extend(["leave 2 1".to_string(), "move 2 1".to_string()]);
        }
        expected_calls.push(if accepted { "accept 2 1" } else { "leave 2 1" }.to_string());
        assert_eq!(*admissions.borrow(), expected_admission);
        assert_eq!(
            (candidate_retained, calls.borrow().as_slice()),
            (true, expected_calls.as_slice())
        );
        assert!(exists(&runtime, "idle 2"));
        assert!(!context.is_dragging());
    }
}
