//! Pinned Flutter 3.50 browser wheel classification and normalization.
//! DOM event dispatch is also exercised in the web host's browser smoke.

#[path = "../src/wheel_sample.rs"]
mod wheel_sample;

use incular_core::{Modifiers, Offset, PointerDeviceKind};
use wheel_sample::{PhysicalControl, WheelHistory, WheelSample, WheelView};

const VIEW: WheelView = WheelView {
    firefox: false,
    macos: false,
    physical_width: 1800.,
    physical_height: 1200.,
    device_pixel_ratio: 1.5,
    line_height: 4.,
};

fn sample(x: f64, y: f64, time: f64) -> WheelSample {
    WheelSample {
        x,
        y,
        wheel_x: Some(-3. * x),
        wheel_y: Some(-3. * y),
        timestamp_ms: Some(time),
        mode: 0,
        position: Offset::new(25.25, 90.5),
        modifiers: Modifiers::empty(),
    }
}

#[test]
fn flutter_trackpad_delta_tests_use_raw_deltas_and_previous_timestamp() {
    let mut history = WheelHistory::default();
    let mut normalize = |event| history.normalize(event, VIEW, false).unwrap().kind;
    use PointerDeviceKind::{Mouse, Trackpad};
    assert_eq!(normalize(sample(0., 120., 0.)), Mouse);
    assert_eq!(normalize(sample(1.5, 4.25, 100.)), Trackpad);
    assert_eq!(normalize(sample(0., 115., 110.)), Trackpad);
    // A 120-multiple within 20 of the previous delta remains a trackpad.
    assert_eq!(normalize(sample(0., 120., 120.)), Trackpad);
    assert_eq!(normalize(sample(0., 120., 169.)), Trackpad);
    assert_eq!(normalize(sample(0., 120., 219.)), Mouse);
    // Large change soon after a trackpad sample also stays trackpad.
    assert_eq!(normalize(sample(0., 3.5, 300.)), Trackpad);
    assert_eq!(normalize(sample(0., 120., 349.)), Trackpad);
}

#[test]
fn accelerated_legacy_wheel_delta_and_firefox_remain_mouse() {
    let mut history = WheelHistory::default();
    let mut event = sample(0., 2.25, 0.);
    event.wheel_y = Some(-120.);
    assert_eq!(
        history.normalize(event, VIEW, false).unwrap().kind,
        PointerDeviceKind::Mouse
    );
    // 40 logical delta with a fixed legacy notch also counts as a mouse,
    // even though the normalized delta is not a multiple of 120.
    let mut history = WheelHistory::default();
    assert_eq!(
        history
            .normalize(sample(0., 40., 10.), VIEW, false)
            .unwrap()
            .kind,
        PointerDeviceKind::Mouse
    );
    let mut history = WheelHistory::default();
    let mut event = sample(1.25, 3.5, 20.);
    event.wheel_y = Some(-3. * event.y + 1.);
    assert_eq!(
        history.normalize(event, VIEW, false).unwrap().kind,
        PointerDeviceKind::Trackpad
    );
    let mut event = sample(1.25, 3.5, 30.);
    event.wheel_x = None;
    event.wheel_y = None;
    assert_eq!(
        history.normalize(event, VIEW, false).unwrap().kind,
        PointerDeviceKind::Trackpad
    );
    assert_eq!(
        history
            .normalize(
                event,
                WheelView {
                    firefox: true,
                    ..VIEW
                },
                false
            )
            .unwrap()
            .kind,
        PointerDeviceKind::Mouse
    );
}

