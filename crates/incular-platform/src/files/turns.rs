//! Keeps the calls for one file in the order they were made. Background
//! threads would finish them in any order, and an older save could win.

use crate::device::{DeviceFuture, DeviceReply};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
};

struct Last {
    id: u64,
    /// Whether it, or one it waits for, is for all that is in the folder.
    is_folder: bool,
}

#[derive(Default)]
struct Turns {
    /// The latest unfinished call for each file that has one.
    last: HashMap<String, Last>,
    /// What to wake when a turn ends. Dropping a reply answers it.
    waiting: HashMap<u64, Vec<DeviceReply<()>>>,
    next: u64,
}

static TURNS: LazyLock<Mutex<Turns>> = LazyLock::new(Mutex::default);

fn lock() -> MutexGuard<'static, Turns> {
    TURNS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A place in the queue for one file, for hosts. Dropping it lets the next go.
#[derive(Debug)]
pub struct Turn {
    key: String,
    id: u64,
    before: Vec<DeviceFuture<()>>,
}

impl Turn {
    /// Queues behind the earlier turns for `key`, and those that
    /// [`take_folder`](Self::take_folder) took for a folder it is in. Take it
    /// before the first `await`, while the calls are still in order.
    #[must_use]
    pub fn take(key: impl Into<String>) -> Self {
        Self::queue(key.into(), false)
    }

    /// Like [`take`](Self::take), for a call that changes all that is in the
    /// folder `key`. It also queues behind the turns for what is in there: keys
    /// that go on after `key` with a `/`, or a `\` as on Windows.
    #[must_use]
    pub fn take_folder(key: impl Into<String>) -> Self {
        Self::queue(key.into(), true)
    }

    fn queue(key: String, mut is_folder: bool) -> Self {
        let mut turns = lock();
        let id = turns.next;
        turns.next += 1;
        // Only the latest of each key: it waits for those before it.
        let folders = key.match_indices(SEPARATORS).map(|(end, _)| &key[..end]);
        let mut earlier: Vec<u64> = folders
            .filter_map(|folder| turns.last.get(folder))
            .filter(|last| last.is_folder)
            .map(|last| last.id)
            .collect();
        if is_folder {
            let inside = turns.last.iter().filter(|(other, _)| {
                let rest = other.strip_prefix(key.as_str());
                rest.is_some_and(|rest| rest.starts_with(SEPARATORS))
            });
            earlier.extend(inside.map(|(_, last)| last.id));
        }
        if let Some(last) = turns.last.get(&key) {
            earlier.push(last.id);
            is_folder |= last.is_folder;
        }
        turns.last.insert(key.clone(), Last { id, is_folder });
        let before = earlier
            .into_iter()
            .map(|earlier| {
                let (reply, finished) = DeviceFuture::channel();
                turns.waiting.entry(earlier).or_default().push(reply);
                finished
            })
            .collect();
        Self { key, id, before }
    }

    /// Waits for the turns before this one.
    pub async fn ready(&mut self) {
        for before in std::mem::take(&mut self.before) {
            // An error only says that the other one was dropped, as all are.
            let _ = before.await;
        }
    }
}

const SEPARATORS: [char; 2] = ['/', '\\'];

impl Drop for Turn {
    fn drop(&mut self) {
        let mut turns = lock();
        if turns
            .last
            .get(&self.key)
            .is_some_and(|last| last.id == self.id)
        {
            turns.last.remove(&self.key);
        }
        let waiting = turns.waiting.remove(&self.id);
        // Those it wakes may take a turn at once.
        drop(turns);
        drop(waiting);
    }
}
