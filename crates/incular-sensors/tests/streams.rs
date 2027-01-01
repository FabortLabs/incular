use futures_core::Stream;
use incular_platform::device::visibility::set_app_visible;
use incular_sensors::{
    Emitter, North, Reading, Request, Sensor, SensorError, SensorStream, Value, Vector3, normalize,
    subscribe,
};
use std::{
    pin::Pin,
    sync::mpsc,
    task::{Context, Poll, Waker},
};

fn poll(stream: &mut SensorStream) -> Poll<Option<Result<Reading, SensorError>>> {
    Pin::new(stream).poll_next(&mut Context::from_waker(Waker::noop()))
}
fn value(stream: &mut SensorStream) -> Value {
    match poll(stream) {
        Poll::Ready(Some(Ok(reading))) => reading.value,
        other => panic!("expected reading: {other:?}"),
    }
}
fn started(rx: &mpsc::Receiver<Request>) -> Emitter {
    match rx.recv().unwrap() {
        Request::Start(emitter) => emitter,
        other => panic!("expected start: {other:?}"),
    }
}
fn stop(rx: &mpsc::Receiver<Request>, id: u64) {
    assert!(matches!(rx.recv().unwrap(), Request::Stop(stopped) if stopped == id));
}

#[test]
fn latest_only_drop_visibility_epochs_and_consent() {
    set_app_visible(false);
    let (tx, rx) = mpsc::channel();
    let _host = incular_sensors::fake(move |request| match request {
        Request::Authorize(control) => control.authorize(),
        other => tx.send(other).unwrap(),
    });
    let mut stream = subscribe(Sensor::Accelerometer);
    assert!(rx.try_recv().is_err()); // hidden before first frame
    let mut duplicate = subscribe(Sensor::Accelerometer);
    assert_eq!(
        poll(&mut duplicate),
        Poll::Ready(Some(Err(SensorError::Busy)))
    );
    assert_eq!(poll(&mut duplicate), Poll::Ready(None));
    set_app_visible(true);
    let first = started(&rx);
    for x in [1.0, 2.0, 3.0] {
        first.send(Value::Acceleration(Vector3::new(x, 0.0, 9.8)));
    }
    assert_eq!(stream.lost(), 2);
    assert_eq!(
        value(&mut stream),
        Value::Acceleration(Vector3::new(3.0, 0.0, 9.8))
    );
    first.send(Value::Acceleration(Vector3::new(4.0, 0.0, 9.8)));
    set_app_visible(false);
    stop(&rx, first.id());
    assert!(poll(&mut stream).is_pending()); // queued pre-hide sample discarded
    first.send(Value::Acceleration(Vector3::new(5.0, 0.0, 9.8)));
    first.fail(SensorError::Unavailable);
    set_app_visible(true);
    let second = started(&rx);
    assert_ne!(first.id(), second.id());
    assert!(!first.is_current());
    first.send(Value::Acceleration(Vector3::new(6.0, 0.0, 9.8)));
    second.send(Value::Acceleration(Vector3::new(f64::NAN, 0.0, 9.8)));
    second.send(Value::Rotation(Vector3::new(0.0, 0.0, 0.0)));
    assert!(poll(&mut stream).is_pending());
    second.send(Value::Acceleration(Vector3::new(7.0, 0.0, 9.8)));
    assert_eq!(
        value(&mut stream),
        Value::Acceleration(Vector3::new(7.0, 0.0, 9.8))
    );
    drop(stream);
    stop(&rx, second.id());
    assert!(!second.is_current());
    let third = subscribe(Sensor::Accelerometer);
    stop_after_drop(third, &rx);
    set_app_visible(false);
}
fn stop_after_drop(stream: SensorStream, rx: &mpsc::Receiver<Request>) {
    let emitter = started(rx);
    drop(stream);
    stop(rx, emitter.id());
}

