//! Work that other threads leave for the main thread.

use incular_platform::device::{UiWork, install_ui_thread};
use incular_runtime::RuntimeWake;
use std::sync::{Arc, Mutex, PoisonError};

static WAITING: Mutex<Vec<UiWork>> = Mutex::new(Vec::new());

/// Takes work from any thread; `wake` leads to [`run`].
pub(super) fn install(wake: Arc<dyn RuntimeWake>) {
    install_ui_thread(move |work| {
        WAITING
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(work);
        wake.wake();
    });
}

/// Runs what came since the last call. Called outside the engine borrow:
/// Kotlin may call back in. Work that this work leaves waits for the next
/// turn of the looper.
pub(super) fn run() {
    let waiting = std::mem::take(&mut *WAITING.lock().unwrap_or_else(PoisonError::into_inner));
    for work in waiting {
        work();
    }
}
