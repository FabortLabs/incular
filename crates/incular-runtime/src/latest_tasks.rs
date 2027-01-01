//! Background work of which only the newest per key matters.

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    fmt,
    future::Future,
    hash::Hash,
    rc::Rc,
};

use incular_core::fast_hash::FastHashMap;
use thiserror::Error;

use crate::{
    ReactiveRootId, Runtime,
    reactive::current_task_owner,
    tasks::{RuntimeSpawner, TaskFailure, TaskHandle, TaskScope},
};

const DEFAULT_WAITING: usize = 1024;

/// Runs background work of which only the newest per key matters, a few jobs
/// at a time.
///
/// Starting work for a key replaces what that key asked for before: a waiting
/// job is dropped without running, and a running one is cancelled. The result
/// of a replaced job never arrives, so a slow answer cannot overwrite a newer
/// one. Use it for previews, searches and other work that is safe to skip.
/// Never use it to save, send or otherwise change something: such a job may
/// not run, or may run halfway.
///
/// ```
/// use incular_runtime::{LatestTasks, Signal};
///
/// // One preview per document, at most two at a time.
/// let previews = LatestTasks::<u64>::new(2);
/// let shown = Signal::new(String::new());
///
/// let edited = {
///     let (previews, shown) = (previews.clone(), shown.clone());
///     move |document: u64, text: String| {
///         let shown = shown.clone();
///         previews.run_blocking(
///             document,
///             move |job| {
///                 let mut preview = String::new();
///                 for line in text.lines() {
///                     if job.is_cancelled() {
///                         break;
///                     }
///                     preview.push_str(line.trim());
///                 }
///                 preview
///             },
///             move |preview, _| {
///                 shown.set(preview.unwrap_or_default());
///             },
///         )
///     }
/// };
/// // Call `previews.mount()` in a builder of the window first.
/// assert!(edited(7, "text".into()).is_err());
/// ```
///
/// # Limits
///
/// Each key has at most one running and one waiting job. A key that waits
/// keeps its place when newer work replaces its job, and one that just ran
/// goes behind the others, so a busy key cannot hold up the rest. Blocking
/// work that has started cannot be interrupted: it takes up its place until it
/// returns, and the newest job of its key starts after it. Long work should
/// therefore check [`TaskHandle::is_cancelled`].
///
/// # Lifetime
///
/// Clones share the jobs and the limits. All work belongs to the window whose
/// builder called [`Self::mount`]: it is dropped or cancelled when that window
/// closes, its root is replaced or the application stops. If several windows
/// mounted it, the first of them owns the work until it closes. A builder
/// below the root does not end the work when it leaves; call [`Self::cancel`]
/// for what only that part of the page needs.
///
/// For a single operation with a state to show, use [`Action`](crate::Action).
pub struct LatestTasks<K> {
    inner: Rc<Inner<K>>,
}

impl<K> Clone for LatestTasks<K> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<K> fmt::Debug for LatestTasks<K> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LatestTasks")
            .field("running", &self.running())
            .field("waiting", &self.waiting())
            .finish_non_exhaustive()
    }
}

/// Why [`LatestTasks`] did not take a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum LatestTasksError {
    /// No open window has mounted the tasks.
    #[error("no open window has mounted these tasks")]
    NotMounted,
    /// Too many other keys wait already. What the key asked for before is
    /// still going to run.
    #[error("too many keys are waiting already")]
    Full,
}

/// Starts a job that has got its turn.
type Job<K> = Box<dyn FnOnce(&Rc<Inner<K>>, K, &Owner) -> TaskHandle>;

struct Inner<K> {
    max_running: usize,
    max_waiting: Cell<usize>,
    state: RefCell<State<K>>,
    /// Set while jobs are started. A job that ends at once, because its scope
    /// was cancelled meanwhile, then leaves the next start to that loop.
    starting: Cell<bool>,
}

struct State<K> {
    /// The first live one owns the work, the others are there to follow it.
    owners: VecDeque<Owner>,
    slots: FastHashMap<K, Slot<K>>,
    /// The keys whose job waits for a turn. A key whose earlier job still runs
    /// is not among them.
    turns: VecDeque<K>,
    running: usize,
    waiting: usize,
}

#[derive(Clone)]
struct Owner {
    root: ReactiveRootId,
    spawner: RuntimeSpawner,
    scope: TaskScope,
}

struct Slot<K> {
    running: Running,
    next: Option<Job<K>>,
}

enum Running {
    No,
    Starting,
    Yes(TaskHandle),
}