#[test]
fn delta_modes_are_physical_then_logical_and_mac_mouse_shift_is_unflipped() {
    let mut history = WheelHistory::default();
    let e = sample(1.5, -3.75, 0.);
    let event = history.normalize(e, VIEW, false).unwrap();
    assert_eq!(event.position, e.position);
    assert_eq!(event.delta, Offset::new(1., -2.5));
    let line = WheelSample { mode: 1, ..e };
    assert_eq!(
        history.normalize(line, VIEW, false).unwrap().delta,
        Offset::new(4., -10.)
    );
    let page = WheelSample {
        mode: 2,
        x: 0.25,
        y: -0.5,
        ..e
    };
    // Page size comes from the full physical view, not a fixed wheel line.
    assert_eq!(
        history.normalize(page, VIEW, false).unwrap().delta,
        Offset::new(300., -400.)
    );
    let mac = WheelView {
        macos: true,
        ..VIEW
    };
    assert_eq!(
        history.normalize(e, mac, false).unwrap().delta,
        Offset::new(1.5, -3.75)
    );
    let mut mouse = sample(120., 0., 300.);
    mouse.modifiers = Modifiers::SHIFT;
    let mut history = WheelHistory::default();
    let event = history.normalize(mouse, mac, false).unwrap();
    assert_eq!(event.kind, PointerDeviceKind::Mouse);
    assert_eq!(event.delta, Offset::new(0., 120.));
    // Mouse axis modifiers are applied in the framework, not here.
    assert_eq!(event.modifiers, Some(Modifiers::SHIFT));
    let mut touchpad = sample(1.5, 4.25, 400.);
    touchpad.modifiers = Modifiers::SHIFT;
    let event = history.normalize(touchpad, mac, false).unwrap();
    assert_eq!(event.kind, PointerDeviceKind::Trackpad);
    assert_eq!(event.delta, Offset::new(1.5, 4.25));
}

#[test]
fn only_synthetic_ctrl_wheel_becomes_scale_and_key_sides_are_independent() {
    let mut ctrl = PhysicalControl::default();
    let mut history = WheelHistory::default();
    let mut sample = sample(0., -10., 0.);
    sample.modifiers = Modifiers::CONTROL;
    let event = history.normalize(sample, VIEW, ctrl.pressed()).unwrap();
    assert_eq!(event.scale, Some((0.05_f64.exp()) as f32));
    assert_eq!(event.delta, Offset::ZERO);
    assert_eq!(event.modifiers, Some(Modifiers::empty()));
    ctrl.key("ControlLeft", true);
    ctrl.key("ControlRight", true);
    ctrl.key("ControlLeft", false);
    let event = history.normalize(sample, VIEW, ctrl.pressed()).unwrap();
    assert_eq!(event.scale, None);
    assert_eq!(event.delta, Offset::new(0., (-10. / 1.5) as f32));
    assert_eq!(event.modifiers, Some(Modifiers::CONTROL));
    ctrl.key("ControlRight", false);
    assert!(!ctrl.pressed());
    assert!(
        history
            .normalize(sample, VIEW, ctrl.pressed())
            .unwrap()
            .scale
            .is_some()
    );
    ctrl.key("ControlLeft", true);
    ctrl = PhysicalControl::default(); // window blur/hidden page
    assert!(
        history
            .normalize(sample, VIEW, ctrl.pressed())
            .unwrap()
            .scale
            .is_some()
    );
    let mac = WheelView {
        macos: true,
        ..VIEW
    };
    let event = history.normalize(sample, mac, false).unwrap();
    assert_eq!(event.scale, Some((0.075_f64.exp()) as f32));
}

#[test]
fn invalid_raw_wheels_never_create_an_invalid_or_replayed_signal() {
    let mut history = WheelHistory::default();
    let event = sample(1., 2., 0.);
    for event in [
        WheelSample {
            x: f64::NAN,
            ..event
        },
        WheelSample { mode: 3, ..event },
        WheelSample {
            position: Offset::new(f32::NAN, 0.),
            ..event
        },
        WheelSample {
            y: -f64::MAX,
            modifiers: Modifiers::CONTROL,
            ..event
        },
    ] {
        assert!(history.normalize(event, VIEW, false).is_none());
    }
    assert!(
        history
            .normalize(
                event,
                WheelView {
                    device_pixel_ratio: 0.,
                    ..VIEW
                },
                false
            )
            .is_none()
    );
    let first = history
        .normalize(sample(0., 120., 1.), VIEW, false)
        .unwrap();
    assert_eq!(first.kind, PointerDeviceKind::Mouse);
}
