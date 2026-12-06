//! Shares a synchronous asset parse without holding the bundle's cache lock.

use std::{
    any::Any,
    collections::HashMap,
    sync::{
        Arc, Condvar, LazyLock, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, ThreadId},
};

use crate::AssetError;

pub(crate) type ParsedAsset = Arc<dyn Any + Send + Sync>;
type ParseResult = Result<ParsedAsset, AssetError>;

pub(crate) struct PendingAssetParse {
    owner: ThreadId,
    state: Mutex<PendingState>,
    ready: Condvar,
}

#[derive(Default)]
struct PendingState {
    outcome: Option<ParseResult>,
    wait_target: Option<Arc<WaitTarget>>,
}

struct WaitTarget {
    owner: ThreadId,
    complete: AtomicBool,
}

impl PendingAssetParse {
    pub(crate) fn new() -> Self {
        Self {
            owner: thread::current().id(),
            state: Mutex::default(),
            ready: Condvar::new(),
        }
    }

    pub(crate) fn complete(&self, result: ParseResult) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        debug_assert!(state.outcome.is_none(), "a pending parse completes once");
        state.outcome = Some(result);
        if let Some(target) = &state.wait_target {
            target.complete.store(true, Ordering::Release);
        }
        drop(state);
        self.ready.notify_all();
    }

    pub(crate) fn wait(&self, key: &str) -> ParseResult {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(result) = state.outcome.as_ref() {
            return result.clone();
        }
        // Ordinary misses do not allocate a wait-graph target.
        let target = state.wait_target.get_or_insert_with(|| {
            Arc::new(WaitTarget {
                owner: self.owner,
                complete: AtomicBool::new(false),
            })
        });
        let _waiting = ParseWait::for_owner(target, key)?;
        self.ready
            .wait_while(state, |state| state.outcome.is_none())
            .unwrap_or_else(PoisonError::into_inner)
            .outcome
            .as_ref()
            .expect("a completed asset parse published its outcome")
            .clone()
    }
}

// Only contested misses enter this graph. It catches a parser awaiting
// its own key, including a cycle through other bundles and threads.
static PARSE_WAITS: LazyLock<Mutex<HashMap<ThreadId, Arc<WaitTarget>>>> =
    LazyLock::new(Mutex::default);

struct ParseWait(ThreadId);

impl ParseWait {
    fn for_owner(target: &Arc<WaitTarget>, key: &str) -> Result<Self, AssetError> {
        let waiting = thread::current().id();
        let mut waits = PARSE_WAITS.lock().unwrap_or_else(PoisonError::into_inner);
        let mut cursor = target.owner;
        loop {
            if cursor == waiting {
                return Err(AssetError::Parse {
                    key: key.to_owned(),
                    message: "cyclic structured asset parse".into(),
                });
            }
            let Some(next) = waits.get(&cursor) else {
                break;
            };
            // A notified thread may not have had its next CPU turn yet,
            // but its completed dependency can no longer cause a cycle.
            if next.complete.load(Ordering::Acquire) {
                break;
            }
            cursor = next.owner;
        }
        waits.insert(waiting, target.clone());
        Ok(Self(waiting))
    }
}

impl Drop for ParseWait {
    fn drop(&mut self) {
        PARSE_WAITS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_completed_wait_cannot_report_a_cycle_before_the_waiter_wakes() {
        let other = thread::spawn(|| thread::current().id()).join().unwrap();
        let complete = Arc::new(WaitTarget {
            owner: thread::current().id(),
            complete: AtomicBool::new(true),
        });
        PARSE_WAITS.lock().unwrap().insert(other, complete);
        let _stale_wait_cleanup = ParseWait(other);
        let unfinished = Arc::new(WaitTarget {
            owner: other,
            complete: AtomicBool::new(false),
        });
        assert!(ParseWait::for_owner(&unfinished, "new-reservation").is_ok());
    }
}
