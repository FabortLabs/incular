//! Flutter's predictive back dispatch (`WidgetsBinding._handleStartBackGesture`
//! and its siblings in `widgets/binding.dart`): the observers that may
//! follow a system back gesture, and which of them took the current one.

use std::{
    cell::RefCell,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

use incular_platform::{BackGestureEvent, PredictiveBackEvent};

/// The back gesture part of Flutter's `WidgetsBindingObserver`. All methods
/// default to ignoring the gesture.
pub trait BackGestureObserver {
    /// Flutter `handleStartBackGesture`: whether this observer follows the
    /// gesture that `event` starts. Only observers that return `true` hear
    /// about its progress, commit and cancellation.
    fn handle_start_back_gesture(&self, event: &PredictiveBackEvent) -> bool {
        let _ = event;
        false
    }

    /// Flutter `handleUpdateBackGestureProgress`.
    fn handle_update_back_gesture_progress(&self, event: &PredictiveBackEvent) {
        let _ = event;
    }

    /// Flutter `handleCommitBackGesture`: the back happens.
    fn handle_commit_back_gesture(&self) {}

    /// Flutter `handleCancelBackGesture`: the back does not happen.
    fn handle_cancel_back_gesture(&self) {}

    /// Flutter `didPopRoute`: the system asked to go back (Android's back
    /// button, or a back gesture nobody followed). Returns whether this
    /// observer handled it, such as a navigator popping its top route.
    fn handle_pop_route(&self) -> bool {
        false
    }

    /// Whether [`Self::handle_pop_route`] may use the next system Back.
    /// Android 13 and later ask the app about Back only while something in it
    /// says so, and leave the app otherwise. An observer that says `true` all
    /// the time also turns off Android's own back-to-home animation.
    fn wants_pop_route(&self) -> bool {
        false
    }

    /// A retained navigator is selected by its mounted view before the
    /// runtime falls back to thread-level platform observers.
    #[doc(hidden)]
    fn uses_mounted_pop_route(&self) -> bool {
        false
    }
}

/// The observer callback that failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackGestureNotification {
    Start,
    Update,
    Commit,
    Cancel,
    PopRoute,
}

/// A panic in an observer isolated from the rest of the gesture dispatch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackGestureObserverFailure {
    pub notification: BackGestureNotification,
    pub message: String,
}

/// Whether a gesture was followed, plus observer failures in delivery order.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct BackGestureDispatch {
    pub handled: bool,
    pub failures: Vec<BackGestureObserverFailure>,
}

impl BackGestureDispatch {
    fn call<T>(
        &mut self,
        notification: BackGestureNotification,
        callback: impl FnOnce() -> T,
    ) -> Option<T> {
        match catch_unwind(AssertUnwindSafe(callback)) {
            Ok(value) => Some(value),
            Err(payload) => {
                let message = payload
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| payload.downcast_ref::<&str>().copied())
                    .unwrap_or("back gesture observer panicked")
                    .to_owned();
                self.failures.push(BackGestureObserverFailure {
                    notification,
                    message,
                });
                None
            }
        }
    }

    fn report(self) -> bool {
        for error in self.failures {
            incular_core::FlutterError::report_unhandled(
                "incular-widgets",
                format!(
                    "Back gesture {:?} observer: {}",
                    error.notification, error.message
                ),
            );
        }
        self.handled
    }
}

type Observer = Rc<dyn BackGestureObserver>;

#[derive(Default)]
struct Registry {
    next: u64,
    observers: Vec<(u64, Observer)>,
    /// `_backGestureObservers`: the observers following the current gesture.
    active: Vec<(u64, Observer)>,
}

thread_local! {
    static REGISTRY: RefCell<Registry> = RefCell::default();
}

/// Keeps an observer registered; dropping it removes the observer, which is
/// first told to cancel a gesture it is following.
#[must_use = "dropping the registration removes the observer"]
pub struct BackGestureObserverRegistration {
    id: u64,
}

