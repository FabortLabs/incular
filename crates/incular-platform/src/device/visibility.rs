//! Process-wide visibility for device services. Hosts publish application
//! visibility, never the visibility of an individual widget or window.
use std::{
    collections::HashMap,
    sync::{
        Arc, LazyLock, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Visibility {
    pub visible: bool,
    /// Order of notifications (including initial registration).
    pub revision: u64,
}

type Callback = Arc<dyn Fn(Visibility) + Send + Sync>;
struct State {
    current: Visibility,
    next: u64,
    observers: HashMap<u64, Callback>,
}
// The desktop reports lifecycle on each event-loop turn, even when nothing
// changed. The unchanged path needs neither the observer registry nor a lock.
static VISIBLE: AtomicBool = AtomicBool::new(false);
static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| {
    Mutex::new(State {
        current: Visibility {
            visible: false,
            revision: 0,
        },
        next: 0,
        observers: HashMap::new(),
    })
});

/// Registry publishes synchronously before returning. Observers never run
/// under its lock; compare revisions if callbacks can arrive from two threads.
pub fn set_app_visible(visible: bool) {
    if VISIBLE.load(Ordering::Acquire) == visible {
        return;
    }
    let (value, observers) = {
        let mut state = STATE.lock().unwrap_or_else(PoisonError::into_inner);
        if state.current.visible == visible {
            return;
        }
        state.current = Visibility {
            visible,
            revision: state.current.revision.wrapping_add(1),
        };
        VISIBLE.store(visible, Ordering::Release);
        (
            state.current,
            state.observers.values().cloned().collect::<Vec<_>>(),
        )
    };
    for observer in observers {
        observer(value);
    }
}

/// Registers an observer and reports the current state immediately.
pub fn observe_app_visibility(
    observer: impl Fn(Visibility) + Send + Sync + 'static,
) -> VisibilityObserver {
    let observer: Callback = Arc::new(observer);
    let (id, current) = {
        let mut state = STATE.lock().unwrap_or_else(PoisonError::into_inner);
        let id = state.next;
        state.next = state.next.wrapping_add(1);
        state.observers.insert(id, observer.clone());
        (id, state.current)
    };
    observer(current);
    VisibilityObserver(id)
}

#[must_use = "dropping this unregisters the visibility observer"]
pub struct VisibilityObserver(u64);
impl Drop for VisibilityObserver {
    fn drop(&mut self) {
        let callback = STATE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .observers
            .remove(&self.0);
        drop(callback);
    }
}
