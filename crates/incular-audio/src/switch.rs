//! How the app tells the thread of a sound or a microphone to wait or stop.

use std::sync::{Arc, Condvar, Mutex, PoisonError};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wish {
    Run,
    Pause,
    Stop,
}

struct Shared {
    wish: Mutex<Wish>,
    changed: Condvar,
}

/// The thread's side.
pub(crate) struct Switch(Arc<Shared>);

/// The app's side. Dropping it stops the thread.
pub(crate) struct Handle(Arc<Shared>);

pub(crate) fn switch() -> (Handle, Switch) {
    let shared = Arc::new(Shared {
        wish: Mutex::new(Wish::Run),
        changed: Condvar::new(),
    });
    (Handle(shared.clone()), Switch(shared))
}

impl Handle {
    pub(crate) fn set(&self, wish: Wish) {
        *self.0.wish.lock().unwrap_or_else(PoisonError::into_inner) = wish;
        self.0.changed.notify_all();
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.set(Wish::Stop);
    }
}

impl Switch {
    pub(crate) fn wish(&self) -> Wish {
        *self.0.wish.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits as long as the app wants a pause. `false` is to stop.
    pub(crate) fn wait(&self) -> bool {
        let wish = self.0.wish.lock().unwrap_or_else(PoisonError::into_inner);
        let wish = self
            .0
            .changed
            .wait_while(wish, |wish| *wish == Wish::Pause)
            .unwrap_or_else(PoisonError::into_inner);
        *wish == Wish::Run
    }
}
