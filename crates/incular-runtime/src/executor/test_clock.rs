//! Opt-in deterministic test executor. Only TestApp enters a clock.
//! Polls ready framework tasks on the owning test thread, rather than racing
//! their first poll against a clock advance on an unrelated worker.
use super::{Completion, Duration, Future, TaskFailure};
use crate::tasks::MaybeSend;
use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    marker::PhantomData,
    panic::{AssertUnwindSafe, catch_unwind},
    pin::Pin,
    rc::Rc,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, Wake, Waker},
};

#[cfg(not(target_arch = "wasm32"))]
use super::native::{AbortHandle as HostAbort, Executor as HostExecutor};
#[cfg(target_arch = "wasm32")]
use super::web::{AbortHandle as HostAbort, Executor as HostExecutor};

#[derive(Default)]
struct Timers {
    now: Duration,
    next: u64,
    sleepers: BTreeMap<(Duration, u64), Waker>,
}

#[derive(Default)]
struct SharedClock {
    timers: Mutex<Timers>,
    ready: AtomicBool,
}

/// A clock owned by one headless application; normal apps never enter it.
/// Installs only during headless construction and polls, not globally.
#[doc(hidden)]
#[derive(Clone, Default)]
pub struct TestClock {
    shared: Arc<SharedClock>,
    tasks: Rc<RefCell<VecDeque<Box<dyn ErasedTask>>>>,
}

thread_local! {
    static ACTIVE: RefCell<Option<TestClock>> = const { RefCell::new(None) };
}

#[doc(hidden)]
pub struct TestClockScope {
    previous: Option<TestClock>,
    _thread: PhantomData<Rc<()>>,
}
impl Drop for TestClockScope {
    fn drop(&mut self) {
        ACTIVE.with_borrow_mut(|clock| *clock = self.previous.take());
    }
}

impl TestClock {
    pub fn enter(&self) -> TestClockScope {
        TestClockScope {
            previous: ACTIVE.with_borrow_mut(|clock| clock.replace(self.clone())),
            _thread: PhantomData,
        }
    }

    fn active() -> Option<Self> {
        ACTIVE.with_borrow(Clone::clone)
    }

    pub fn advance(&self, delta: Duration) {
        let wakers = {
            let mut timers = self.shared.timers.lock().expect("test timer mutex");
            timers.now = timers.now.saturating_add(delta);
            let mut due = Vec::new();
            while timers
                .sleepers
                .first_key_value()
                .is_some_and(|(&(deadline, _), _)| deadline <= timers.now)
            {
                due.push(timers.sleepers.pop_first().expect("due timer").1);
            }
            due
        };
        for waker in wakers {
            waker.wake();
        }
    }

    pub fn next_timer(&self) -> Option<Duration> {
        let timers = self.shared.timers.lock().expect("test timer mutex");
        timers
            .sleepers
            .first_key_value()
            .map(|(&(deadline, _), _)| deadline.saturating_sub(timers.now))
    }

    pub fn has_ready_work(&self) -> bool {
        self.shared.ready.load(Ordering::Acquire)
    }

    /// One bounded pass, FIFO among ready tasks. A task can yield or schedule
    /// more work without recursively polling it in the same pass.
    pub fn pump(&self) -> bool {
        let _scope = self.enter();
        self.shared.ready.store(false, Ordering::Release);
        let mut jobs = self.tasks.take();
        let mut remaining = jobs.len();
        let mut budget = 1024;
        let mut completed = false;
        while remaining > 0 && budget > 0 {
            remaining -= 1;
            let mut job = jobs.pop_front().expect("remaining task");
            if job.signal().ready.swap(false, Ordering::AcqRel) {
                budget -= 1;
                if job.turn() {
                    completed = true;
                    continue;
                }
            }
            jobs.push_back(job);
        }
        // Tasks scheduled by a poll belong to the next turn. No queue borrow
        // survives a user future, a completion, or a future destructor.
        jobs.append(&mut self.tasks.take());
        if jobs
            .iter()
            .any(|job| job.signal().ready.load(Ordering::Acquire))
        {
            self.shared.ready.store(true, Ordering::Release);
        }
        self.tasks.replace(jobs);
        completed
    }

    fn cancel_owner(&self, owner: &Arc<()>) {
        let mut jobs = self.tasks.take();
        let mut remaining = VecDeque::new();
        for mut job in jobs.drain(..) {
            if Arc::ptr_eq(job.owner(), owner) {
                job.cancel();
            } else {
                remaining.push_back(job);
            }
        }
        remaining.append(&mut self.tasks.take());
        self.tasks.replace(remaining);
    }

    fn spawn<F, T>(
        &self,
        owner: Arc<()>,
        future: F,
        complete: Completion<T>,
        #[cfg(not(target_arch = "wasm32"))] runtime: tokio::runtime::Handle,
    ) -> AbortHandle
    where
        F: Future<Output = T> + 'static,
        T: Send + 'static,
    {
        let signal = Arc::new(TaskSignal {
            clock: Arc::downgrade(&self.shared),
            ready: AtomicBool::new(true),
            aborted: AtomicBool::new(false),
        });
        self.tasks.borrow_mut().push_back(Box::new(Job {
            owner,
            signal: signal.clone(),
            future: Some(Box::pin(future)),
            complete: Some(complete),
            #[cfg(not(target_arch = "wasm32"))]
            runtime,
        }));
        self.shared.ready.store(true, Ordering::Release);
        AbortHandle::Test(signal)
    }
}

