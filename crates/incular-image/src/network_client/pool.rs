//! The few threads that download and decode pictures for one loader.

use std::{
    collections::VecDeque,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

type Job = Box<dyn FnOnce() + Send>;

/// How long a thread waits for another picture before it ends.
const IDLE: Duration = Duration::from_secs(10);

/// What a download shares with others, which limits how many run together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Share {
    /// The server. One that is slow holds only some of the threads.
    pub host: String,
    /// The request. The same picture in another size waits for the first,
    /// and then usually finds it on disk.
    pub picture: u64,
}

/// Runs jobs in order on at most a fixed number of threads, which start when
/// needed. A feed of hundreds of pictures therefore opens a few connections
/// and holds a few downloads in memory, not hundreds.
pub struct Pool {
    shared: Arc<Shared>,
    most_threads: usize,
}

struct Shared {
    state: Mutex<State>,
    ready: Condvar,
    most_per_host: usize,
}

struct Queued {
    share: Option<Share>,
    job: Job,
}

#[derive(Default)]
struct State {
    jobs: VecDeque<Queued>,
    running: Vec<Share>,
    threads: usize,
    idle: usize,
    closed: bool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        // No job runs under the lock, so a poisoned state is still whole.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn work(&self) {
        while let Some(Queued { share, job }) = self.next() {
            // The job reports its own end when dropped; the thread lives on.
            let _ = catch_unwind(AssertUnwindSafe(job));
            if let Some(share) = share {
                // At most one waiting job can start now, and this thread
                // takes it.
                let mut state = self.lock();
                let ended = state.running.iter().position(|running| *running == share);
                state
                    .running
                    .swap_remove(ended.expect("a running job is counted"));
            }
        }
    }

    fn may_start(&self, share: Option<&Share>, running: &[Share]) -> bool {
        share.is_none_or(|share| {
            let same_host = running.iter().filter(|other| other.host == share.host);
            same_host.count() < self.most_per_host
                && running.iter().all(|other| other.picture != share.picture)
        })
    }

    /// Whether more than `threads` of the waiting jobs could start now.
    fn needs_more_than(&self, threads: usize, state: &State) -> bool {
        let mut running = state.running.clone();
        let mut startable = 0;
        for queued in &state.jobs {
            if self.may_start(queued.share.as_ref(), &running) {
                startable += 1;
                running.extend(queued.share.clone());
                if startable > threads {
                    return true;
                }
            }
        }
        false
    }

    fn take(&self, state: &mut State) -> Option<Queued> {
        let next = state
            .jobs
            .iter()
            .position(|queued| self.may_start(queued.share.as_ref(), &state.running))?;
        let queued = state.jobs.remove(next)?;
        state.running.extend(queued.share.clone());
        Some(queued)
    }

    /// The next job, or `None` once this thread has left the count.
    fn next(&self) -> Option<Queued> {
        let mut state = self.lock();
        let mut waited = false;
        loop {
            if let Some(queued) = self.take(&mut state) {
                return Some(queued);
            }
            // Jobs that may not start yet are for the threads that are busy.
            if state.closed || waited {
                state.threads -= 1;
                return None;
            }
            state.idle += 1;
            let (woken, timeout) = self
                .ready
                .wait_timeout(state, IDLE)
                .unwrap_or_else(PoisonError::into_inner);
            state = woken;
            state.idle -= 1;
            waited = timeout.timed_out();
        }
    }
}

impl Pool {
    pub fn new(most_threads: usize, most_per_host: usize) -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::default(),
                ready: Condvar::new(),
                most_per_host: most_per_host.max(1),
            }),
            most_threads: most_threads.max(1),
        }
    }

    /// Queues `job`. Fails when the system lets no thread start.
    pub fn submit(&self, share: Option<Share>, job: Job) -> std::io::Result<()> {
        let mut state = self.shared.lock();
        state.jobs.push_back(Queued { share, job });
        let enough =
            state.threads >= self.most_threads || !self.shared.needs_more_than(state.idle, &state);
        if enough {
            drop(state);
            self.shared.ready.notify_one();
            return Ok(());
        }
        let shared = self.shared.clone();
        let started = thread::Builder::new()
            .name("incular-images".into())
            .spawn(move || shared.work());
        match started {
            Ok(_) => state.threads += 1,
            // The threads that did start take the job later.
            Err(_) if state.threads > 0 => {}
            Err(error) => {
                let refused = state.jobs.pop_back();
                drop(state);
                drop(refused);
                return Err(error);
            }
        }
        Ok(())
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        let waiting = {
            let mut state = self.shared.lock();
            state.closed = true;
            std::mem::take(&mut state.jobs)
        };
        self.shared.ready.notify_all();
        // Each dropped job tells its picture that it will not load.
        drop(waiting);
    }
}
