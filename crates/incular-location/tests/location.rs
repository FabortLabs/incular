//! Positions go from the host to the app until one of them stops.

use incular_location::{self as location, LocationOptions, LocationRequest, Position};
use incular_platform::{
    device::{BackgroundWork, DeviceError, DeviceEvents, FakeHost, install_background},
    permissions::{self, Permission, PermissionStatus},
};
use std::{
    future::Future,
    pin::{Pin, pin},
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    task::{Context, Poll, Waker},
};

fn poll<T>(future: Pin<&mut impl Future<Output = T>>) -> Poll<T> {
    future.poll(&mut Context::from_waker(Waker::noop()))
}

fn now<T>(future: impl Future<Output = T>) -> T {
    match poll(pin!(future)) {
        Poll::Ready(answer) => answer,
        Poll::Pending => panic!("the host answered already"),
    }
}

fn next(positions: &mut DeviceEvents<Position>) -> Result<Option<Position>, DeviceError> {
    now(positions.try_next())
}

const PARIS: (f64, f64) = (48.8584, 2.2945);

fn paris() -> Position {
    Position::new(PARIS.0, PARIS.1, 5.0)
}

/// `meters` north of Paris.
fn north(meters: f64) -> Position {
    Position::new(PARIS.0 + meters / 111_195.0, PARIS.1, 5.0)
}

/// The host belongs to the whole process, so that one test's fake would answer
/// another test that wants the real one.
fn alone() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keeps the requests, so that the test plays the device.
struct Device {
    requests: Arc<Mutex<Vec<LocationRequest>>>,
    // In the order of their end.
    _fake: FakeHost,
    _turn: MutexGuard<'static, ()>,
}

fn device() -> Device {
    let turn = alone();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let kept = requests.clone();
    Device {
        requests,
        _fake: location::fake(move |request| kept.lock().expect("the requests").push(request)),
        _turn: turn,
    }
}

impl Device {
    fn take(&self) -> LocationRequest {
        let request = self.requests.lock().expect("the requests").pop();
        request.expect("a request")
    }
}

#[test]
fn the_current_position_is_one_answer() {
    let device = device();
    let mut current = location::current_with(LocationOptions::new().approximate());
    assert!(poll(Pin::new(&mut current)).is_pending());

    let request = device.take();
    assert!(request.once);
    assert!(request.options.is_approximate());
    request.positions.send(paris());
    assert_eq!(
        now(current).map(|position| position.latitude),
        Ok(paris().latitude)
    );
    assert!(request.positions.is_stopped(), "one is all the app wanted");

    let refused = location::current();
    device.take().positions.fail(DeviceError::Unavailable);
    assert_eq!(now(refused), Err(DeviceError::Unavailable));

    let forgotten = location::current();
    drop(device.take());
    assert_eq!(now(forgotten), Err(DeviceError::Stopped));
}

#[test]
fn dropping_the_stream_stops_the_device() {
    let device = device();
    let (sender, stopped) = mpsc::channel();

    let mut positions = location::positions();
    let request = device.take();
    assert!(!request.once);
    let on_stop = sender.clone();
    request
        .positions
        .on_stop(move || on_stop.send("running").expect("the test listens"));
    request.positions.send(paris());
    request.positions.send(north(1.0));
    assert!(next(&mut positions).expect("a position").is_some());
    assert!(next(&mut positions).expect("a position").is_some());
    assert!(stopped.try_recv().is_err());
    drop(positions);
    assert_eq!(stopped.try_recv(), Ok("running"));

    // The app gave up while the system still asked the user.
    drop(location::positions());
    let late = device.take();
    assert!(late.positions.is_stopped());
    late.positions
        .on_stop(move || sender.send("late").expect("the test listens"));
    assert_eq!(stopped.try_recv(), Ok("late"));
}

#[test]
fn positions_keep_the_distance_the_app_asked_for() {
    let device = device();
    let mut positions = location::positions_with(LocationOptions::new().every_meters(50.0));
    let request = device.take();
    for meters in [0.0, 20.0, 49.0, 51.0, 90.0, 102.0, 40.0] {
        request.positions.send(north(meters));
    }
    request.positions.fail(DeviceError::Unavailable);

    let mut sent = Vec::new();
    let error = loop {
        match next(&mut positions) {
            Ok(Some(position)) => sent.push(position.distance_to(&paris()).round()),
            Ok(None) => panic!("the error comes first"),
            Err(error) => break error,
        }
    };
    assert_eq!(sent, [0.0, 51.0, 102.0, 40.0]);
    assert_eq!(error, DeviceError::Unavailable);
    assert_eq!(next(&mut positions), Ok(None));
}

#[test]
fn a_wide_circle_is_approximate() {
    assert!(!Position::new(0.0, 0.0, 30.0).is_approximate);
    assert!(Position::new(0.0, 0.0, 2_000.0).is_approximate);
}

#[test]
fn distances_follow_the_ground() {
    let london = Position::new(51.5007, -0.1246, 5.0);
    let kilometers = paris().distance_to(&london) / 1_000.0;
    assert!((338.0..343.0).contains(&kilometers), "{kilometers} km");
    assert_eq!(paris().distance_to(&paris()), 0.0);

    // Over the date line, and around the whole earth.
    let east = Position::new(0.0, 179.9, 5.0);
    let west = Position::new(0.0, -179.9, 5.0);
    assert!((east.distance_to(&west) - 22_239.0).abs() < 1.0);
    let half = Position::new(0.0, 0.0, 5.0).distance_to(&Position::new(0.0, 180.0, 5.0));
    assert!((half / 1_000.0 - 20_015.0).abs() < 1.0);
}

/// The real host, with fakes only for the user.
#[test]
fn a_refused_permission_never_reaches_the_system() {
    let _turn = alone();
    let _user = permissions::fake(|request| {
        request.answer(PermissionStatus::Denied {
            can_ask_again: false,
        });
    });
    install_background(|work| {
        if let BackgroundWork::Future(future) = work {
            now(future);
        }
    });
    let refused = now(location::current());
    assert_eq!(
        refused,
        Err(DeviceError::PermissionDenied {
            permission: Permission::Location,
            can_ask_again: false,
        })
    );
}