impl Drop for BackGestureObserverRegistration {
    fn drop(&mut self) {
        let following = REGISTRY.with(|registry| {
            let mut registry = registry.borrow_mut();
            registry.observers.retain(|(id, _)| *id != self.id);
            let index = registry.active.iter().position(|(id, _)| *id == self.id)?;
            Some(registry.active.remove(index).1)
        });
        // Flutter `removeObserver` cancels the gesture for an observer that
        // leaves in the middle of it.
        if let Some(observer) = following {
            let mut report = BackGestureDispatch::default();
            report.call(BackGestureNotification::Cancel, || {
                observer.handle_cancel_back_gesture()
            });
            report.report();
        }
    }
}

/// Flutter `WidgetsBinding.addObserver` for back gestures. Observers live on
/// the UI thread, in registration order.
pub fn add_back_gesture_observer(
    observer: impl BackGestureObserver + 'static,
) -> BackGestureObserverRegistration {
    add_shared_back_gesture_observer(Rc::new(observer))
}

/// [`add_back_gesture_observer`] for an observer the caller keeps a handle
/// to.
pub fn add_shared_back_gesture_observer(
    observer: Rc<dyn BackGestureObserver>,
) -> BackGestureObserverRegistration {
    REGISTRY.with(|registry| {
        let mut registry = registry.borrow_mut();
        registry.next += 1;
        let id = registry.next;
        registry.observers.push((id, observer));
        BackGestureObserverRegistration { id }
    })
}

/// Flutter `WidgetsBinding.handlePopRoute`: asks the observers, newest
/// first, to handle a system back until one does. Returns `false` when none
/// did; the host then leaves the app, as Flutter's `SystemNavigator.pop`.
pub fn dispatch_pop_route() -> bool {
    dispatch_pop_route_checked().report()
}

/// The checked form of [`dispatch_pop_route`], with observer failures.
#[must_use]
pub fn dispatch_pop_route_checked() -> BackGestureDispatch {
    let mut report = BackGestureDispatch::default();
    report.handled = dispatch_registered_pop_route(&mut report, true);
    report
}

/// Dispatches actual mounted routes before thread-level platform observers.
/// The latter still receive Back if no visible route handles it, but
/// already-considered navigators must not receive a second chance.
#[doc(hidden)]
pub fn dispatch_mounted_pop_route(routes: impl IntoIterator<Item = impl FnOnce() -> bool>) -> bool {
    let mut report = BackGestureDispatch::default();
    report.handled = routes.into_iter().any(|route| {
        report
            .call(BackGestureNotification::PopRoute, route)
            .unwrap_or(false)
    }) || dispatch_registered_pop_route(&mut report, false);
    report.report()
}

fn dispatch_registered_pop_route(report: &mut BackGestureDispatch, include_mounted: bool) -> bool {
    let observers = REGISTRY.with(|registry| registry.borrow().observers.clone());
    // A failing callback declines and does not interrupt the fallback.
    observers.iter().rev().any(|(_, observer)| {
        (include_mounted || !observer.uses_mounted_pop_route())
            && report
                .call(BackGestureNotification::PopRoute, || {
                    observer.handle_pop_route()
                })
                .unwrap_or(false)
    })
}

/// Whether an observer that no mounted navigator stands for asks for the next
/// system Back.
#[doc(hidden)]
#[must_use]
pub fn observers_want_pop_route() -> bool {
    let observers = REGISTRY.with(|registry| registry.borrow().observers.clone());
    observers
        .iter()
        .any(|(_, observer)| !observer.uses_mounted_pop_route() && observer.wants_pop_route())
}