impl<K: Clone + Eq + Hash + 'static> LatestTasks<K> {
    /// Allows `running` jobs at a time, at least one.
    #[must_use]
    pub fn new(running: usize) -> Self {
        Self {
            inner: Rc::new(Inner {
                max_running: running.max(1),
                max_waiting: Cell::new(DEFAULT_WAITING),
                state: RefCell::new(State {
                    owners: VecDeque::new(),
                    slots: FastHashMap::default(),
                    turns: VecDeque::new(),
                    running: 0,
                    waiting: 0,
                }),
                starting: Cell::new(false),
            }),
        }
    }

    /// How many jobs may wait, each of another key; 1024 unless set. Work for
    /// further keys is refused with [`LatestTasksError::Full`].
    #[must_use]
    pub fn max_waiting(self, jobs: usize) -> Self {
        self.inner.max_waiting.set(jobs);
        self
    }

    /// Ties the work to the window that builds now, unless another one owns it
    /// already: then this one takes over when that closes. Returns whether work
    /// can be started, which is false outside a build. Calling it again in the
    /// next build changes nothing.
    pub fn mount(&self) -> bool {
        let current = current_task_owner();
        let (mounted, dropped) = {
            let mut state = self.inner.state.borrow_mut();
            let dropped = state.forget_gone_owners();
            if let Some((root, spawner, scope)) = current
                && state.owners.iter().all(|owner| owner.root != root)
            {
                state.owners.push_back(Owner {
                    root,
                    spawner,
                    scope,
                });
            }
            (!state.owners.is_empty(), dropped)
        };
        drop(dropped);
        mounted
    }

    /// Runs `future` in place of what `key` asked for before, and hands its
    /// result to `complete` on the UI thread.
    ///
    /// `complete` does not run if newer work for the key replaces this, if it
    /// is cancelled or if its window closes. To wait for a pause in the
    /// input, start the future with [`sleep`](crate::sleep).
    ///
    /// # Errors
    ///
    /// Nothing changes if the tasks are not mounted or too many keys wait.
    pub fn run<F, T>(
        &self,
        key: K,
        future: F,
        complete: impl FnOnce(Result<T, TaskFailure>, &mut Runtime) + 'static,
    ) -> Result<(), LatestTasksError>
    where
        F: Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
        self.submit(
            key,
            Box::new(|inner, key, owner| {
                let (finished, discarded) = inner.clone().ends(key);
                owner.spawner.spawn_tracked(
                    &owner.scope,
                    future,
                    move |result, runtime| {
                        finished();
                        complete(result, runtime);
                    },
                    discarded,
                )
            }),
        )
    }

    /// Runs `work` as [`Self::run`] does, on a thread that may block. In
    /// browsers it runs on the page's thread, after the current event.
    ///
    /// `work` gets its own handle and can stop early once that
    /// [is cancelled](TaskHandle::is_cancelled).
    ///
    /// # Errors
    ///
    /// Nothing changes if the tasks are not mounted or too many keys wait.
    pub fn run_blocking<T: Send + 'static>(
        &self,
        key: K,
        work: impl FnOnce(&TaskHandle) -> T + Send + 'static,
        complete: impl FnOnce(Result<T, TaskFailure>, &mut Runtime) + 'static,
    ) -> Result<(), LatestTasksError> {
        self.submit(
            key,
            Box::new(|inner, key, owner| {
                let (finished, discarded) = inner.clone().ends(key);
                owner.spawner.spawn_blocking_tracked(
                    &owner.scope,
                    work,
                    move |result, runtime| {
                        finished();
                        complete(result, runtime);
                    },
                    discarded,
                )
            }),
        )
    }

    /// Drops the waiting job of `key` and cancels the running one. True if
    /// there was a job whose result can no longer arrive.
    pub fn cancel(&self, key: &K) -> bool {
        let (waiting, running) = {
            let mut state = self.inner.state.borrow_mut();
            let Some(slot) = state.slots.get_mut(key) else {
                return false;
            };
            let waiting = slot.next.take();
            let running = slot.running.handle();
            if waiting.is_some() {
                state.waiting -= 1;
                if let Some(turn) = state.turns.iter().position(|turn| turn == key) {
                    state.turns.remove(turn);
                    state.slots.remove(key);
                }
            }
            (waiting, running)
        };
        let running = running.filter(|running| !running.is_cancelled());
        if let Some(running) = &running {
            running.cancel();
        }
        waiting.is_some() || running.is_some()
    }

    fn submit(&self, key: K, job: Job<K>) -> Result<(), LatestTasksError> {
        let dropped = self.inner.state.borrow_mut().forget_gone_owners();
        drop(dropped);
        let (replaced, running) = {
            let mut state = self.inner.state.borrow_mut();
            let state = &mut *state;
            if state.owners.is_empty() {
                return Err(LatestTasksError::NotMounted);
            }
            let slot = state.slots.get(&key);
            let must_wait = state.running >= self.inner.max_running
                || slot.is_some_and(|slot| !matches!(slot.running, Running::No));
            if must_wait
                && slot.is_none_or(|slot| slot.next.is_none())
                && state.waiting >= self.inner.max_waiting.get()
            {
                return Err(LatestTasksError::Full);
            }
            let slot = state.slots.entry(key.clone()).or_insert(Slot {
                running: Running::No,
                next: None,
            });
            let replaced = slot.next.replace(job);
            if replaced.is_none() {
                state.waiting += 1;
                if matches!(slot.running, Running::No) {
                    state.turns.push_back(key);
                }
            }
            (replaced, slot.running.handle())
        };
        // What the job captured may do anything when it is dropped.
        drop(replaced);
        if let Some(running) = running {
            running.cancel();
        }
        self.inner.start_waiting();
        Ok(())
    }
}

