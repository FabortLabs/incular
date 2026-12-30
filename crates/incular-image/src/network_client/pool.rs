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
}

#[derive(Default)]
struct State {
    jobs: VecDeque<Job>,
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
        while let Some(job) = self.next() {
            // The job reports its own end when dropped; the thread lives on.
            let _ = catch_unwind(AssertUnwindSafe(job));
        }
    }

    /// The next job, or `None` once this thread has left the count.
    fn next(&self) -> Option<Job> {
        let mut state = self.lock();
        loop {
            if let Some(job) = state.jobs.pop_front() {
                return Some(job);
            }
            if state.closed {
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
            if timeout.timed_out() && state.jobs.is_empty() {
                state.threads -= 1;
                return None;
            }
        }
    }
}

impl Pool {
    pub fn new(most_threads: usize) -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::default(),
                ready: Condvar::new(),
            }),
            most_threads: most_threads.max(1),
        }
    }

    /// Queues `job`. Fails when the system lets no thread start.
    pub fn submit(&self, job: Job) -> std::io::Result<()> {
        let mut state = self.shared.lock();
        state.jobs.push_back(job);
        if state.jobs.len() <= state.idle || state.threads >= self.most_threads {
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