#[test]
fn permission_failure_never_starts_hardware() {
    set_app_visible(true);
    let _fake = incular_sensors::fake(|request| match request {
        Request::Authorize(control) => control.fail(SensorError::PermissionDenied),
        _ => panic!("permission failure must not start or stop a sensor"),
    });
    let mut denied = subscribe(Sensor::Steps);
    assert_eq!(
        poll(&mut denied),
        Poll::Ready(Some(Err(SensorError::PermissionDenied)))
    );
    assert_eq!(poll(&mut denied), Poll::Ready(None));
    set_app_visible(false);
}

#[test]
fn other_sensor_types_invalid_values_and_step_epochs() {
    set_app_visible(true);
    let (tx, rx) = mpsc::channel();
    let _fake = incular_sensors::fake(move |request| match request {
        Request::Authorize(control) => control.authorize(),
        other => tx.send(other).unwrap(),
    });
    for (sensor, valid, invalid) in [
        (
            Sensor::Gyroscope,
            Value::Rotation(Vector3::new(0.1, -0.2, 0.3)),
            Value::Rotation(Vector3::new(f64::INFINITY, 0.0, 0.0)),
        ),
        (
            Sensor::Magnetometer,
            Value::MagneticField(Vector3::new(40.0, -10.0, 20.0)),
            Value::MagneticField(Vector3::new(0.0, f64::NAN, 0.0)),
        ),
        (
            Sensor::Compass,
            Value::Heading {
                degrees: 270.0,
                north: North::Magnetic,
            },
            Value::Heading {
                degrees: -1.0,
                north: North::Magnetic,
            },
        ),
        (
            Sensor::Barometer,
            Value::Pressure(1013.25),
            Value::Pressure(0.0),
        ),
    ] {
        let mut stream = subscribe(sensor);
        let emitter = started(&rx);
        emitter.send(invalid);
        assert!(poll(&mut stream).is_pending());
        emitter.send(valid);
        assert_eq!(value(&mut stream), valid);
        drop(stream);
        stop(&rx, emitter.id());
    }
    let mut steps = subscribe(Sensor::Steps);
    let first = started(&rx);
    first.counter(12000);
    assert_eq!(value(&mut steps), Value::Steps(0));
    first.counter(12004);
    assert_eq!(value(&mut steps), Value::Steps(4));
    set_app_visible(false);
    stop(&rx, first.id());
    first.counter(12008);
    set_app_visible(true);
    let second = started(&rx);
    second.counter(12020);
    assert_eq!(value(&mut steps), Value::Steps(4));
    second.counter(12023);
    assert_eq!(value(&mut steps), Value::Steps(7));
    second.counter(2); // device counter reset, no underflow or fabricated steps
    assert_eq!(value(&mut steps), Value::Steps(7));
    second.counter(5);
    assert_eq!(value(&mut steps), Value::Steps(10));
    drop(steps);
    stop(&rx, second.id());
    set_app_visible(false);
}

#[test]
fn axis_unit_and_heading_conventions() {
    let g = normalize::acceleration_from_negative_g(Vector3::new(1.0, -0.5, -1.0));
    assert_eq!(g, Vector3::new(-9.80665, 4.903325, 9.80665));
    assert_eq!(
        normalize::rotation_from_degrees(Vector3::new(180.0, -90.0, 0.0)),
        Vector3::new(std::f64::consts::PI, -std::f64::consts::FRAC_PI_2, 0.0)
    );
    assert_eq!(normalize::absolute_heading(0.0, 0.0, 0.0), Some(0.0));
    assert_eq!(normalize::absolute_heading(90.0, 0.0, 0.0), Some(270.0));
    assert_eq!(normalize::absolute_heading(0.0, 90.0, 0.0), None);
    assert_eq!(normalize::absolute_heading(f64::NAN, 0.0, 0.0), None);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn unsupported_has_no_fabricated_reading() {
    let mut stream = subscribe(Sensor::Accelerometer);
    assert_eq!(
        poll(&mut stream),
        Poll::Ready(Some(Err(SensorError::Unsupported)))
    );
    assert_eq!(poll(&mut stream), Poll::Ready(None));
}
