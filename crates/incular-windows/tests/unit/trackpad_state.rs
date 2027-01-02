use super::*;

fn transform(x: f32, y: f32, scale: f32) -> [f32; 6] {
    [scale, 0., 0., scale, x, y]
}

#[test]
fn confirmed_absolute_transform_preserves_focal_point_dpi_and_relative_scale() {
    let now = Instant::now();
    let mut state = TrackpadState::new(77);
    assert!(state.begin(transform(100., 50., 2.), now).is_none());
    assert!(state.arm(Offset::new(16.25, 30.5), 1.25));
    assert!(!state.arm(Offset::new(300., 400.), 1.));
    let start = state.begin(transform(100., 50., 2.), now).unwrap();
    assert_eq!(start.event.device, 0);
    assert_eq!(start.event.pointer, 77);
    assert_eq!(start.event.position, Offset::new(16.25, 30.5));
    assert_eq!(start.event.phase, PointerPanZoomPhase::Start);
    let first = state.update(transform(125., 30., 2.5), now).unwrap();
    assert_eq!(
        first.event.phase,
        PointerPanZoomPhase::Update {
            pan: Offset::new(20., -16.),
            scale: 1.25,
            rotation: 0.,
        }
    );
    let second = state.update(transform(150., 0., 3.), now).unwrap();
    assert_eq!(
        second.event.phase,
        PointerPanZoomPhase::Update {
            pan: Offset::new(40., -40.),
            scale: 1.5,
            rotation: 0.,
        }
    );
    assert!(state.update(transform(150., 0., 3.), now).is_none());
    let end = state.end(now).unwrap();
    assert_eq!(end.event.phase, PointerPanZoomPhase::End);
    assert!(state.update(transform(200., -80., 3.), now).is_none());
    assert!(state.end(now).is_none());
    assert!(start.valid.load(Ordering::Acquire));
}

#[test]
fn cancellation_invalidates_queued_samples_and_never_emits_a_release() {
    let mut state = TrackpadState::new(80);
    let now = Instant::now();
    assert!(state.arm(Offset::ZERO, 1.));
    let start = state.begin(transform(0., 0., 1.), now).unwrap();
    let update = state.update(transform(10., 20., 1.), now).unwrap();
    assert_eq!(state.cancel(), Some(80));
    assert!(!start.valid.load(Ordering::Acquire));
    assert!(!update.valid.load(Ordering::Acquire));
    assert!(state.end(now).is_none());
    assert!(state.update(transform(10., 20., 2.), now).is_none());
    assert_eq!(state.cancel(), None);
    assert!(state.arm(Offset::new(3., 5.), 2.));
    let start = state.begin(transform(90., 90., 3.), now).unwrap();
    let end = state.end(now).unwrap();
    assert!(start.valid.load(Ordering::Acquire));
    assert!(end.valid.load(Ordering::Acquire));
    assert_eq!(state.cancel(), Some(80));
    assert!(!end.valid.load(Ordering::Acquire));
}

#[test]
fn invalid_native_samples_and_nonfinite_conversion_do_not_poison_gesture() {
    let mut state = TrackpadState::new(1);
    let now = Instant::now();
    assert!(!state.arm(Offset::ZERO, 0.));
    assert!(!state.arm(Offset::new(f32::NAN, 0.), 1.));
    assert!(state.arm(Offset::ZERO, 1.));
    assert!(state.begin(transform(0., 0., f32::NAN), now).is_none());
    assert!(state.begin(transform(0., 0., 1.), now).is_some());
    assert!(
        state
            .update(transform(f32::INFINITY, 0., 1.), now)
            .is_none()
    );
    assert!(state.update(transform(5., 0., 0.), now).is_none());
    assert!(state.update(transform(5., 0., 1.), now).is_some());
    assert!(state.end(now).is_some());
}
