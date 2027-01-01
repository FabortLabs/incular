//! Passive, redacted observation of recoverable framework reports. No
//! exceptions, diagnostic trees, application-provided strings or handlers
//! cross this boundary.
use std::{
    panic::Location,
    sync::{Arc, Mutex, Weak},
};

/// Only the static call site of a framework report is exposed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameworkErrorSite {
    pub file: &'static str,
    pub line: u32,
}
type Observer = dyn Fn(FrameworkErrorSite) + Send + Sync;
static CURRENT: Mutex<Option<Weak<Observer>>> = Mutex::new(None);

/// An opt-in passive diagnostics lease. It neither consumes errors nor
/// replaces a FlutterError handler or presenter. Dropping an old lease
/// cannot remove the newer observer.
#[must_use]
pub struct FrameworkErrorObserver(Arc<Observer>);

impl FrameworkErrorObserver {
    pub fn install(observer: impl Fn(FrameworkErrorSite) + Send + Sync + 'static) -> Self {
        let observer: Arc<Observer> = Arc::new(observer);
        if let Ok(mut slot) = CURRENT.lock() {
            *slot = Some(Arc::downgrade(&observer));
        }
        Self(observer)
    }
}

impl Drop for FrameworkErrorObserver {
    fn drop(&mut self) {
        if let Ok(mut slot) = CURRENT.lock()
            && slot
                .as_ref()
                .is_some_and(|weak| weak.ptr_eq(&Arc::downgrade(&self.0)))
        {
            *slot = None;
        }
    }
}

pub(crate) fn report(location: &'static Location<'static>) {
    let Some(observer) = CURRENT
        .try_lock()
        .ok()
        .and_then(|slot| slot.as_ref()?.upgrade())
    else {
        return;
    };
    // The diagnostics observer cannot suppress an existing application error
    // handler or make a recovered framework error become a second panic.
    thread_local! { static OBSERVING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
    OBSERVING.with(|active| {
        if active.replace(true) {
            return;
        }
        let site = FrameworkErrorSite {
            file: location
                .file()
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default(),
            line: location.line(),
        };
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| observer(site)));
        active.set(false);
    });
}

thread_local! {
    static DUPLICATE_TRACE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A framework fallback log describes an error that has already been sent
/// through the passive observer. Suppress only the duplicate diagnostic
/// history entry, not the original tracing event or application's handler.
#[doc(hidden)]
#[must_use]
pub struct DuplicateTraceGuard {
    previous: bool,
    _thread: std::marker::PhantomData<std::rc::Rc<()>>,
}

#[doc(hidden)]
pub fn suppress_duplicate_trace() -> DuplicateTraceGuard {
    DuplicateTraceGuard {
        previous: DUPLICATE_TRACE.with(|flag| flag.replace(true)),
        _thread: std::marker::PhantomData,
    }
}

impl Drop for DuplicateTraceGuard {
    fn drop(&mut self) {
        let _ = DUPLICATE_TRACE.try_with(|flag| flag.set(self.previous));
    }
}

#[doc(hidden)]
#[must_use]
pub fn is_duplicate_trace() -> bool {
    DUPLICATE_TRACE
        .try_with(std::cell::Cell::get)
        .unwrap_or(false)
}

#[cfg(test)]
#[path = "../tests/unit/error_diagnostics.rs"]
mod tests;
