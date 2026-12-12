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

fn trace(swap: bool, rebound_edge: Option<f32>) -> Vec<f32> {
    let rebound = rebound_edge.is_some();
    let trailing = rebound_edge == Some(3400.);
    let events = Rc::new(RefCell::new(Vec::new()));
    let first = ScrollController::new().with_initial_scroll_offset(rebound_edge.unwrap_or(200.));
    let physics = if rebound {
        ScrollPhysics::clamping().bouncing().always_scrollable()
    } else {
        ScrollPhysics::clamping()
    };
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
                .physics(physics),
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
    let step = if rebound && !trailing { 16. } else { -16. };
    let progressing = |from: f32, to| if trailing { to < from } else { to > from };
    let outside = |pixels: f32, edge| {
        if trailing {
            pixels > edge
        } else {
            pixels < edge
        }
    };
    touch(&mut runtime, PointerPhase::Down, 400., 0);
    for tick in 1..=6 {
        touch(
            &mut runtime,
            PointerPhase::Move,
            400. + step * tick as f32,
            16 * tick,
        );
    }
    let release_time = if rebound { 200 } else { 100 };
    if let Some(edge) = rebound_edge {
        assert!(outside(first.offset(), edge));
        frame(&mut runtime, release_time);
    }
    touch(
        &mut runtime,
        PointerPhase::Up,
        400. + step * 6.,
        release_time,
    );
    let release = first.offset();
    let swap_time = release_time + 80;
    frame(&mut runtime, swap_time);
    let at_swap = first.offset();
    if let Some(edge) = rebound_edge {
        assert!(outside(at_swap, edge), "still returning from its edge");
    }
    assert!(
        progressing(release, at_swap),
        "no actual ballistic sample before swap"
    );
    assert!(first.is_scrolling());
    assert_eq!(&*events.borrow(), &[ScrollNotificationType::Start]);

    let current = if swap { &next } else { &first };
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(current.clone()))
        .unwrap();
    frame(&mut runtime, swap_time);
    assert_eq!(current.offset(), at_swap);
    assert!(current.is_scrolling(), "the released fling did not survive");
    if swap {
        assert!(!first.has_clients());
    }
    let mut samples = vec![at_swap];
    for ms in [40, 110] {
        frame(&mut runtime, swap_time + ms);
        assert!(progressing(*samples.last().unwrap(), current.offset()));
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
    let control = trace(false, None);
    assert_eq!(trace(true, None), control);
}

#[test]
fn replacing_the_controller_matches_the_untouched_rebound() {
    for edge in [0., 3400.] {
        let control = trace(false, Some(edge));
        assert_eq!(control.last().copied(), Some(edge));
        assert_eq!(trace(true, Some(edge)), control, "edge {edge}");
    }
}