/// Delivers one stage of a back gesture to the observers, as Flutter's
/// binding does with the `flutter/backgesture` messages:
///
/// - `Start` clears the followers and asks every observer, in order; those
///   answering `true` follow the gesture. Returns whether any did.
/// - `Update`, `Commit` and `Cancel` go to the followers only. They return
///   whether there were any; a `Commit` nobody followed returns `false`, and
///   the caller then handles it as an ordinary back, as Flutter's
///   `handlePopRoute` fallback does.
pub fn dispatch_back_gesture(event: &BackGestureEvent) -> bool {
    dispatch_back_gesture_checked(event).report()
}

/// Delivers a back stage over the observer snapshot and returns failures to
/// the caller rather than printing them. A panicking start observer is not
/// followed; a panicking follower does not block other followers.
///
/// Panic isolation requires a target built with unwinding, not panic abort.
#[must_use]
pub fn dispatch_back_gesture_checked(event: &BackGestureEvent) -> BackGestureDispatch {
    dispatch_gesture_observers(event, true)
}

/// Dispatches only explicitly registered observers; the runtime owns the
/// one mounted navigator selected for this gesture.
#[doc(hidden)]
pub fn dispatch_non_navigator_back_gesture(event: &BackGestureEvent) -> bool {
    dispatch_gesture_observers(event, false).report()
}

/// Delivers an isolated callback from a mounted navigator.
#[doc(hidden)]
pub fn run_mounted_back_callback<T>(
    notification: BackGestureNotification,
    callback: impl FnOnce() -> T,
) -> Option<T> {
    let mut report = BackGestureDispatch::default();
    let result = report.call(notification, callback);
    report.report();
    result
}

fn dispatch_gesture_observers(
    event: &BackGestureEvent,
    include_navigators: bool,
) -> BackGestureDispatch {
    use BackGestureNotification as Notification;
    let mut report = BackGestureDispatch::default();
    let handled = match event {
        BackGestureEvent::Start(event) => {
            let observers = REGISTRY.with(|registry| {
                let mut registry = registry.borrow_mut();
                registry.active.clear();
                registry
                    .observers
                    .iter()
                    .filter(|(_, observer)| {
                        include_navigators || !observer.uses_mounted_pop_route()
                    })
                    .cloned()
                    .collect::<Vec<_>>()
            });
            let mut following = Vec::new();
            for (id, observer) in observers {
                if report
                    .call(Notification::Start, || {
                        observer.handle_start_back_gesture(event)
                    })
                    .unwrap_or(false)
                {
                    following.push((id, observer));
                }
            }
            let any = !following.is_empty();
            REGISTRY.with(|registry| registry.borrow_mut().active = following);
            any
        }
        BackGestureEvent::Update(event) => {
            let active = REGISTRY.with(|registry| {
                registry
                    .borrow()
                    .active
                    .iter()
                    .filter(|(_, observer)| {
                        include_navigators || !observer.uses_mounted_pop_route()
                    })
                    .cloned()
                    .collect::<Vec<_>>()
            });
            for (_, observer) in &active {
                report.call(Notification::Update, || {
                    observer.handle_update_back_gesture_progress(event)
                });
            }
            !active.is_empty()
        }
        BackGestureEvent::Commit => {
            let active = REGISTRY.with(|registry| {
                registry
                    .borrow()
                    .active
                    .iter()
                    .filter(|(_, observer)| {
                        include_navigators || !observer.uses_mounted_pop_route()
                    })
                    .cloned()
                    .collect::<Vec<_>>()
            });
            for (_, observer) in &active {
                report.call(Notification::Commit, || {
                    observer.handle_commit_back_gesture()
                });
            }
            !active.is_empty()
        }
        BackGestureEvent::Cancel => {
            let active = REGISTRY.with(|registry| {
                registry
                    .borrow()
                    .active
                    .iter()
                    .filter(|(_, observer)| {
                        include_navigators || !observer.uses_mounted_pop_route()
                    })
                    .cloned()
                    .collect::<Vec<_>>()
            });
            for (_, observer) in &active {
                report.call(Notification::Cancel, || {
                    observer.handle_cancel_back_gesture()
                });
            }
            !active.is_empty()
        }
    };
    report.handled = handled;
    report
}
