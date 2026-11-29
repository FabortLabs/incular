//! Boundary tests for Flutter Android embedded MotionEvent construction.

use incular_core::{Offset, PointerContactMetadata, PointerDeviceKind, PointerPhase::*};
use incular_platform::{
    AndroidViewMotionEvent as Motion, AndroidViewMotionEventConverter as Converter,
    AndroidViewPointerSample as Sample, PlatformViewPointerEvent,
};

fn sample(pointer: u64, phase: incular_core::PointerPhase, x: f32, ms: u64) -> Sample {
    Sample::new(
        PlatformViewPointerEvent {
            pointer,
            phase,
            kind: PointerDeviceKind::Touch,
            local_position: Offset::new(x, x),
            buttons: u32::from(matches!(phase, Down | Move)),
        },
        ms,
    )
}

#[test]
fn one_native_move_combines_its_ten_framework_pointer_samples() {
    let mut view = Converter::new();
    for pointer in 0..10 {
        let packet = view.push(sample(pointer, Down, 0., 1)).unwrap();
        assert_eq!(packet.pointers.len(), pointer as usize + 1);
    }
    let mut moves = Vec::new();
    for pointer in 0..10 {
        let mut event = sample(pointer, Move, pointer as f32, 2);
        event.platform_data = 2 | (10 << 8);
        if let Some(move_packet) = view.push(event) {
            moves.push(move_packet);
        }
    }
    let [motion] = moves.as_slice() else {
        panic!("one split packet: {moves:?}")
    };
    assert_eq!(motion.action, Motion::ACTION_MOVE);
    assert_eq!((motion.down_time_ms, motion.event_time_ms), (1, 2));
    assert_eq!(motion.pointers.len(), 10);
    assert_eq!(
        motion
            .pointers
            .iter()
            .map(|p| (p.id, p.position.x))
            .collect::<Vec<_>>(),
        (0..10).map(|id| (id, id as f32)).collect::<Vec<_>>()
    );
}

#[test]
fn action_indices_and_coordinates_use_recycled_android_id_order() {
    let mut view = Converter::new();
    let first = view.push(sample(1, Down, 10., 0)).unwrap();
    assert_eq!(first.action, Motion::ACTION_DOWN);
    let second = view.push(sample(2, Down, 20., 0)).unwrap();
    assert_eq!(
        second.action,
        Motion::pointer_action(1, Motion::ACTION_POINTER_DOWN)
    );
    let lift = view.push(sample(1, Up, 10., 0)).unwrap();
    assert_eq!(
        lift.action,
        Motion::pointer_action(0, Motion::ACTION_POINTER_UP)
    );
    let recycled = view.push(sample(3, Down, 30., 0)).unwrap();
    assert_eq!(
        recycled.action,
        Motion::pointer_action(0, Motion::ACTION_POINTER_DOWN)
    );
    assert_eq!(
        recycled
            .pointers
            .iter()
            .map(|p| (p.id, p.tool_type, p.position.x))
            .collect::<Vec<_>>(),
        [(0, 1, 30.), (1, 1, 20.)]
    );

    let mut move_sample = sample(3, Move, 31., 0);
    move_sample.platform_data = 2 | (2 << 8);
    assert!(view.push(move_sample).is_none());
    move_sample.event.pointer = 2;
    move_sample.event.local_position = Offset::new(21., 21.);
    let motion = view.push(move_sample).unwrap();
    assert_eq!(motion.action, Motion::ACTION_MOVE);
    assert_eq!(
        motion
            .pointers
            .iter()
            .map(|p| p.position.x)
            .collect::<Vec<_>>(),
        [31., 21.]
    );
}

#[test]
fn synthesized_samples_update_coordinates_without_an_extra_packet() {
    let mut view = Converter::new();
    assert!(view.push(sample(7, Move, 10., 1)).is_none());
    let mut pen = sample(7, Down, 10., 2);
    pen.event.kind = PointerDeviceKind::InvertedStylus;
    pen.contact = PointerContactMetadata {
        raw_pressure: Some(0.6),
        orientation: 0.25,
        size: 0.5,
        radius_major: 3.,
        radius_minor: 2.,
        ..Default::default()
    };
    pen.motion_event_id = 19;
    let packet = view.push(pen).unwrap();
    let oldest = packet.pointers[0];
    assert_eq!(
        (packet.source, oldest.tool_type, packet.motion_event_id),
        (16386, 4, 19)
    );
    assert_eq!(
        (oldest.pressure, oldest.orientation, oldest.size),
        (0.6, 0.25, 0.5)
    );
    assert_eq!(
        (
            oldest.tool_major,
            oldest.touch_major,
            oldest.tool_minor,
            oldest.touch_minor
        ),
        (3., 3., 2., 2.)
    );
    assert_eq!(
        (
            packet.x_precision,
            packet.y_precision,
            packet.button_state,
            packet.meta_state
        ),
        (1., 1., 0, 0)
    );
    let _ = view.push(sample(8, Down, 15., 3)).unwrap();
    pen.event.phase = Move;
    pen.event.local_position = Offset::new(11., 11.);
    pen.platform_data = 1;
    assert!(view.push(pen).is_none());
    let move_packet = view.push(sample(8, Move, 16., 4)).unwrap();
    assert_eq!(move_packet.pointers[0].position.x, 11.);
    let cancel = view.push(sample(7, Cancel, 11., 5)).unwrap();
    assert_eq!(
        (cancel.action, cancel.pointers.len()),
        (Motion::ACTION_CANCEL, 2)
    );
    let up = view.push(sample(8, Up, 16., 6)).unwrap();
    assert_eq!((up.action, up.down_time_ms), (Motion::ACTION_UP, 2));
    let next = view.push(sample(9, Down, 17., 9)).unwrap();
    assert_eq!((next.pointers[0].id, next.down_time_ms), (0, 9));
}
