//! Background tasks: the scheduler over a system that a test plays, the file
//! that keeps schedules, and work that goes on after the user left.
//!
//! The host belongs to the process, so tests that install one take turns where
//! they share it.

use incular_platform::{
    CapabilitySupport,
    background::{
        self, BackgroundHost, BackgroundRequest, Capabilities, Clock, Conditions, FileStore,
        Schedule, TaskLock, Waiting, Work,
    },
    device::{BackgroundWork, DeviceError, DeviceFuture, install_background},
};
use std::{
    future::Future,
    pin::pin,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    task::{Context, Poll, Wake, Waker},
    thread,
    time::{Duration, Instant, SystemTime},
};

const SOON: Duration = Duration::from_millis(30);
const LONG: Duration = Duration::from_secs(10);

struct Unpark(thread::Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn block_on<T>(future: impl Future<Output = T>) -> T {
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut future = pin!(future);
    let end = Instant::now() + LONG;
    loop {
        if let Poll::Ready(answer) = future.as_mut().poll(&mut Context::from_waker(&waker)) {
            return answer;
        }
        assert!(Instant::now() < end, "no answer");
        thread::park_timeout(LONG);
    }
}

fn run_work_on_threads() {
    install_background(|work| {
        thread::spawn(move || match work {
            BackgroundWork::Future(future) => {
                let waker = Waker::from(Arc::new(Unpark(thread::current())));
                let mut future = future;
                while future
                    .as_mut()
                    .poll(&mut Context::from_waker(&waker))
                    .is_pending()
                {
                    thread::park();
                }
            }
            BackgroundWork::Blocking(work) => work(),
            BackgroundWork::Sleep(duration, reply) => {
                thread::sleep(duration);
                reply.send(Ok(()));
            }
        });
    });
}

/// A device whose state the test sets.
#[derive(Clone)]
struct Device(Arc<State>);

struct State {
    store: FileStore,
    online: AtomicBool,
    locked: AtomicBool,
    arranged: Mutex<Vec<Waiting>>,
    arrangements: AtomicU32,
    reports: Mutex<Vec<String>>,
    works: Mutex<Vec<Work>>,
}

impl Device {
    fn new(store: FileStore) -> Self {
        Self(Arc::new(State {
            store,
            online: AtomicBool::new(true),
            locked: AtomicBool::new(false),
            arranged: Mutex::default(),
            arrangements: AtomicU32::new(0),
            reports: Mutex::default(),
            works: Mutex::default(),
        }))
    }

    fn install(&self, clock: Clock) {
        let capabilities = Capabilities::new(CapabilitySupport::Supported)
            .charging(CapabilitySupport::Unsupported);
        background::install_host(capabilities, clock, self.clone());
    }

    fn arranged(&self) -> Vec<Waiting> {
        self.0.arranged.lock().unwrap().clone()
    }
}

impl BackgroundHost for Device {
    fn load(&self) -> DeviceFuture<Vec<String>> {
        self.0.store.load()
    }

    fn save(&self, name: &str, record: Option<String>) -> DeviceFuture<()> {
        self.0.store.save(name, record)
    }

    fn lock(&self, name: &str) -> DeviceFuture<Option<TaskLock>> {
        if self.0.locked.load(Ordering::SeqCst) {
            return DeviceFuture::ready(Ok(None));
        }
        self.0.store.lock(name)
    }

    fn conditions(&self) -> Conditions {
        Conditions {
            network: self.0.online.load(Ordering::SeqCst),
            charging: false,
        }
    }

    fn arrange(&self, tasks: &[Waiting]) -> Result<(), DeviceError> {
        *self.0.arranged.lock().unwrap() = tasks.to_vec();
        self.0.arrangements.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn finish(&self, work: &Work) -> Result<(), DeviceError> {
        self.0.works.lock().unwrap().push(work.clone());
        Ok(())
    }

    fn report(&self, name: &str, error: &str) {
        self.0
            .reports
            .lock()
            .unwrap()
            .push(format!("{name}: {error}"));
    }
}

/// The host, the tasks and the runner belong to the process.
fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    run_work_on_threads();
    turn
}

fn wait_until(what: &str, is_so: impl Fn() -> bool) {
    let end = Instant::now() + LONG;
    while !is_so() {
        assert!(Instant::now() < end, "never: {what}");
        thread::sleep(Duration::from_millis(1));
    }
}

/// Registers a task that sends how many runs failed before each run.
fn register(
    name: &str,
    result: impl Fn(u32) -> Result<(), String> + Send + Sync + 'static,
) -> mpsc::Receiver<u32> {
    let (sender, runs) = mpsc::channel();
    background::register(name, move |task| {
        let _ = sender.send(task.failures);
        let result = result(task.failures);
        async move { result }
    });
    runs
}

#[test]
fn tasks_run_once_or_again_and_again() {
    let _turn = turn();
    let once = register("once", |_| Ok(()));
    let often = register("often", |_| Ok(()));
    let device = Device::new(FileStore::new(None));
    device.install(Clock::App);
    block_on(background::schedule(Schedule::new("once"))).unwrap();
    assert_eq!(once.recv_timeout(LONG), Ok(0));

    let schedule = Schedule::new("often").every(SOON);
    block_on(background::schedule(schedule.clone())).unwrap();
    for _ in 0..3 {
        assert_eq!(often.recv_timeout(LONG), Ok(0));
    }
    block_on(background::cancel("often")).unwrap();
    wait_until("nothing is left", || device.arranged().is_empty());
    while often.try_recv().is_ok() {}
    assert!(often.recv_timeout(SOON * 3).is_err());
    assert!(once.try_recv().is_err());
}

#[test]
fn a_task_that_fails_runs_again_and_counts() {
    let _turn = turn();
    let runs = register("shaky", |failures| {
        if failures < 2 {
            Err("no luck".into())
        } else {
            Ok(())
        }
    });
    let device = Device::new(FileStore::new(None));
    device.install(Clock::App);
    block_on(background::schedule(Schedule::new("shaky").every(SOON))).unwrap();
    let failures: Vec<_> = (0..4).map(|_| runs.recv_timeout(LONG).unwrap()).collect();
    assert_eq!(failures, [0, 1, 2, 0]);
    // The fourth run may have failed by now too.
    assert_eq!(
        device.0.reports.lock().unwrap()[..2],
        ["shaky: no luck", "shaky: no luck"]
    );
    block_on(background::cancel("shaky")).unwrap();
}

#[test]
fn tasks_wait_for_what_they_need() {
    let _turn = turn();
    let runs = register("sync", |_| Ok(()));
    let device = Device::new(FileStore::new(None));
    device.0.online.store(false, Ordering::SeqCst);
    device.install(Clock::App);
    block_on(background::schedule(Schedule::new("sync").needs_network())).unwrap();
    assert!(runs.recv_timeout(SOON).is_err());
    device.0.online.store(true, Ordering::SeqCst);
    // Another page of the app has it.
    device.0.locked.store(true, Ordering::SeqCst);
    background::check();
    assert!(runs.recv_timeout(SOON).is_err());
    device.0.locked.store(false, Ordering::SeqCst);
    background::check();
    assert_eq!(runs.recv_timeout(LONG), Ok(0));

    // The device cannot tell.
    let charging = Schedule::new("sync").needs_charging();
    assert_eq!(
        block_on(background::schedule(charging)),
        Err(DeviceError::Unsupported)
    );
}

#[test]
fn what_makes_no_sense_is_an_error() {
    let _turn = turn();
    Device::new(FileStore::new(None)).install(Clock::App);
    for schedule in [
        Schedule::new("nobody registered this"),
        Schedule::new(""),
        Schedule::new("line\nbreak"),
        Schedule::new("always").every(Duration::ZERO),
    ] {
        let answer = block_on(background::schedule(schedule));
        assert!(
            matches!(answer, Err(DeviceError::Platform { .. })),
            "{answer:?}"
        );
    }
    assert!(block_on(background::run_now("nobody registered this")).is_err());
}

#[test]
fn schedules_outlive_the_app() {
    let _turn = turn();
    let directory = tempfile::tempdir().unwrap();
    let store = || FileStore::new(Some(directory.path().join("app")));
    let _runs = register("daily", |_| Ok(()));
    let _gone = register("gone", |_| Ok(()));
    let device = Device::new(store());
    device.install(Clock::System);
    let day = Duration::from_hours(24);
    block_on(background::schedule(Schedule::new("daily").every(day))).unwrap();
    block_on(background::schedule(Schedule::new("gone").after(day))).unwrap();
    let due = device.arranged()[0].due;

    // The next version of the app. A process registers no less than before, so
    // the file stands in for that: it names a task that nobody knows.
    let file = directory.path().join("app/background-tasks.json");
    let kept = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, kept.replace("gone", "dropped")).unwrap();
    let device = Device::new(store());
    device.install(Clock::System);
    wait_until("the schedule is arranged again", || {
        !device.arranged().is_empty()
    });
    let arranged = device.arranged();
    assert_eq!(arranged.len(), 1);
    assert_eq!(arranged[0].due, due);
    wait_until("the other is forgotten", || {
        !std::fs::read_to_string(&file).unwrap().contains("dropped")
    });

    // The same again changes nothing, and another starts over.
    block_on(background::schedule(Schedule::new("daily").every(day))).unwrap();
    assert_eq!(device.arranged()[0].due, due);
    block_on(background::schedule(Schedule::new("daily").every(day * 2))).unwrap();
    assert!(device.arranged()[0].due > due);

    // Something has damaged the file.
    std::fs::write(&file, "{").unwrap();
    assert_eq!(block_on(store().load()), Ok(Vec::new()));
}

