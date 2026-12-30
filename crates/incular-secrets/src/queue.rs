//! Answers one request after the other, so that a `get` right after a `set`
//! finds the value, even if nobody awaited the `set`.

use crate::SecretRequest;
use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard, PoisonError},
};

struct Queue {
    waiting: VecDeque<SecretRequest>,
    is_running: bool,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue {
    waiting: VecDeque::new(),
    is_running: false,
});

/// Nothing panics under the lock.
fn lock() -> MutexGuard<'static, Queue> {
    QUEUE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Queues `request`. Whoever gets a [`Turn`] has to answer all that wait.
pub(crate) fn push(request: SecretRequest) -> Option<Turn> {
    let mut queue = lock();
    queue.waiting.push_back(request);
    let is_first = !std::mem::replace(&mut queue.is_running, true);
    // Made only if it is given: dropping a turn ends it.
    is_first.then(|| Turn { is_over: false })
}

/// The right to answer the requests. There is one at a time.
pub(crate) struct Turn {
    is_over: bool,
}

impl Turn {
    pub(crate) fn next(&mut self) -> Option<SecretRequest> {
        let mut queue = lock();
        let request = queue.waiting.pop_front();
        if request.is_none() {
            queue.is_running = false;
            self.is_over = true;
        }
        request
    }

    /// Answers with `system`'s functions, on a thread that may wait.
    #[cfg(any(
        target_os = "android",
        target_os = "ios",
        target_os = "macos",
        target_os = "windows"
    ))]
    pub(crate) fn answer(mut self) {
        use crate::system::{clear, get, remove, set};
        while let Some(request) = self.next() {
            match request {
                SecretRequest::Get { store, key, reply } => reply.send(get(&store, &key)),
                SecretRequest::Set {
                    store,
                    key,
                    value,
                    reply,
                } => reply.send(set(&store, &key, &value)),
                SecretRequest::Remove { store, key, reply } => reply.send(remove(&store, &key)),
                SecretRequest::Clear { store, reply } => reply.send(clear(&store)),
            }
        }
    }

    /// Answers with `system`'s functions.
    #[cfg(any(target_os = "linux", target_arch = "wasm32"))]
    pub(crate) async fn answer(mut self) {
        use crate::system::{clear, get, remove, set};
        while let Some(request) = self.next() {
            match request {
                SecretRequest::Get { store, key, reply } => reply.send(get(&store, &key).await),
                SecretRequest::Set {
                    store,
                    key,
                    value,
                    reply,
                } => reply.send(set(&store, &key, &value).await),
                SecretRequest::Remove { store, key, reply } => {
                    reply.send(remove(&store, &key).await);
                }
                SecretRequest::Clear { store, reply } => reply.send(clear(&store).await),
            }
        }
    }
}

impl Drop for Turn {
    /// The application ended, or the work panicked. The requests that still
    /// wait are dropped, which answers them.
    fn drop(&mut self) {
        if self.is_over {
            return;
        }
        let waiting = {
            let mut queue = lock();
            queue.is_running = false;
            std::mem::take(&mut queue.waiting)
        };
        drop(waiting);
    }
}
