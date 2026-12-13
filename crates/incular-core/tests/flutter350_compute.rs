#![cfg(not(target_arch = "wasm32"))]

use std::{
    future::{Future, poll_fn},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    task::{Context, Poll, Wake, Waker},
    thread,
    time::{Duration, Instant},
};

use incular_core::{ComputeError, ComputeOptions, IS_WEB, compute};

const TIMEOUT: Duration = Duration::from_secs(3);

struct NotifyThread(thread::Thread);

impl Wake for NotifyThread {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn wait<T>(task: impl Future<Output = T>) -> T {
    let mut task = std::pin::pin!(task);
    let waker = Waker::from(Arc::new(NotifyThread(thread::current())));
    let mut context = Context::from_waker(&waker);
    let deadline = Instant::now() + TIMEOUT;
    loop {
        match task.as_mut().poll(&mut context) {
            Poll::Ready(result) => return result,
            Poll::Pending => {
                let remaining = deadline.saturating_duration_since(Instant::now());
                assert!(!remaining.is_zero(), "worker result did not arrive");
                thread::park_timeout(remaining);
            }
        }
    }
}

#[test]
fn sync_async_and_nested_computations_preserve_values_failures_and_worker_identity() {
    let caller = thread::current().id();
    let workers = ComputeOptions::default().debug_label("debug_name");
    let (worker, name, number) = wait(workers.clone().spawn(0, |input| {
        Ok::<_, u32>((
            thread::current().id(),
            thread::current().name().unwrap().to_owned(),
            input + 1,
        ))
    }))
    .unwrap();
    assert_ne!(worker, caller);
    assert_eq!((name.as_str(), number), ("debug_name", 1));
    assert!(matches!(
        wait(compute(0, |_| Err::<(), _>(2))),
        Err(ComputeError::Callback(2))
    ));
    assert!(
        matches!(wait(compute(0, |_| -> Result<(), ()> { panic!("remote numeric operation"); })), Err(ComputeError::Panicked(message)) if message == "remote numeric operation")
    );

    let result = workers.clone().spawn_async(9, |number| async move {
        let local = std::rc::Rc::new(number);
        let mut yielded = false;
        poll_fn(|context| {
            if std::mem::replace(&mut yielded, true) {
                Poll::Ready(())
            } else {
                context.waker().wake_by_ref();
                Poll::Pending
            }
        })
        .await;
        Ok::<_, u32>(*local + 1)
    });
    assert_eq!(wait(result).unwrap(), 10);

    let nested = workers.clone().spawn_async(9, |value| async move {
        let child = compute(value, |value| Ok::<_, ()>(value + 1))
            .await
            .unwrap();
        Ok::<_, ()>(child * child)
    });
    assert_eq!(wait(nested).unwrap(), 100);
    let optional = compute((), |_| Ok::<Option<u32>, ()>(None));
    assert_eq!(wait(optional).unwrap(), None);
    let square = |value: u32| Ok::<u32, ()>(value * value);
    assert_eq!(wait(compute(10, square)).unwrap(), 100);
    let factor = 10_u32;
    assert_eq!(
        wait(compute(10, move |value| Ok::<_, ()>(value * factor))).unwrap(),
        100
    );
    assert!(matches!(
        wait(
            workers
                .debug_label("bad\0name")
                .spawn(0, |_| Ok::<_, ()>(()))
        ),
        Err(ComputeError::Spawn(_))
    ));
}

#[test]
fn an_owned_message_and_its_channel_close_when_work_finishes() {
    let (sender, receiver) = mpsc::channel();
    let task = compute(sender, |input| {
        input.send(7).unwrap();
        Ok::<_, ()>(3)
    });
    assert_eq!(wait(task).unwrap(), 3);
    assert_eq!(receiver.recv_timeout(TIMEOUT).unwrap(), 7);
    assert_eq!(
        receiver.recv_timeout(TIMEOUT),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
}

#[test]
fn a_typed_error_releases_the_workers_owned_channel_too() {
    let (sender, receiver) = mpsc::channel::<u32>();
    let task = compute(sender, |input| {
        drop(input);
        Err::<(), _>("callback error")
    });
    assert!(matches!(
        wait(task),
        Err(ComputeError::Callback("callback error"))
    ));
    assert_eq!(
        receiver.recv_timeout(TIMEOUT),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
}

struct WakeCount(Arc<AtomicUsize>);
impl Wake for WakeCount {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn dropping_a_result_handle_releases_its_waker_without_interrupting_the_worker() {
    let (gate, permit) = mpsc::channel();
    let (done, finished) = mpsc::channel();
    let mut task = Box::pin(compute((permit, done), |(permit, done)| {
        permit.recv_timeout(TIMEOUT).unwrap();
        done.send(()).unwrap();
        Ok::<_, ()>(())
    }));
    let wakes = Arc::new(AtomicUsize::new(0));
    let observed = Arc::new(WakeCount(wakes.clone()));
    let waker = Waker::from(observed.clone());
    let mut context = Context::from_waker(&waker);
    assert!(task.as_mut().poll(&mut context).is_pending());
    assert_eq!(Arc::strong_count(&observed), 3);
    drop(task);
    assert_eq!(
        Arc::strong_count(&observed),
        2,
        "the discarded receiver releases its waker immediately"
    );
    gate.send(()).unwrap();
    finished.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(
        finished.recv_timeout(TIMEOUT),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
    assert_eq!(wakes.load(Ordering::SeqCst), 0);
}

#[test]
fn the_native_test_target_is_not_web() {
    assert!(!std::hint::black_box(IS_WEB));
}
