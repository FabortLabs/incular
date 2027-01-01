//! What the device APIs share: event streams, hosts with fakes, and work for
//! other threads.

use futures_core::{FusedStream, Stream};
use incular_platform::{
    device::{
        BackgroundWork, DeviceError, DeviceEventHub, DeviceEvents, DeviceFuture, DeviceHost,
        DeviceReply, UiWork, at_quit, install_background, install_ui_thread, on_ui_thread,
        post_to_ui_thread, run_at_quit, spawn, spawn_blocking,
    },
    permissions::{self, Permission, PermissionStatus},
};
use std::{
    future::Future,
    pin::{Pin, pin},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    task::{Context, Poll, Wake, Waker},
    time::Duration,
};

type Next<T> = Poll<Option<Result<T, DeviceError>>>;

fn next<T>(events: &mut DeviceEvents<T>) -> Next<T> {
    Pin::new(events).poll_next(&mut Context::from_waker(Waker::noop()))
}

/// Everything that is waiting.
fn drain<T>(events: &mut DeviceEvents<T>) -> Vec<T> {
    std::iter::from_fn(|| match next(events) {
        Poll::Ready(Some(event)) => event.ok(),
        _ => None,
    })
    .collect()
}

fn answer<T>(future: &mut DeviceFuture<T>) -> Poll<Result<T, DeviceError>> {
    pin!(future).poll(&mut Context::from_waker(Waker::noop()))
}

struct Wakes(AtomicUsize);

