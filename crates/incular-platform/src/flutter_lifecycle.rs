//! Flutter-compatible lifecycle state and host-message dispatch. This retains
//! the full view lifecycle without reinterpreting native process shutdown.

use std::{
    cell::{OnceCell, RefCell},
    collections::BTreeMap,
    fmt,
    rc::{Rc, Weak},
    str::FromStr,
};

use incular_core::{ErrorDescription, FlutterError, FlutterErrorDetails};

use crate::flutter_app_exit::{
    AppExitObserverFailure, AppExitObservers, AppExitResponse, FlutterAppExit,
};
use crate::flutter_platform_channel::{
    FlutterJsonMethodResult, FlutterPlatformChannelError, FlutterPlatformMessenger,
    invoke_optional_json,
};
use crate::message_codecs::MethodCall;
use serde_json::Value;

/// Application lifecycle in Flutter's state-machine order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum AppLifecycleState {
    Detached,
    Resumed,
    Inactive,
    Hidden,
    Paused,
}

impl AppLifecycleState {
    pub const VALUES: [Self; 5] = [
        Self::Detached,
        Self::Resumed,
        Self::Inactive,
        Self::Hidden,
        Self::Paused,
    ];

    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Detached => "AppLifecycleState.detached",
            Self::Resumed => "AppLifecycleState.resumed",
            Self::Inactive => "AppLifecycleState.inactive",
            Self::Hidden => "AppLifecycleState.hidden",
            Self::Paused => "AppLifecycleState.paused",
        }
    }
}

