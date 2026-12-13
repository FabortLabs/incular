//! A list that exactly fills its viewport becomes draggable after appending.
use std::time::Duration;

use incular_config::Constraints;
use incular_core::{
    DragStartBehavior, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size,
    time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    Directionality, ListView, RawPointerEvent, ScrollController, SizedBox, Text, TextDirection,
    Widget, internal::Key,
};

fn build(controller: &ScrollController, count: usize, fixed: bool) -> Widget {
    let list = ListView::builder(count, move |index| {
        let text = Widget::from(Text::new(format!("item {index}"))).with_key(index as u64);
        if fixed {
            text
        } else {
            SizedBox::new().height(200.).child(text).into()
        }
    })
    .controller(controller.clone())
    .drag_start_behavior(DragStartBehavior::Down);
    Directionality::new(
        TextDirection::Ltr,
        if fixed { list.item_extent(200.) } else { list },
    )
    .into()
}

fn visible(runtime: &Runtime, index: u64) -> bool {
    let tree = runtime.tree();
    tree.element_with_key(&Key::from(index))
        .and_then(|id| tree.element_bounds(id))
        .is_some_and(|rect| rect.origin.y < 600. && rect.origin.y + rect.size.height > 0.)
}

fn append_and_drag(fixed: bool) {
    let controller = ScrollController::new();
    let mut runtime = Runtime::new(build(&controller, 3, fixed)).unwrap();
    let root = runtime.tree().root().unwrap();
    let mut now = Instant::now();
    let frame = |runtime: &mut Runtime, time| {
        runtime
            .run_frame_at(Constraints::tight(Size::new(800., 600.)), time)
            .unwrap();
    };
    frame(&mut runtime, now);
    assert_eq!(controller.offset(), 0.);
    assert_eq!(controller.max_offset(), 0.);
    for index in 0..3 {
        assert!(visible(&runtime, index));
    }
    runtime
        .schedule_update(root, build(&controller, 4, fixed))
        .unwrap();
    now += Duration::from_millis(16);
    frame(&mut runtime, now);
    assert!(!visible(&runtime, 3));

    // Preserve the original contact on the leading x boundary and pump
    // after its single move, while the touch is still held.
    for (phase, y) in [(PointerPhase::Down, 300.), (PointerPhase::Move, 100.)] {
        now += Duration::from_millis(16);
        let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            0,
            PointerDeviceKind::Touch,
            PRIMARY_POINTER_BUTTON,
            Offset::new(0., y),
            phase,
            now,
        ));
    }
    frame(&mut runtime, now);
    frame(&mut runtime, now + Duration::from_millis(100));
    assert!(visible(&runtime, 3), "offset: {}", controller.offset());
}

#[test]
fn appending_to_an_initially_full_fixed_extent_list_enables_touch_scrolling() {
    append_and_drag(true);
}

#[test]
fn appending_to_an_initially_full_measured_list_enables_touch_scrolling() {
    append_and_drag(false);
}
