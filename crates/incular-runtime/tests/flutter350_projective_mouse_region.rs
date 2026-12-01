use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Alignment, Constraints};
use incular_core::{Matrix4, Offset, PointerDeviceKind, PointerPhase, Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{
    Align, MouseCursor, MouseRegion, MouseTrackerAnnotation, RawPointerEvent, SizedBox, Transform,
};

#[test]
fn projective_enter_hover_and_exit_use_the_retained_inverse_coordinates() {
    let received = Rc::new(RefCell::new(Vec::<RawPointerEvent>::new()));
    let record = || {
        let received = received.clone();
        move |event| received.borrow_mut().push(event)
    };
    let annotation = MouseTrackerAnnotation::new()
        .on_enter(record())
        .on_exit(record())
        .cursor(MouseCursor::Grab);
    let child = MouseRegion::new(SizedBox::square(100.))
        .on_hover(record())
        .with_annotation(&annotation);
    let mut columns = *Matrix4::IDENTITY.columns();
    columns[7] = 0.01;
    let transformed = Transform::from_matrix4(Matrix4::from_columns(columns), child).unwrap();
    let mut runtime = Runtime::new(Align::new(Alignment::TOP_LEFT, transformed).into()).unwrap();
    let now = Instant::now();
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), now)
        .unwrap();
    let points = [
        Offset::new(140., 20.),
        Offset::new(20., 20.),
        Offset::new(30., 30.),
        Offset::new(80., 60.),
    ];
    let mut previous = points[0];
    for (index, point) in points.into_iter().enumerate() {
        let stamp = now + Duration::from_millis((index + 1) as u64 * 16);
        let event = RawPointerEvent::new(
            0,
            1,
            PointerDeviceKind::Mouse,
            0,
            point,
            PointerPhase::Move,
            stamp,
        )
        .with_global_motion(stamp, point, point - previous);
        let _ = runtime.handle_raw_pointer_event(event);
        let expected = if index == 1 || index == 2 {
            MouseCursor::Grab
        } else {
            MouseCursor::Basic
        };
        assert_eq!(runtime.effective_mouse_cursor(), expected);
        previous = point;
    }
    let output = received.borrow();
    let [enter, first, second, exit] = &output[..] else {
        panic!("expected one enter, two hovers and one exit")
    };
    let near = |actual: Offset, expected: Offset| {
        assert!(
            (actual.x - expected.x).abs() < 0.00002 && (actual.y - expected.y).abs() < 0.00002,
            "{actual:?} != {expected:?}"
        );
    };
    assert_eq!(enter.phase, PointerPhase::Enter);
    assert_eq!(enter.position, points[1]);
    near(enter.local_position, Offset::new(25., 25.));
    near(first.local_position, Offset::new(25., 25.));
    let projected = Offset::new(300. / 7., 300. / 7.);
    near(second.local_position, projected);
    near(second.local_delta, projected - Offset::new(25., 25.));
    assert_eq!(second.delta, Offset::new(10., 10.));
    assert_eq!(exit.phase, PointerPhase::Exit);
    assert_eq!(exit.position, points[3]);
    near(exit.local_position, Offset::new(200., 150.));
}
