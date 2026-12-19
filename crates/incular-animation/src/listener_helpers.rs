//! Local value and status observers with a shared lazy parent lifecycle.

use std::{
    any::Any,
    cell::RefCell,
    hash::{Hash, Hasher},
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

use incular_core::{HashedObserverList, ObserverList};

use crate::AnimationStatus;

pub type AnimationValueListener = Rc<dyn Fn()>;
pub type AnimationStatusListener = Rc<dyn Fn(AnimationStatus)>;

struct Identity<T: ?Sized>(Rc<T>);

impl<T: ?Sized> Clone for Identity<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: ?Sized> PartialEq for Identity<T> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl<T: ?Sized> Eq for Identity<T> {}

impl<T: ?Sized> Hash for Identity<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Rc::as_ptr(&self.0).cast::<()>().hash(state);
    }
}

/// A recoverable failure while calling a local animation listener.
pub type AnimationListenerPanic = Box<dyn Any + Send + 'static>;

type StatusListeners = ObserverList<Identity<dyn Fn(AnimationStatus)>>;
type Snapshot<T> = RefCell<Option<Rc<[Identity<T>]>>>;

// A changed registry invalidates the cached slice. An outer notification
// still owns its slice, so even a nested dispatch rebuilding the cache
// cannot make it look current again.
fn dispatch<T: ?Sized>(
    cache: &Snapshot<T>,
    snapshot: impl FnOnce() -> Rc<[Identity<T>]>,
    registered: impl Fn(&Identity<T>) -> bool,
    call: impl Fn(&T),
) -> Vec<AnimationListenerPanic> {
    let callbacks = cache.borrow_mut().get_or_insert_with(snapshot).clone();
    let mut errors = Vec::new();
    for callback in callbacks.iter() {
        let unchanged = cache
            .borrow()
            .as_ref()
            .is_some_and(|live| Rc::ptr_eq(live, &callbacks));
        if (unchanged || registered(callback))
            && let Err(error) = catch_unwind(AssertUnwindSafe(|| call(&callback.0)))
        {
            errors.push(error);
        }
    }
    errors
}

/// Observer storage for an animation that only needs its parent while observed.
///
/// The first registration of either kind starts parent observation. Only
/// removing the last actual registration stops it. Local value callbacks
/// fire once per identity; status callbacks fire for each registration.
pub struct LazyAnimationListeners {
    values: RefCell<HashedObserverList<Identity<dyn Fn()>>>,
    statuses: RefCell<StatusListeners>,
    value_snapshot: Snapshot<dyn Fn()>,
    status_snapshot: Snapshot<dyn Fn(AnimationStatus)>,
    start: Box<dyn Fn()>,
    stop: Box<dyn Fn()>,
}

impl LazyAnimationListeners {
    pub fn new(start: impl Fn() + 'static, stop: impl Fn() + 'static) -> Self {
        Self {
            values: RefCell::default(),
            statuses: RefCell::default(),
            value_snapshot: RefCell::default(),
            status_snapshot: RefCell::default(),
            start: Box::new(start),
            stop: Box::new(stop),
        }
    }

    #[must_use]
    pub fn is_listening(&self) -> bool {
        !self.values.borrow().is_empty() || !self.statuses.borrow().is_empty()
    }

    pub fn add_listener(&self, listener: AnimationValueListener) {
        self.start_if_idle();
        self.values.borrow_mut().add(Identity(listener));
        self.value_snapshot.take();
    }

    pub fn remove_listener(&self, listener: &AnimationValueListener) -> bool {
        let removed = self.values.borrow_mut().remove(&Identity(listener.clone()));
        if removed {
            self.value_snapshot.take();
        }
        self.stop_if_idle(removed);
        removed
    }

    pub fn add_status_listener(&self, listener: AnimationStatusListener) {
        self.start_if_idle();
        self.statuses.borrow_mut().add(Identity(listener));
        self.status_snapshot.take();
    }

    pub fn remove_status_listener(&self, listener: &AnimationStatusListener) -> bool {
        let removed = self
            .statuses
            .borrow_mut()
            .remove(&Identity(listener.clone()));
        if removed {
            self.status_snapshot.take();
        }
        self.stop_if_idle(removed);
        removed
    }

    fn start_if_idle(&self) {
        if !self.is_listening() {
            (self.start)();
        }
    }

    fn stop_if_idle(&self, removed: bool) {
        if removed && !self.is_listening() {
            (self.stop)();
        }
    }

    /// Calls the current listeners without holding registry borrows. Added
    /// listeners wait until the next dispatch; callbacks removed completely
    /// before their turn are skipped. The caller can report caught panics.
    #[must_use]
    pub fn notify_listeners(&self) -> Vec<AnimationListenerPanic> {
        if self.values.borrow().is_empty() {
            return Vec::new();
        }
        dispatch(
            &self.value_snapshot,
            || self.values.borrow().iter().cloned().collect(),
            |callback| self.values.borrow().contains(callback),
            |callback| callback(),
        )
    }

    /// Calls the current status listeners and collects their failures.
    #[must_use]
    pub fn notify_status_listeners(&self, status: AnimationStatus) -> Vec<AnimationListenerPanic> {
        if self.statuses.borrow().is_empty() {
            return Vec::new();
        }
        dispatch(
            &self.status_snapshot,
            || self.statuses.borrow().iter().cloned().collect(),
            |callback| self.statuses.borrow().contains(callback),
            |callback| callback(status),
        )
    }
}