impl fmt::Display for AppLifecycleState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.wire_name())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AppLifecycleError {
    #[error("unknown application lifecycle state: {0}")]
    UnknownState(String),
    #[error("application lifecycle message is not UTF-8: {0}")]
    InvalidUtf8(#[from] std::str::Utf8Error),
}

impl FromStr for AppLifecycleState {
    type Err = AppLifecycleError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::VALUES
            .into_iter()
            .find(|state| state.wire_name() == value)
            .ok_or_else(|| AppLifecycleError::UnknownState(value.to_owned()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppLifecycleStateChange {
    pub previous: Option<AppLifecycleState>,
    pub current: AppLifecycleState,
}

/// Specific lifecycle callback corresponding to one state-change edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AppLifecycleCallback {
    Detach,
    Resume,
    Inactive,
    Show,
    Hide,
    Restart,
    Pause,
}

impl AppLifecycleStateChange {
    #[must_use]
    pub const fn callback(self) -> AppLifecycleCallback {
        match (self.previous, self.current) {
            (_, AppLifecycleState::Detached) => AppLifecycleCallback::Detach,
            (_, AppLifecycleState::Resumed) => AppLifecycleCallback::Resume,
            (Some(AppLifecycleState::Hidden), AppLifecycleState::Inactive) => {
                AppLifecycleCallback::Show
            }
            (_, AppLifecycleState::Inactive) => AppLifecycleCallback::Inactive,
            (Some(AppLifecycleState::Paused), AppLifecycleState::Hidden) => {
                AppLifecycleCallback::Restart
            }
            (_, AppLifecycleState::Hidden) => AppLifecycleCallback::Hide,
            (_, AppLifecycleState::Paused) => AppLifecycleCallback::Pause,
        }
    }
}

type LifecycleObserver = Rc<RefCell<dyn FnMut(AppLifecycleStateChange)>>;

#[derive(Default)]
struct LifecycleObservers {
    callbacks: BTreeMap<u64, LifecycleObserver>,
    next_id: u64,
}

impl LifecycleObservers {
    fn insert(&mut self, callback: impl FnMut(AppLifecycleStateChange) + 'static) -> u64 {
        let id = self.next_id;
        self.next_id = id
            .checked_add(1)
            .expect("application lifecycle observer ids exhausted");
        self.callbacks.insert(id, Rc::new(RefCell::new(callback)));
        id
    }
}

/// Registration access independent of the mutable lifecycle binding.
#[derive(Clone)]
pub struct AppLifecycleObservers(Weak<RefCell<LifecycleObservers>>);

/// A lifecycle listener that unregisters when dropped.
#[must_use = "retain the subscription to receive lifecycle events"]
pub struct AppLifecycleSubscription {
    _registration: LifecycleRegistration,
}

impl AppLifecycleObservers {
    /// Adds a listener for later events. Returns None after the binding
    /// has been dropped; this handle does not keep it alive.
    #[must_use]
    pub fn observe(
        &self,
        callback: impl FnMut(AppLifecycleStateChange) + 'static,
    ) -> Option<AppLifecycleSubscription> {
        let observers = self.0.upgrade()?;
        let id = observers.borrow_mut().insert(callback);
        Some(AppLifecycleSubscription {
            _registration: LifecycleRegistration {
                observers: self.0.clone(),
                id,
            },
        })
    }
}

pub(crate) struct LifecycleRegistration {
    observers: Weak<RefCell<LifecycleObservers>>,
    id: u64,
}

impl Drop for LifecycleRegistration {
    fn drop(&mut self) {
        let removed = self
            .observers
            .upgrade()
            .and_then(|observers| observers.borrow_mut().callbacks.remove(&self.id));
        // Drop user captures after releasing the registry borrow.
        drop(removed);
    }
}

/// An embedder's instance of the Flutter lifecycle channel. Unlike shutdown,
/// Detached is reversible. The first known state, including a paused
/// initial window, does not synthesize earlier transitions.
#[derive(Default)]
pub struct AppLifecycleBinding {
    state: Option<AppLifecycleState>,
    observers: OnceCell<Rc<RefCell<LifecycleObservers>>>,
    exit_observers: OnceCell<AppExitObservers>,
}

impl AppLifecycleBinding {
    /// Announces that the application's Flutter-compatible host binding is
    /// ready. Call during embedder initialization, not on window focus.
    pub async fn initialization_complete<M: FlutterPlatformMessenger>(
        &self,
        messenger: &mut M,
    ) -> Result<(), FlutterPlatformChannelError<M::Error>> {
        invoke_optional_json(
            messenger,
            "flutter/platform",
            "System.initializationComplete",
            serde_json::Value::Null,
        )
        .await
    }

    pub const CHANNEL: &str = "flutter/lifecycle";

    #[must_use]
    pub const fn state(&self) -> Option<AppLifecycleState> {
        self.state
    }

    /// Reads the platform's preexisting startup state at most once.
    pub fn read_initial_state(&mut self, native: &str) -> Result<bool, AppLifecycleError> {
        if self.state.is_some() || native.is_empty() {
            return Ok(false);
        }
        self.transition_to(native.parse()?);
        Ok(true)
    }

    /// Returns an observer handle that can be used from another callback.
    #[must_use]
    pub fn observers(&self) -> AppLifecycleObservers {
        AppLifecycleObservers(Rc::downgrade(self.observers.get_or_init(Rc::default)))
    }

    pub fn add_observer(&mut self, callback: impl FnMut(AppLifecycleStateChange) + 'static) -> u64 {
        self.observers
            .get_or_init(Rc::default)
            .borrow_mut()
            .insert(callback)
    }

    pub fn remove_observer(&mut self, id: u64) -> bool {
        let removed = self
            .observers
            .get()
            .and_then(|observers| observers.borrow_mut().callbacks.remove(&id));
        removed.is_some()
    }

    pub(crate) fn register(
        &mut self,
        callback: impl FnMut(AppLifecycleStateChange) + 'static,
    ) -> LifecycleRegistration {
        let id = self.add_observer(callback);
        LifecycleRegistration {
            observers: Rc::downgrade(self.observers.get().expect("observer registry initialized")),
            id,
        }
    }

    /// Exit observers attached to this binding, separate from lifecycle-state
    /// transitions. The handle may be used during an asynchronous exit query.
    #[must_use]
    pub fn exit_observers(&self) -> AppExitObservers {
        self.exit_observers
            .get_or_init(AppExitObservers::default)
            .clone()
    }

    /// Handles the host's cancelable exit query without shutting down the
    /// process. Leave other methods to the embedder's existing handler.
    pub async fn handle_app_exit_request(
        &self,
        call: &MethodCall<Value>,
        report_failure: impl FnMut(AppExitObserverFailure),
    ) -> Option<FlutterJsonMethodResult> {
        FlutterAppExit::route_request(call, || async {
            match self.exit_observers.get() {
                Some(observers) => observers.request_exit(report_failure).await,
                None => AppExitResponse::Exit,
            }
        })
        .await
    }

    /// Applies the StringCodec payload of a native lifecycle notification.
    pub fn handle_platform_message(&mut self, payload: &[u8]) -> Result<(), AppLifecycleError> {
        self.handle_platform_message_with(payload, |_| {})
    }

    /// Lets a retained scheduler apply each state before observers are called.
    #[doc(hidden)]
    pub fn handle_platform_message_with(
        &mut self,
        payload: &[u8],
        before_observers: impl FnMut(AppLifecycleState),
    ) -> Result<(), AppLifecycleError> {
        let state = crate::message_codecs::StringCodec::decode_message(Some(payload))?;
        self.transition_to_with(state.unwrap_or_default().parse()?, before_observers);
        Ok(())
    }

    /// Clears the last state without delivering a lifecycle notification.
    pub fn reset_state(&mut self) {
        self.state = None;
    }

    /// Supplies the same ordered intermediate edges when the host omits them.
    pub fn transition_to(&mut self, state: AppLifecycleState) {
        self.transition_to_with(state, |_| {});
    }

    fn transition_to_with(
        &mut self,
        state: AppLifecycleState,
        mut before_observers: impl FnMut(AppLifecycleState),
    ) {
        let previous = self.state;
        let mut publish = |current| self.publish(current, &mut before_observers);
        let Some(previous) = previous else {
            publish(state);
            return;
        };
        if previous == state {
            return;
        }
        let from = previous as usize;
        let to = state as usize;
        if state == AppLifecycleState::Detached {
            for &step in &AppLifecycleState::VALUES[from + 1..] {
                publish(step);
            }
            publish(state);
        } else if from > to {
            for &step in AppLifecycleState::VALUES[to..from].iter().rev() {
                publish(step);
            }
        } else {
            for &step in &AppLifecycleState::VALUES[from + 1..=to] {
                publish(step);
            }
        }
    }

    fn publish(
        &mut self,
        current: AppLifecycleState,
        before_observers: &mut impl FnMut(AppLifecycleState),
    ) {
        let previous = self.state.replace(current);
        before_observers(current);
        let event = AppLifecycleStateChange { previous, current };
        let Some(observers) = self.observers.get() else {
            return;
        };
        let end = observers.borrow().next_id;
        let mut first = 0;
        // No callback runs under the registry borrow. A listener can
        // remove a later listener before its turn without leaving a slot.
        loop {
            let next = observers
                .borrow()
                .callbacks
                .range(first..end)
                .next()
                .map(|(&id, callback)| (id, callback.clone()));
            let Some((id, observer)) = next else {
                break;
            };
            first = id + 1;
            if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                (observer.borrow_mut())(event)
            })) {
                let message = payload
                    .downcast_ref::<&str>()
                    .copied()
                    .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                    .unwrap_or("application lifecycle observer panicked");
                FlutterError::report_error(
                    &FlutterErrorDetails::new(message)
                        .library("widgets library")
                        .context(ErrorDescription::new(
                            "while dispatching notifications for WidgetsBindingObserver.didChangeAppLifecycleState",
                        )),
                );
            }
        }
    }
}