impl<K> LatestTasks<K> {
    /// Jobs that have started and not ended, including blocking ones that were
    /// replaced or cancelled.
    #[must_use]
    pub fn running(&self) -> usize {
        self.inner.state.borrow().running
    }

    /// Jobs that wait for a turn.
    #[must_use]
    pub fn waiting(&self) -> usize {
        self.inner.state.borrow().waiting
    }
}

impl Running {
    fn handle(&self) -> Option<TaskHandle> {
        match self {
            Self::Yes(handle) => Some(handle.clone()),
            Self::No | Self::Starting => None,
        }
    }
}

impl<K: Clone + Eq + Hash> State<K> {
    /// Drops owners that are gone. The work of the first one goes with it: what
    /// waited is returned, for the caller to drop when nothing is borrowed.
    fn forget_gone_owners(&mut self) -> Vec<Job<K>> {
        let owner_gone = self
            .owners
            .front()
            .is_some_and(|owner| owner.scope.is_cancelled());
        self.owners.retain(|owner| !owner.scope.is_cancelled());
        if owner_gone {
            self.drop_waiting()
        } else {
            Vec::new()
        }
    }

    /// Takes out all waiting jobs.
    fn drop_waiting(&mut self) -> Vec<Job<K>> {
        self.turns.clear();
        self.waiting = 0;
        let dropped = self
            .slots
            .values_mut()
            .filter_map(|slot| slot.next.take())
            .collect();
        self.slots
            .retain(|_, slot| !matches!(slot.running, Running::No));
        dropped
    }

    fn next_job(&mut self, max_running: usize) -> Option<(K, Job<K>, Owner)> {
        if self.running >= max_running {
            return None;
        }
        let owner = self.owners.front()?.clone();
        let key = self.turns.pop_front()?;
        let slot = self.slots.get_mut(&key).expect("a waiting key has a slot");
        let job = slot.next.take().expect("a waiting key has a job");
        slot.running = Running::Starting;
        self.waiting -= 1;
        self.running += 1;
        Some((key, job, owner))
    }
}

impl<K: Clone + Eq + Hash + 'static> Inner<K> {
    /// What to call when the job of `key` ends: with a result, or without.
    fn ends(self: Rc<Self>, key: K) -> (impl FnOnce() + 'static, impl FnOnce() + 'static) {
        let (inner, same_key) = (self.clone(), key.clone());
        (move || self.ended(&key), move || inner.ended(&same_key))
    }

    fn ended(self: &Rc<Self>, key: &K) {
        {
            let mut state = self.state.borrow_mut();
            state.running -= 1;
            if let Some(slot) = state.slots.get_mut(key) {
                slot.running = Running::No;
                if slot.next.is_some() {
                    state.turns.push_back(key.clone());
                } else {
                    state.slots.remove(key);
                }
            }
        }
        self.start_waiting();
    }

    fn start_waiting(self: &Rc<Self>) {
        if self.starting.replace(true) {
            return;
        }
        while let Some((key, job, owner)) = self.next_job() {
            let handle = job(self, key.clone(), &owner);
            let mut state = self.state.borrow_mut();
            if let Some(slot) = state.slots.get_mut(&key)
                && matches!(slot.running, Running::Starting)
            {
                slot.running = Running::Yes(handle);
            }
        }
        self.starting.set(false);
    }

    fn next_job(&self) -> Option<(K, Job<K>, Owner)> {
        let (dropped, next) = {
            let mut state = self.state.borrow_mut();
            let state = &mut *state;
            (state.forget_gone_owners(), state.next_job(self.max_running))
        };
        drop(dropped);
        next
    }
}
