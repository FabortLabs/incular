//! Keeps the calls for one file in the order they were made. Background
//! threads would finish them in any order, and an older save could win.

use crate::device::{DeviceFuture, DeviceReply};
use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, PoisonError},
};

struct Last {
    id: u64,
    finished: DeviceFuture<()>,
}

struct Turns {
    /// The latest call for each file that has one.
    last: Option<HashMap<String, Last>>,
    next: u64,
}

static TURNS: Mutex<Turns> = Mutex::new(Turns {
    last: None,
    next: 0,
});

fn lock() -> MutexGuard<'static, Turns> {
    TURNS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A place in the queue for one file, for hosts. Dropping it lets the next go.
#[derive(Debug)]
pub struct Turn {
    key: String,
    id: u64,
    before: Option<DeviceFuture<()>>,
    /// Dropped, it wakes the one after.
    _finished: DeviceReply<()>,
}

impl Turn {
    /// Queues behind the earlier turns for `key`. Take it before the first
    /// `await`, while the calls are still in order.
    #[must_use]
    pub fn take(key: impl Into<String>) -> Self {
        let key = key.into();
        let (reply, finished) = DeviceFuture::channel();
        let mut turns = lock();
        let id = turns.next;
        turns.next += 1;
        let before = turns
            .last
            .get_or_insert_default()
            .insert(key.clone(), Last { id, finished })
            .map(|last| last.finished);
        Self {
            key,
            id,
            before,
            _finished: reply,
        }
    }

    /// Waits for the turns before this one.
    pub async fn ready(&mut self) {
        if let Some(before) = self.before.take() {
            // An error only says that the other one was dropped, as all are.
            let _ = before.await;
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut turns = lock();
        let last = turns.last.get_or_insert_default();
        if last.get(&self.key).is_some_and(|last| last.id == self.id) {
            last.remove(&self.key);
        }
    }
}