impl Wake for Wakes {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn events_arrive_in_order_and_end_with_their_sender() {
    let (sender, mut events) = DeviceEvents::channel(4);
    assert_eq!(next(&mut events), Poll::Pending);
    sender.send(1);
    sender.send(2);
    drop(sender);
    assert!(!events.is_terminated());
    assert_eq!(events.size_hint(), (2, Some(2)));
    assert_eq!(next(&mut events), Poll::Ready(Some(Ok(1))));
    assert_eq!(next(&mut events), Poll::Ready(Some(Ok(2))));
    assert_eq!(next(&mut events), Poll::Ready(None));
    assert!(events.is_terminated());
    assert_eq!(events.lost(), 0);
}

#[test]
fn a_slow_reader_loses_the_oldest_events_and_hears_how_many() {
    let (sender, mut events) = DeviceEvents::channel(2);
    (1..=5).for_each(|event| sender.send(event));
    assert_eq!(events.lost(), 3);
    assert_eq!(next(&mut events), Poll::Ready(Some(Ok(4))));
    assert_eq!(next(&mut events), Poll::Ready(Some(Ok(5))));
    assert_eq!(next(&mut events), Poll::Pending);

    // No room at all would lose everything.
    let (sender, mut newest) = DeviceEvents::channel(0);
    sender.send("old");
    sender.send("new");
    assert_eq!(next(&mut newest), Poll::Ready(Some(Ok("new"))));
}

#[test]
fn an_error_comes_after_the_events_and_only_once() {
    let (sender, mut events) = DeviceEvents::channel(4);
    sender.send(1);
    sender.fail(DeviceError::Unavailable);
    assert_eq!(next(&mut events), Poll::Ready(Some(Ok(1))));
    assert_eq!(
        next(&mut events),
        Poll::Ready(Some(Err(DeviceError::Unavailable)))
    );
    assert_eq!(next(&mut events), Poll::Ready(None));

    let mut failed = DeviceEvents::<u8>::failed(DeviceError::Unsupported);
    let first = pin!(failed.try_next()).poll(&mut Context::from_waker(Waker::noop()));
    assert_eq!(first, Poll::Ready(Err(DeviceError::Unsupported)));
    let second = pin!(failed.try_next()).poll(&mut Context::from_waker(Waker::noop()));
    assert_eq!(second, Poll::Ready(Ok(None)));
}

#[test]
fn an_event_and_the_end_each_wake_a_waiting_reader() {
    let wakes = Arc::new(Wakes(AtomicUsize::new(0)));
    let waker = Waker::from(wakes.clone());
    let mut context = Context::from_waker(&waker);
    let (sender, mut events) = DeviceEvents::channel(4);
    assert_eq!(Pin::new(&mut events).poll_next(&mut context), Poll::Pending);
    sender.send(1);
    // Nobody waits for this one.
    sender.send(2);
    assert_eq!(wakes.0.load(Ordering::Relaxed), 1);
    assert!(Pin::new(&mut events).poll_next(&mut context).is_ready());
    assert!(Pin::new(&mut events).poll_next(&mut context).is_ready());
    assert!(Pin::new(&mut events).poll_next(&mut context).is_pending());
    drop(sender);
    assert_eq!(wakes.0.load(Ordering::Relaxed), 2);
}

#[test]
fn dropping_the_events_stops_the_device_and_frees_what_waits() {
    let stops = Arc::new(AtomicUsize::new(0));
    let stopped = stops.clone();
    let (sender, events) = DeviceEvents::channel(4);
    let events = events.on_stop(move || {
        stopped.fetch_add(1, Ordering::Relaxed);
    });
    let frame = Arc::new(());
    sender.send(frame.clone());
    assert!(!sender.is_abandoned());
    assert_eq!(Arc::strong_count(&frame), 2);
    drop(events);
    assert_eq!(stops.load(Ordering::Relaxed), 1);
    assert!(sender.is_abandoned());
    assert_eq!(Arc::strong_count(&frame), 1);
    // The device may take a moment to stop.
    sender.send(frame.clone());
    assert_eq!(Arc::strong_count(&frame), 1);
}

#[test]
fn a_hub_reaches_every_listener() {
    let hub = DeviceEventHub::new();
    hub.send(&1);
    let mut one = hub.subscribe(4);
    let mut two = hub.subscribe(4);
    hub.send(&2);
    drop(two);
    two = hub.subscribe(4);
    hub.send(&3);
    assert_eq!(next(&mut one), Poll::Ready(Some(Ok(2))));
    assert_eq!(next(&mut one), Poll::Ready(Some(Ok(3))));
    assert_eq!(next(&mut two), Poll::Ready(Some(Ok(3))));
    assert_eq!(next(&mut two), Poll::Pending);
}

#[test]
fn a_hub_can_repeat_its_last_events_for_later_listeners() {
    let hub = DeviceEventHub::keeping_last(2);
    let mut early = hub.subscribe(4);
    hub.send(&"launch");
    hub.send(&"second");
    let mut late = hub.subscribe(4);
    hub.send(&"third");
    let mut later = hub.subscribe(4);
    for expected in ["launch", "second", "third"] {
        assert_eq!(next(&mut early), Poll::Ready(Some(Ok(expected))));
        assert_eq!(next(&mut late), Poll::Ready(Some(Ok(expected))));
    }
    for expected in ["second", "third"] {
        assert_eq!(next(&mut later), Poll::Ready(Some(Ok(expected))));
    }
    assert_eq!(next(&mut later), Poll::Pending);
}

#[test]
fn requests_wait_for_the_first_host() {
    let host = DeviceHost::<DeviceReply<u8>>::new();
    let mut early = host.ask(|reply| reply);
    assert_eq!(answer(&mut early), Poll::Pending);
    host.install(|reply| reply.send(Ok(1)));
    assert_eq!(answer(&mut early), Poll::Ready(Ok(1)));
    host.install(|reply| reply.send(Ok(2)));
    assert_eq!(
        answer(&mut host.ask(|reply| reply)),
        Poll::Ready(Ok(2)),
        "a later host takes over"
    );
}

#[test]
fn a_fake_answers_until_it_is_dropped() {
    static HOST: DeviceHost<DeviceReply<&str>> = DeviceHost::new();
    let ask = || answer(&mut HOST.ask(|reply| reply));
    HOST.install(|reply| reply.send(Ok("system")));

    let first = HOST.fake(|reply| reply.send(Ok("one")));
    assert_eq!(ask(), Poll::Ready(Ok("one")));
    let fake = HOST.fake(|reply| reply.send(Ok("two")));
    // Not the last one, as when an assignment replaces a fake.
    drop(first);
    assert_eq!(ask(), Poll::Ready(Ok("two")));
    {
        let _inner = HOST.fake(|reply| reply.send(Err(DeviceError::Busy)));
        assert_eq!(ask(), Poll::Ready(Err(DeviceError::Busy)));
    }
    // An application that starts meanwhile does not end the fake.
    HOST.install(|reply| reply.send(Ok("application")));
    assert_eq!(ask(), Poll::Ready(Ok("two")));
    // It answers other threads too, where an application's tasks run.
    let other = std::thread::scope(|scope| scope.spawn(ask).join().unwrap());
    assert_eq!(other, Poll::Ready(Ok("two")));
    drop(fake);
    assert_eq!(ask(), Poll::Ready(Ok("application")));
}

#[test]
fn tests_that_fake_the_same_api_take_turns() {
    static HOST: DeviceHost<DeviceReply<usize>> = DeviceHost::new();
    std::thread::scope(|scope| {
        for own in 0..8 {
            scope.spawn(move || {
                let _fake = HOST.fake(move |reply| reply.send(Ok(own)));
                for _ in 0..50 {
                    assert_eq!(answer(&mut HOST.ask(|reply| reply)), Poll::Ready(Ok(own)));
                    std::thread::yield_now();
                }
            });
        }
    });
}

#[test]
fn a_fake_permission_answers_every_kind_of_request() {
    let _denied = permissions::fake(|request| {
        request.answer(PermissionStatus::Denied {
            can_ask_again: false,
        });
    });
    let mut asked = permissions::request(Permission::Camera);
    let Poll::Ready(Ok(status)) = answer(&mut asked) else {
        panic!("a fake answers at once");
    };
    assert_eq!(
        status.require(Permission::Camera),
        Err(DeviceError::PermissionDenied {
            permission: Permission::Camera,
            can_ask_again: false,
        })
    );
    assert_eq!(
        answer(&mut permissions::open_settings(Permission::Camera)),
        Poll::Ready(Ok(()))
    );
    assert_eq!(
        PermissionStatus::NotRequired.require(Permission::Camera),
        Ok(())
    );
}

/// One test, because the thread belongs to the whole process.
#[test]
fn work_reaches_the_ui_thread_in_order() {
    let done = Arc::new(Mutex::new(Vec::new()));
    let note = |entry: u8| {
        let done = done.clone();
        move || done.lock().unwrap().push(entry)
    };
    // Before there is a UI thread.
    post_to_ui_thread(note(1));
    let (sender, waiting) = mpsc::channel::<UiWork>();
    install_ui_thread(move |work| {
        // The receiver is gone once the application ended.
        let _ = sender.send(work);
    });
    let mut later = std::thread::spawn(|| on_ui_thread(|| Ok(7)))
        .join()
        .unwrap();
    post_to_ui_thread(note(2));
    assert_eq!(answer(&mut later), Poll::Pending);
    assert!(done.lock().unwrap().is_empty());
    waiting.try_iter().for_each(|work| work());
    assert_eq!(answer(&mut later), Poll::Ready(Ok(7)));
    assert_eq!(*done.lock().unwrap(), [1, 2]);

    drop(waiting);
    let mut ended = on_ui_thread(|| Ok(8));
    assert_eq!(answer(&mut ended), Poll::Ready(Err(DeviceError::Stopped)));
}

/// One test, because the runtime belongs to the whole process.
#[test]
fn background_work_answers_and_goes_on_without_a_listener() {
    let (sender, waiting) = mpsc::channel();
    install_background(move |work| sender.send(work).expect("the test listens"));
    let mut task = spawn(async { Ok(1) });
    let mut blocking = spawn_blocking(|| Err::<u8, _>(DeviceError::Unavailable));
    let (finished, was_finished) = mpsc::channel();
    drop(spawn(async move {
        finished.send(()).expect("the test listens");
        Ok(())
    }));
    for work in waiting.try_iter() {
        match work {
            BackgroundWork::Future(mut future) => {
                let context = &mut Context::from_waker(Waker::noop());
                assert!(future.as_mut().poll(context).is_ready());
            }
            BackgroundWork::Blocking(work) => work(),
            BackgroundWork::Sleep(_, reply) => reply.send(Ok(())),
        }
    }
    assert_eq!(answer(&mut task), Poll::Ready(Ok(1)));
    assert_eq!(
        answer(&mut blocking),
        Poll::Ready(Err(DeviceError::Unavailable))
    );
    was_finished
        .recv_timeout(Duration::ZERO)
        .expect("it ran to its end");
}

#[test]
fn a_hub_can_keep_events_until_someone_listens() {
    let hub = DeviceEventHub::keeping_unheard(2);
    hub.send(&1);
    hub.send(&2);
    hub.send(&3);
    let mut first = hub.subscribe(4);
    let mut second = hub.subscribe(4);
    hub.send(&4);
    assert_eq!(drain(&mut first), [2, 3, 4]);
    assert_eq!(drain(&mut second), [4]);
    drop((first, second));
    hub.send(&5);
    assert_eq!(drain(&mut hub.subscribe(4)), [5]);
}

/// One test, because the work belongs to the whole process.
#[test]
fn work_for_the_end_runs_once() {
    let (sender, ran) = mpsc::channel();
    for number in [1, 2] {
        let sender = sender.clone();
        at_quit(move || sender.send(number).expect("the test listens"));
    }
    assert!(ran.try_recv().is_err());
    run_at_quit();
    run_at_quit();
    assert_eq!(ran.try_iter().collect::<Vec<_>>(), [1, 2]);
}