#[test]
fn the_system_starts_tasks_by_name() {
    let _turn = turn();
    let runs = register("job", |_| Ok(()));
    let device = Device::new(FileStore::new(None));
    device.install(Clock::System);
    block_on(background::schedule(
        Schedule::new("job").every(Duration::from_hours(1)),
    ))
    .unwrap();
    let before = device.arranged()[0].due;
    assert!(runs.recv_timeout(SOON).is_err());
    block_on(background::run_task("job")).unwrap();
    assert_eq!(runs.try_recv(), Ok(0));
    let arranged = device.arranged();
    assert!(!arranged[0].running && arranged[0].due >= before);

    // It is not its time yet.
    block_on(background::run_due()).unwrap();
    assert!(runs.try_recv().is_err());
    // Without a schedule, there is nothing to run.
    block_on(background::cancel("job")).unwrap();
    block_on(background::run_task("job")).unwrap();
    assert!(runs.try_recv().is_err());
}

#[test]
fn a_stopped_task_is_dropped_and_runs_again() {
    struct Dropped(Arc<AtomicU32>);
    impl Drop for Dropped {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    let _turn = turn();
    let drops = Arc::new(AtomicU32::new(0));
    let (sender, runs) = mpsc::channel();
    let counted = drops.clone();
    background::register("endless", move |task| {
        let guard = Dropped(counted.clone());
        let _ = sender.send(task.failures);
        async move {
            std::future::pending::<()>().await;
            drop(guard);
            Ok::<_, String>(())
        }
    });
    let device = Device::new(FileStore::new(None));
    device.install(Clock::System);
    block_on(background::schedule(Schedule::new("endless"))).unwrap();
    let ended = background::run_due();
    assert_eq!(runs.recv_timeout(LONG), Ok(0));
    wait_until("the host knows that it runs", || {
        device.arranged().first().is_some_and(|task| task.running)
    });
    background::stop_all();
    block_on(ended).unwrap();
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert!(!device.arranged()[0].running);

    let ended = background::run_task("endless");
    assert_eq!(runs.recv_timeout(LONG), Ok(1));
    background::stop_task("endless");
    assert_eq!(block_on(ended), Err(DeviceError::Stopped));
    block_on(background::cancel("endless")).unwrap();
}

#[test]
fn a_task_can_run_at_once() {
    let _turn = turn();
    let runs = register("now", |_| Err("offline".into()));
    Device::new(FileStore::new(None)).install(Clock::App);
    assert_eq!(
        block_on(background::run_now("now")),
        Err(DeviceError::Platform {
            code: 0,
            message: "offline".into()
        })
    );
    assert_eq!(runs.try_recv(), Ok(0));
}

/// A task whose runs last until the test lets one end.
fn register_held(name: &str) -> (mpsc::Receiver<u32>, mpsc::Sender<()>) {
    let (sender, runs) = mpsc::channel();
    let (end, ends) = mpsc::channel::<()>();
    let ends = Arc::new(Mutex::new(ends));
    background::register(name, move |task| {
        let _ = sender.send(task.failures);
        let ends = ends.clone();
        async move {
            // Each run has a thread of its own here.
            ends.lock()
                .unwrap()
                .recv()
                .map_err(|error| error.to_string())
        }
    });
    (runs, end)
}

#[test]
fn a_task_that_brings_the_app_down_waits_at_the_next_start() {
    let _turn = turn();
    let (runs, end) = register_held("fatal");
    let directories = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let store = |app: usize| FileStore::new(Some(directories[app].path().to_owned()));
    Device::new(store(0)).install(Clock::App);
    block_on(background::schedule(Schedule::new("fatal"))).unwrap();
    assert_eq!(runs.recv_timeout(LONG), Ok(0));
    // What is left if the process ends here.
    let file = |app: usize| directories[app].path().join("background-tasks.json");
    std::fs::copy(file(0), file(1)).unwrap();
    end.send(()).unwrap();
    wait_until("the first app is done", || {
        !std::fs::read_to_string(file(0)).unwrap().contains("fatal")
    });

    let device = Device::new(store(1));
    device.install(Clock::App);
    // As the app does at each start.
    block_on(background::schedule(Schedule::new("fatal"))).unwrap();
    assert!(runs.recv_timeout(SOON).is_err());
    assert!(device.arranged()[0].due > SystemTime::now() + Duration::from_secs(20));
    block_on(background::cancel("fatal")).unwrap();
}

#[test]
fn a_task_asked_for_during_its_run_does_not_bring_the_app_down_at_every_start() {
    let _turn = turn();
    let (runs, end) = register_held("fatal again");
    let schedule = || block_on(background::schedule(Schedule::new("fatal again"))).unwrap();
    let mut left: Option<String> = None;
    for start in 0..3 {
        let store = FileStore::new(None);
        if let Some(left) = left.take() {
            let mut record: serde_json::Value = serde_json::from_str(&left).unwrap();
            let due = Duration::from_millis(record["due"].as_u64().unwrap());
            let due = SystemTime::UNIX_EPOCH + due;
            assert!(due > SystemTime::now() + Duration::from_secs(20) * start);
            // The user opens the app after that.
            record["due"] = 0.into();
            block_on(store.save("fatal again", Some(record.to_string()))).unwrap();
        }
        let device = Device::new(store);
        device.install(Clock::App);
        if start == 0 {
            schedule();
        }
        assert_eq!(runs.recv_timeout(LONG), Ok(start));
        // As the app does at each start, here while the task runs already.
        schedule();
        // What is left if the process ends here.
        left = block_on(device.load()).unwrap().pop();
        if start < 2 {
            block_on(background::cancel("fatal again")).unwrap();
            end.send(()).unwrap();
        }
    }
    // This time all goes well, so what the app asked for meanwhile comes next.
    end.send(()).unwrap();
    assert_eq!(runs.recv_timeout(LONG), Ok(0));
    end.send(()).unwrap();
    assert!(runs.recv_timeout(SOON).is_err());
}

#[test]
fn a_task_asked_for_during_a_run_that_fails_waits_like_any_other() {
    let _turn = turn();
    let (go, wait) = mpsc::channel::<()>();
    let wait = Mutex::new(wait);
    let runs = register("unlucky", move |_| {
        wait.lock().unwrap().recv().unwrap();
        Err("offline".into())
    });
    let device = Device::new(FileStore::new(None));
    device.install(Clock::App);
    let schedule = || block_on(background::schedule(Schedule::new("unlucky"))).unwrap();
    schedule();
    assert_eq!(runs.recv_timeout(LONG), Ok(0));
    schedule();
    go.send(()).unwrap();
    wait_until("the run has ended", || {
        !device.0.reports.lock().unwrap().is_empty()
            && device.arranged().iter().all(|task| !task.running)
    });
    assert!(runs.recv_timeout(SOON).is_err());
    assert!(device.arranged()[0].due > SystemTime::now() + Duration::from_secs(20));
    block_on(background::cancel("unlucky")).unwrap();
}

#[test]
fn a_clock_that_was_wrong_holds_tasks_up_no_longer_than_their_interval() {
    let _turn = turn();
    let _runs = register("sync", |_| Ok(()));
    let directory = tempfile::tempdir().unwrap();
    let store = || FileStore::new(Some(directory.path().to_owned()));
    let hours = Duration::from_hours(6);
    let schedule = Schedule::new("sync").every(hours);
    Device::new(store()).install(Clock::System);
    block_on(background::schedule(schedule)).unwrap();
    // The run before was in the year 2100.
    let mut record: serde_json::Value =
        serde_json::from_str(&block_on(store().load()).unwrap()[0]).unwrap();
    record["due"] = 4_102_444_800_000_u64.into();
    block_on(store().save("sync", Some(record.to_string()))).unwrap();

    let due = || {
        let device = Device::new(store());
        device.install(Clock::System);
        wait_until("the task is arranged", || !device.arranged().is_empty());
        device.arranged()[0].due
    };
    let first = due();
    assert!(first <= SystemTime::now() + hours);
    thread::sleep(Duration::from_millis(5));
    // It does not move on with the clock.
    assert_eq!(due(), first);
}

#[test]
fn a_task_scheduled_during_its_run_runs_again() {
    let _turn = turn();
    let (runs, end) = register_held("flush");
    let device = Device::new(FileStore::new(None));
    device.install(Clock::App);
    let flush = || block_on(background::schedule(Schedule::new("flush"))).unwrap();
    flush();
    assert_eq!(runs.recv_timeout(LONG), Ok(0));
    // The outbox has another message, which the run may have missed.
    flush();
    end.send(()).unwrap();
    assert_eq!(runs.recv_timeout(LONG), Ok(0));

    // The end of the cancelled run says nothing of the new schedule.
    block_on(background::cancel("flush")).unwrap();
    let later = Schedule::new("flush").after(Duration::from_hours(6));
    block_on(background::schedule(later)).unwrap();
    end.send(()).unwrap();
    wait_until("the run has ended", || {
        device.arranged().iter().all(|task| !task.running)
    });
    background::check();
    thread::sleep(SOON);
    let arranged = device.arranged();
    assert_eq!(arranged.len(), 1);
    assert!(arranged[0].due > SystemTime::now() + Duration::from_hours(5));
    block_on(background::cancel("flush")).unwrap();
}

#[test]
fn a_task_never_runs_twice_at_the_same_time() {
    let _turn = turn();
    let (runs, end) = register_held("sync");
    let device = Device::new(FileStore::new(None));
    device.install(Clock::App);
    // Someone presses the button twice.
    let presses = [background::run_now("sync"), background::run_now("sync")];
    assert_eq!(runs.recv_timeout(LONG), Ok(0));
    // Asked for after the run began, so it needs one of its own.
    block_on(background::schedule(Schedule::new("sync"))).unwrap();
    assert!(runs.recv_timeout(SOON).is_err());
    end.send(()).unwrap();
    for press in presses {
        assert_eq!(block_on(press), Ok(()));
    }
    assert_eq!(runs.recv_timeout(LONG), Ok(0));
    let press = background::run_now("sync");
    end.send(()).unwrap();
    assert_eq!(block_on(press), Ok(()));
    wait_until("the schedule is over", || device.arranged().is_empty());
    assert!(runs.recv_timeout(SOON).is_err());

    device.0.locked.store(true, Ordering::SeqCst);
    assert_eq!(
        block_on(background::run_now("sync")),
        Err(DeviceError::Busy)
    );
}

#[test]
fn two_copies_of_an_app_share_their_tasks() {
    let _turn = turn();
    let directory = tempfile::tempdir().unwrap();
    let copy = || FileStore::new(Some(directory.path().to_owned()));
    let (one, other) = (copy(), copy());
    block_on(one.save("sync", Some("1".into()))).unwrap();
    block_on(other.save("upload", Some("2".into()))).unwrap();
    block_on(one.save("sync", Some("3".into()))).unwrap();
    assert_eq!(block_on(other.load()).unwrap(), ["3", "2"]);

    let lock = block_on(one.lock("sync")).unwrap();
    assert!(lock.is_some());
    assert!(block_on(other.lock("sync")).unwrap().is_none());
    assert!(block_on(other.lock("upload")).unwrap().is_some());
    drop(lock);
    assert!(block_on(other.lock("sync")).unwrap().is_some());
}

#[test]
fn the_system_is_asked_again_after_it_started_the_app() {
    let _turn = turn();
    let _runs = register("heavy", |_| Ok(()));
    let device = Device::new(FileStore::new(None));
    device.0.online.store(false, Ordering::SeqCst);
    device.install(Clock::System);
    block_on(background::schedule(Schedule::new("heavy").needs_network())).unwrap();
    let before = device.0.arrangements.load(Ordering::SeqCst);
    // It cannot run, and nothing about it changes.
    block_on(background::run_due()).unwrap();
    assert!(device.0.arrangements.load(Ordering::SeqCst) > before);
}

#[test]
fn an_endless_interval_is_no_time_that_a_system_lacks() {
    let _turn = turn();
    let _runs = register("rare", |_| Ok(()));
    let device = Device::new(FileStore::new(None));
    device.install(Clock::System);
    block_on(background::schedule(
        Schedule::new("rare").every(Duration::MAX),
    ))
    .unwrap();
    let since = device.arranged()[0]
        .due
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap();
    // Windows counts steps of 100 nanoseconds since the year 1601 in 63 bits.
    let last = Duration::from_secs(i64::MAX as u64 / 10_000_000 - 11_644_473_600);
    assert!(since < last);
}

#[test]
fn work_reports_how_far_it_is() {
    let _turn = turn();
    let device = Device::new(FileStore::new(None));
    device.install(Clock::App);
    let (go, wait) = DeviceFuture::<()>::channel();
    let answer = background::finish("Uploading", |work| async move {
        wait.await?;
        work.progress(0.5);
        // Nobody would see the difference.
        work.progress(0.501);
        work.message("1 of 2");
        work.message("1 of 2");
        work.progress(f32::NAN);
        work.progress(7.0);
        Ok(42)
    });
    wait_until("the host hears of it", || {
        !device.0.works.lock().unwrap().is_empty()
    });
    let work = device.0.works.lock().unwrap()[0].clone();
    assert_eq!(
        (work.title(), work.percent(), work.ended()),
        ("Uploading", None, None)
    );
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    work.watch(move |work| {
        log.lock()
            .unwrap()
            .push((work.percent(), work.line(), work.ended()))
    });
    go.send(Ok(()));
    assert_eq!(block_on(answer), Ok(42));
    let line = String::from("1 of 2");
    assert_eq!(
        *seen.lock().unwrap(),
        [
            (Some(50), String::new(), None),
            (Some(50), line.clone(), None),
            (Some(0), line.clone(), None),
            (Some(100), line.clone(), None),
            (Some(100), line, Some(true)),
        ]
    );
}

#[test]
fn work_can_be_stopped_and_refused() {
    let _turn = turn();
    let _background = background::fake(|request| {
        if let BackgroundRequest::Finish { work, reply } = request {
            if work.title() == "Refused" {
                reply.send(Err(DeviceError::Busy));
            } else {
                reply.send(Ok(()));
                work.stop();
            }
        }
    });
    let stopped = background::finish("Endless", |_| std::future::pending::<Result<(), _>>());
    assert_eq!(block_on(stopped), Err(DeviceError::Stopped));
    let refused = background::finish("Refused", |_| async { Ok(()) });
    assert_eq!(block_on(refused), Err(DeviceError::Busy));
}

#[test]
fn a_fake_says_what_the_system_can_do() {
    let _turn = turn();
    let _background = background::fake(|request| {
        if let BackgroundRequest::Capabilities { reply } = request {
            reply.send(Ok(Capabilities::new(CapabilitySupport::Supported)
                .closed(CapabilitySupport::Unsupported)));
        }
    });
    assert!(background::capabilities().network.is_supported());
    assert!(!background::capabilities().closed.is_supported());
}
