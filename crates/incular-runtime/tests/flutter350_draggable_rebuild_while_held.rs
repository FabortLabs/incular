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
    Directionality, DragAnchorStrategy, DragDropContext, DragTarget, Draggable, Positioned, Stack,
    Widget,
};

#[test]
fn a_rebuilt_source_keeps_the_active_avatar_but_uses_current_callbacks() {
    for (accepted, detach) in [(false, false), (true, false), (false, true), (true, true)] {
        let context = DragDropContext::<i32>::new();
        let revision = Rc::new(Cell::new(1_u64));
        let calls = Rc::new(RefCell::new(Vec::<String>::new()));
        let box_at = |width, height, key: &'static str| {
            Widget::box_(Size::new(width, height), Color::WHITE).with_key(key)
        };
        let build = {
            let context = context.clone();
            let revision = revision.clone();
            let calls = calls.clone();
            move |_: &incular_widgets::BuildContext<'_>| {
                let version = revision.get() as i32;
                let held = if version == 1 { "held 1" } else { "held 2" };
                let feedback = if version == 1 {
                    "feedback 1"
                } else {
                    "feedback 2"
                };
                let draggable =
                    Draggable::new(context.clone(), version, box_at(100., 80., "source"))
                        .drag_anchor_strategy(DragAnchorStrategy::Pointer)
                        .child_when_dragging(box_at(100., 80., held))
                        .feedback_widget(box_at(40., 20., feedback))
                        .on_drag_update({
                            let calls = calls.clone();
                            move |_| calls.borrow_mut().push(format!("update {version}"))
                        })
                        .on_drag_end({
                            let calls = calls.clone();
                            move |details| {
                                calls
                                    .borrow_mut()
                                    .push(format!("end {version} {}", details.was_accepted))
                            }
                        })
                        .on_drag_completed({
                            let calls = calls.clone();
                            move || calls.borrow_mut().push(format!("complete {version}"))
                        })
                        .on_draggable_canceled({
                            let calls = calls.clone();
                            move |_, _| calls.borrow_mut().push(format!("cancel {version}"))
                        });
                let target =
                    DragTarget::new(context.clone(), box_at(100., 80., "target")).on_drop({
                        let calls = calls.clone();
                        move |data| calls.borrow_mut().push(format!("accept {data}"))
                    });
                let source = if version == 3 {
                    box_at(100., 80., "retired source slot")
                } else {
                    Widget::from(draggable).with_key("drag source")
                };
                Stack::new([
                    Positioned::new(source).left(0.).top(0.),
                    Positioned::new(target).left(200.).top(0.),
                ])
                .into()
            }
        };
        let overlay = Overlay::new();
        overlay.insert(OverlayEntry::new(Widget::stateful_builder(
            revision.clone(),
            build,
        )));
        let root = Directionality::new(TextDirection::Ltr, overlay.host());
        let mut runtime = Runtime::new(root.into()).unwrap();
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
        frame(&mut runtime, 0);
        let source = runtime
            .tree()
            .element_with_key(&"drag source".into())
            .unwrap();
        input(&mut runtime, PointerPhase::Down, 50., 5);
        input(&mut runtime, PointerPhase::Move, 74., 20);
        assert!(context.is_dragging());
        assert!(exists(&runtime, "held 1") && exists(&runtime, "feedback 1"));
        calls.borrow_mut().clear();

        revision.set(2);
        frame(&mut runtime, 30);
        assert_eq!(
            runtime.tree().element_with_key(&"drag source".into()),
            Some(source)
        );
        let was_held = exists(&runtime, "held 2");
        let original_feedback = exists(&runtime, "feedback 1");
        let new_feedback = exists(&runtime, "feedback 2");

        if detach {
            revision.set(3);
            frame(&mut runtime, 35);
            assert!(!exists(&runtime, "drag source"));
            assert!(exists(&runtime, "feedback 1"));
        }
        let destination = if accepted { 250. } else { 360. };
        input(&mut runtime, PointerPhase::Move, destination, 45);
        input(&mut runtime, PointerPhase::Up, destination, 65);
        let expected = match (accepted, detach) {
            (false, false) => &["update 2", "end 2 false", "cancel 2"][..],
            (true, false) => &["update 2", "accept 1", "end 2 true", "complete 2"][..],
            (false, true) => &["cancel 2"][..],
            (true, true) => &["accept 1", "complete 2"][..],
        };
        assert_eq!(
            (
                was_held,
                original_feedback,
                new_feedback,
                calls.borrow().as_slice()
            ),
            (
                true,
                true,
                false,
                &expected.iter().map(|s| s.to_string()).collect::<Vec<_>>()[..]
            ),
            "accepted={accepted}, detached={detach}"
        );
        assert!(!context.is_dragging());
        assert!(!exists(&runtime, "feedback 1"));
        assert_eq!(exists(&runtime, "source"), !detach);
    }
}