/// Construct the timer synchronously, keeping only Send state across await.
pub(super) fn virtual_sleep(duration: Duration) -> Option<Sleep> {
    let clock = TestClock::active()?.shared;
    let key = {
        let mut timers = clock.timers.lock().expect("test timer mutex");
        let key = (timers.now.saturating_add(duration), timers.next);
        timers.next = timers
            .next
            .checked_add(1)
            .expect("test timer identity exhausted");
        key
    };
    Some(Sleep { clock, key })
}

pub(super) struct Sleep {
    clock: Arc<SharedClock>,
    key: (Duration, u64),
}
impl Future for Sleep {
    type Output = ();
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let mut timers = self.clock.timers.lock().expect("test timer mutex");
        if self.key.0 <= timers.now {
            timers.sleepers.remove(&self.key);
            Poll::Ready(())
        } else {
            timers.sleepers.insert(self.key, cx.waker().clone());
            Poll::Pending
        }
    }
}
impl Drop for Sleep {
    fn drop(&mut self) {
        self.clock
            .timers
            .lock()
            .expect("test timer mutex")
            .sleepers
            .remove(&self.key);
    }
}

pub(crate) struct TaskSignal {
    clock: Weak<SharedClock>,
    ready: AtomicBool,
    aborted: AtomicBool,
}
impl Wake for TaskSignal {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.ready.store(true, Ordering::Release);
        if let Some(clock) = self.clock.upgrade() {
            clock.ready.store(true, Ordering::Release);
        }
    }
}

trait ErasedTask {
    fn signal(&self) -> &Arc<TaskSignal>;
    fn owner(&self) -> &Arc<()>;
    /// True when it is done, including cancellation or panic.
    fn turn(&mut self) -> bool;
    fn cancel(&mut self);
}
struct Job<F, T> {
    owner: Arc<()>,
    signal: Arc<TaskSignal>,
    future: Option<Pin<Box<F>>>,
    complete: Option<Completion<T>>,
    #[cfg(not(target_arch = "wasm32"))]
    runtime: tokio::runtime::Handle,
}
impl<F: Future<Output = T>, T> ErasedTask for Job<F, T> {
    fn signal(&self) -> &Arc<TaskSignal> {
        &self.signal
    }
    fn owner(&self) -> &Arc<()> {
        &self.owner
    }
    fn turn(&mut self) -> bool {
        if self.signal.aborted.load(Ordering::Acquire) {
            self.cancel();
            return true;
        }
        // Real Tokio I/O and explicitly spawned external work still have a
        // runtime to enter. Only framework sleep is replaced in this scope.
        #[cfg(not(target_arch = "wasm32"))]
        let _runtime = self.runtime.enter();
        let waker = Waker::from(self.signal.clone());
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            self.future
                .as_mut()
                .expect("live task")
                .as_mut()
                .poll(&mut Context::from_waker(&waker))
        }));
        let result = match outcome {
            Ok(Poll::Pending) => return false,
            Ok(Poll::Ready(value)) => Ok(value),
            Err(_) => Err(TaskFailure::Panicked),
        };
        let dropped = catch_unwind(AssertUnwindSafe(|| drop(self.future.take())));
        if let Some(complete) = self.complete.take() {
            complete(if dropped.is_err() {
                Err(TaskFailure::Panicked)
            } else {
                result
            });
        }
        true
    }
    fn cancel(&mut self) {
        let dropped = catch_unwind(AssertUnwindSafe(|| drop(self.future.take())));
        if let Some(complete) = self.complete.take() {
            complete(Err(if dropped.is_err() {
                TaskFailure::Panicked
            } else {
                TaskFailure::Cancelled
            }));
        }
    }
}

pub(crate) enum AbortHandle {
    Host(HostAbort),
    Test(Arc<TaskSignal>),
}
impl AbortHandle {
    pub(crate) fn abort(&self) {
        match self {
            Self::Host(handle) => handle.abort(),
            Self::Test(signal) => {
                signal.aborted.store(true, Ordering::Release);
                signal.wake_by_ref();
            }
        }
    }
}

pub(crate) struct Executor {
    host: HostExecutor,
    test: Option<(TestClock, Arc<()>)>,
}
impl Executor {
    pub(crate) fn new() -> Self {
        Self {
            host: HostExecutor::new(),
            test: TestClock::active().map(|clock| (clock, Arc::new(()))),
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn handle(&self) -> tokio::runtime::Handle {
        self.host.handle()
    }
    pub(crate) fn spawn<F, T>(&self, future: F, complete: Completion<T>) -> AbortHandle
    where
        F: Future<Output = T> + MaybeSend + 'static,
        T: Send + 'static,
    {
        if let Some((clock, owner)) = &self.test {
            clock.spawn(
                owner.clone(),
                future,
                complete,
                #[cfg(not(target_arch = "wasm32"))]
                self.host.handle(),
            )
        } else {
            AbortHandle::Host(self.host.spawn(future, complete))
        }
    }
    pub(crate) fn spawn_blocking<T>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        complete: Completion<T>,
    ) -> AbortHandle
    where
        T: Send + 'static,
    {
        #[cfg(target_arch = "wasm32")]
        if self.test.is_some() {
            return self.spawn(async move { work() }, complete);
        }
        AbortHandle::Host(self.host.spawn_blocking(work, complete))
    }
    pub(crate) fn shutdown(&mut self) {
        if let Some((clock, owner)) = self.test.take() {
            clock.cancel_owner(&owner);
        }
        self.host.shutdown();
    }
}
