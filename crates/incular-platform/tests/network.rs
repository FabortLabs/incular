//! Applications hear of a network that changed and stays so, and everyone who
//! asks gets an answer.

use incular_platform::{
    CapabilitySupport,
    device::{
        BackgroundWork, DeviceError, DeviceEvents, DeviceFuture, DeviceReply, install_background,
    },
    network::{self, Capabilities, Kind, Status},
};
use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll, Waker},
};

const WIFI: Status = Status::online(Some(Kind::Wifi), Some(false));
const MOBILE: Status = Status::online(Some(Kind::Mobile), Some(true));
const OFFLINE: Status = Status::offline();

fn answer(future: &mut DeviceFuture<Status>) -> Poll<Result<Status, DeviceError>> {
    Pin::new(future).poll(&mut Context::from_waker(Waker::noop()))
}

/// What came since the last look.
fn heard(events: &mut DeviceEvents<Status>) -> Vec<Result<Status, DeviceError>> {
    use futures_util::Stream as _;
    std::iter::from_fn(|| {
        let next = Pin::new(&mut *events).poll_next(&mut Context::from_waker(Waker::noop()));
        match next {
            Poll::Ready(item) => item,
            Poll::Pending => None,
        }
    })
    .collect()
}

#[test]
fn a_fake_answers_at_once() {
    let network = network::fake_status(WIFI);
    assert!(network::capabilities().online.is_supported());
    let mut first = network::changes();
    network.set(OFFLINE);
    network.set(OFFLINE);
    let mut second = network::changes();
    network.set(MOBILE);
    assert_eq!(heard(&mut first), [Ok(WIFI), Ok(OFFLINE), Ok(MOBILE)]);
    assert_eq!(heard(&mut second), [Ok(OFFLINE), Ok(MOBILE)]);
    assert_eq!(answer(&mut network::status()), Poll::Ready(Ok(MOBILE)));
}

static WATCHES: AtomicUsize = AtomicUsize::new(0);

/// Timers that a test ends by itself.
type Timers = Arc<Mutex<Vec<DeviceReply<()>>>>;
type Work = Pin<Box<dyn Future<Output = ()> + Send>>;

/// The system belongs to the whole process, so this is one test.
#[test]
fn the_system_is_heard_once_it_settles() {
    let (timers, running) = (Timers::default(), Arc::new(Mutex::new(Vec::<Work>::new())));
    let (new_timers, new_work) = (timers.clone(), running.clone());
    install_background(move |work| match work {
        BackgroundWork::Future(future) => new_work.lock().unwrap().push(future),
        BackgroundWork::Sleep(_, reply) => new_timers.lock().unwrap().push(reply),
        BackgroundWork::Blocking(_) => panic!("nothing here waits"),
    });
    let run = || {
        running.lock().unwrap().retain_mut(|work| {
            let polled = work.as_mut().poll(&mut Context::from_waker(Waker::noop()));
            polled.is_pending()
        });
    };
    // Lets the time pass, and returns how many timers ran.
    let settle = || {
        run();
        let ended = std::mem::take(&mut *timers.lock().unwrap());
        let count = ended.len();
        ended.into_iter().for_each(|timer| timer.send(Ok(())));
        run();
        count
    };

    let refuses = Arc::new(Mutex::new(true));
    let mut early = network::status();
    let refuse = refuses.clone();
    network::install_host(
        Capabilities::new(CapabilitySupport::Supported).metered(CapabilitySupport::Unsupported),
        move || {
            WATCHES.fetch_add(1, Ordering::Relaxed);
            if *refuse.lock().unwrap() {
                Err(DeviceError::Unavailable)
            } else {
                Ok(())
            }
        },
    );
    assert_eq!(
        answer(&mut early),
        Poll::Ready(Err(DeviceError::Unavailable))
    );
    assert_eq!(
        heard(&mut network::changes()),
        [Err(DeviceError::Unavailable)]
    );
    assert_eq!(WATCHES.load(Ordering::Relaxed), 2, "each call tries again");

    *refuses.lock().unwrap() = false;
    assert!(!network::capabilities().metered.is_supported());
    assert_eq!(WATCHES.load(Ordering::Relaxed), 2, "a look starts nothing");
    let mut status = network::status();
    let mut changes = network::changes();
    assert_eq!(WATCHES.load(Ordering::Relaxed), 3);
    assert_eq!(answer(&mut status), Poll::Pending);
    network::report(WIFI);
    assert_eq!(answer(&mut status), Poll::Ready(Ok(WIFI)));
    assert_eq!(heard(&mut changes), [Ok(WIFI)], "the first one at once");

    // Back before the time is over.
    network::report(OFFLINE);
    network::report(WIFI);
    assert_eq!(settle(), 1, "one timer for both");
    assert_eq!(heard(&mut changes), []);

    // From one network to the other.
    network::report(OFFLINE);
    network::report(MOBILE);
    assert_eq!(heard(&mut changes), []);
    assert_eq!(
        answer(&mut network::status()),
        Poll::Ready(Ok(WIFI)),
        "the same as the changes say"
    );
    settle();
    assert_eq!(heard(&mut changes), [Ok(MOBILE)]);

    network::report(OFFLINE);
    settle();
    assert_eq!(heard(&mut changes), [Ok(OFFLINE)]);
    assert_eq!(WATCHES.load(Ordering::Relaxed), 3);

    // The service ends, and a later call starts over.
    network::report_failure(&DeviceError::Unavailable);
    assert_eq!(heard(&mut changes), [Err(DeviceError::Unavailable)]);
    let mut status = network::status();
    assert_eq!(WATCHES.load(Ordering::Relaxed), 4);
    network::report(WIFI);
    assert_eq!(answer(&mut status), Poll::Ready(Ok(WIFI)));
}
