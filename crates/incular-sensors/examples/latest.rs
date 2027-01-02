//! Offline example of the actual subscription API and latest-reading behavior.
use futures_core::Stream;
use incular_sensors::{Request, Sensor, Value, Vector3, subscribe};
use std::{
    pin::Pin,
    task::{Context, Poll, Waker},
};

fn main() {
    let _fake = incular_sensors::fake(|request| match request {
        Request::Authorize(control) => control.authorize(),
        Request::Start(emitter) => {
            emitter.send(Value::Acceleration(Vector3::new(0.0, 0.0, 9.8)));
            emitter.send(Value::Acceleration(Vector3::new(0.1, 0.0, 9.8)));
        }
        Request::Stop(_) => {}
    });
    incular_platform::device::visibility::set_app_visible(true);
    let mut readings = subscribe(Sensor::Accelerometer);
    if let Poll::Ready(Some(Ok(reading))) =
        Pin::new(&mut readings).poll_next(&mut Context::from_waker(Waker::noop()))
    {
        println!("{:?}", reading.value);
    }
    incular_platform::device::visibility::set_app_visible(false);
}
