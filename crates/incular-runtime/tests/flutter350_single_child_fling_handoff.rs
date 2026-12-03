use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{
    Color, DragStartBehavior, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind,
    PointerPhase, PointerSampleMetadata, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_scroll::{ScrollController, ScrollNotificationType, ScrollPhysics};
use incular_widgets::{
    Directionality, NotificationListener, SingleChildScrollView, TextDirection, Widget,
};

fn trace(swap: bool) -> Vec<f32> {
    let events = Rc::new(RefCell::new(Vec::new()));
    let first = ScrollController::new().with_initial_scroll_offset(200.);
    let next = ScrollController::new().with_initial_scroll_offset(900.);
    let content = "fling content".into();
    let scene = |controller| {
        Directionality::new(
            TextDirection::Ltr,
            NotificationListener::new(
                SingleChildScrollView::new(
                    Widget::box_(Size::new(800., 4000.), Color::WHITE).with_key("fling content"),
                )
                .controller(controller)
                .drag_start_behavior(DragStartBehavior::Down)
                .physics(ScrollPhysics::clamping()),
            )
            .on_notification({
                let events = events.clone();
                move |event| {
                    if matches!(
                        event.kind,
                        ScrollNotificationType::Start | ScrollNotificationType::End
                    ) {
                        events.borrow_mut().push(event.kind);
                    }
                    false
                }
            }),
        )
        .into()
    };
    let bounds = Constraints::tight(Size::new(800., 600.));
    let mut runtime = Runtime::new(scene(first.clone())).unwrap();
    let now = Instant::now();
    let frame = |runtime: &mut Runtime, ms| {
        runtime
            .run_frame_at(bounds, now + Duration::from_millis(ms))
            .unwrap();
    };
    frame(&mut runtime, 0);
    let touch = |runtime: &mut Runtime, phase, y, ms| {
        let _ = runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 0,
                kind: PointerDeviceKind::Touch,
                buttons: if phase == PointerPhase::Up {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
                phase,
                position: Offset::new(400., y),
            },
            now + Duration::from_millis(ms),
        );
        frame(runtime, ms);
    };
    touch(&mut runtime, PointerPhase::Down, 400., 0);
    for tick in 1..=6 {
        touch(
            &mut runtime,
            PointerPhase::Move,
            400. - 16. * tick as f32,
            16 * tick,
        );
    }
    touch(&mut runtime, PointerPhase::Up, 304., 100);
    let release = first.offset();
    frame(&mut runtime, 180);
    let at_swap = first.offset();
    assert!(at_swap > release, "no actual ballistic sample before swap");
    assert!(first.is_scrolling());
    assert_eq!(&*events.borrow(), &[ScrollNotificationType::Start]);

    let current = if swap { &next } else { &first };
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(current.clone()))
        .unwrap();
    frame(&mut runtime, 180);
    assert_eq!(current.offset(), at_swap);
    assert!(current.is_scrolling(), "the released fling did not survive");
    if swap {
        assert!(!first.has_clients());
    }
    let mut samples = vec![at_swap];
    for ms in [220, 290] {
        frame(&mut runtime, ms);
        assert!(current.offset() > *samples.last().unwrap());
        let tree = runtime.tree();
        assert_eq!(
            tree.element_bounds(tree.element_with_key(&content).unwrap())
                .unwrap()
                .origin
                .y,
            -current.offset()
        );
        samples.push(current.offset());
    }
    for ms in (390..=10_000).step_by(100) {
        frame(&mut runtime, ms);
        if !current.is_scrolling() {
            break;
        }
    }
    assert!(!current.is_scrolling());
    assert_eq!(
        &*events.borrow(),
        &[ScrollNotificationType::Start, ScrollNotificationType::End]
    );
    samples.push(current.offset());
    samples
}

#[test]
fn replacing_the_controller_matches_the_untouched_released_fling() {
    let control = trace(false);
    assert_eq!(trace(true), control);
}
