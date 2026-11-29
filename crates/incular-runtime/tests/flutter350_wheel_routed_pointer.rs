use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size};
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_widgets::{
    Align, Alignment, ColoredBox, Directionality, HitTestBehavior, ListWheelScrollView, Listener,
    RawPointerEvent, SizedBox, WheelChildDelegate, Widget,
};

fn close(actual: Offset, expected: Offset) {
    assert!(
        (actual.x - expected.x).abs() < 0.001 && (actual.y - expected.y).abs() < 0.001,
        "got {actual:?}, expected {expected:?}",
    );
}

#[test]
fn held_contact_keeps_its_projected_local_coordinates_across_wheel_scroll() {
    let controller = ScrollController::new().with_initial_scroll_offset(106.);
    let down = Rc::new(RefCell::new(Vec::new()));
    let moved = Rc::new(RefCell::new(Vec::new()));
    let children = (0..6)
        .map(|row| {
            let down = down.clone();
            let moved = moved.clone();
            Listener::new(ColoredBox::new(Color::WHITE, SizedBox::new().width(100.)))
                .behavior(HitTestBehavior::Opaque)
                .on_pointer_down(move |event| {
                    down.borrow_mut().push((row, event.local_position));
                })
                .on_pointer_move(move |event| {
                    moved
                        .borrow_mut()
                        .push((row, event.local_position, event.local_delta));
                })
                .into()
        })
        .collect();
    let mut wheel = ListWheelScrollView::new(
        controller.clone(),
        60.,
        WheelChildDelegate::children(children),
    );
    wheel.viewport_mut().set_magnifier(true, 1.5);
    wheel.viewport_mut().set_over_under_center_opacity(0.5);
    let wheel = Align::new(Alignment::CENTER, SizedBox::square(400.).child(wheel));
    let scene = Widget::from(Directionality::new(TextDirection::Ltr, wheel));
    let mut runtime = Runtime::new(scene).unwrap();
    let viewport = Constraints::tight(Size::new(800., 600.));
    let start = Instant::now();
    runtime.run_frame_at(viewport, start).unwrap();

    let event = |phase, position: Offset, delta, millis| {
        let time = start + Duration::from_millis(millis);
        let position = position + Offset::new(200., 100.);
        RawPointerEvent::new(
            1,
            0,
            PointerDeviceKind::Touch,
            if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            position,
            phase,
            time,
        )
        .with_global_motion(time, position, delta)
    };
    let _ = runtime.handle_raw_pointer_event(event(
        PointerPhase::Down,
        Offset::new(200., 158.),
        Offset::ZERO,
        1,
    ));
    assert!(controller.jump_to(112.));
    runtime
        .run_frame_at(viewport, start + Duration::from_millis(16))
        .unwrap();
    let _ = runtime.handle_raw_pointer_event(event(
        PointerPhase::Move,
        Offset::new(205., 160.),
        Offset::new(5., 2.),
        20,
    ));
    let _ = runtime.handle_raw_pointer_event(event(
        PointerPhase::Up,
        Offset::new(205., 160.),
        Offset::ZERO,
        21,
    ));
    let down = down.borrow();
    let moved = moved.borrow();
    assert_eq!(down.len(), 1);
    assert_eq!(moved.len(), 1);
    assert_eq!(down[0].0, 1);
    assert_eq!(moved[0].0, 1);
    close(down[0].1, Offset::new(50., 35.81996));
    close(moved[0].1, Offset::new(55.02926, 37.87771));
    close(moved[0].2, Offset::new(5.02926, 2.05776));
}
