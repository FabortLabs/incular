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
use crate::flutter_lifecycle_listener::{AppLifecycleListener, AppLifecycleListenerOptions};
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

    /// The state of a desktop application, by Flutter's rule: resumed while
    /// one of its windows has the keyboard focus, inactive while one can be
    /// seen, hidden otherwise.
    #[must_use]
    pub const fn for_windows(visible: bool, focused: bool) -> Self {
        match (visible, focused) {
            (false, _) => Self::Hidden,
            (true, false) => Self::Inactive,
            (true, true) => Self::Resumed,
        }
    }

    /// The states an application enters on its way here, this one last.
    /// Flutter fills in the ones a host skips, except before the first.
    pub fn path_from(self, previous: Option<Self>) -> impl Iterator<Item = Self> {
        let (to, from) = (self as usize, previous.map(|state| state as usize));
        let (up, down, last) = match from {
            None => (0..0, 0..0, Some(self)),
            Some(from) if from == to => (0..0, 0..0, None),
            Some(from) if self == Self::Detached => {
                (from + 1..Self::VALUES.len(), 0..0, Some(self))
            }
            Some(from) if from > to => (0..0, to..from, None),
            Some(from) => (from + 1..to + 1, 0..0, None),
        };
        up.chain(down.rev())
            .map(|index| Self::VALUES[index])
            .chain(last)
    }

    /// Decodes a message of the embedder's `flutter/lifecycle` channel.
    pub fn from_message(payload: &[u8]) -> Result<Self, AppLifecycleError> {
        crate::message_codecs::StringCodec::decode_message(Some(payload))?
            .unwrap_or_default()
            .parse()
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
    /// The binding's state, for handles that cannot reach the binding.
    state: Option<AppLifecycleState>,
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

/// Access to an application's lifecycle that does not borrow or keep alive
/// its mutable binding, so callbacks and widgets can hold it.
#[derive(Clone)]
pub struct AppLifecycleObservers {
    observers: Weak<RefCell<LifecycleObservers>>,
    exit: AppExitObservers,
}

/// A lifecycle listener that unregisters when dropped.
#[must_use = "retain the subscription to receive lifecycle events"]
pub struct AppLifecycleSubscription {
    _registration: LifecycleRegistration,
}

impl AppLifecycleObservers {
    /// The current state. `None` until the host reports one, and after the
    /// binding has been dropped.
    #[must_use]
    pub fn state(&self) -> Option<AppLifecycleState> {
        self.observers.upgrade()?.borrow().state
    }

    /// Calls the given callbacks until the listener is dropped. The current
    /// state is not replayed; read it with [`Self::state`].
    pub fn listen(&self, options: AppLifecycleListenerOptions) -> AppLifecycleListener {
        AppLifecycleListener::attach(self, options)
    }

    /// The observers asked before the application exits.
    #[must_use]
    pub fn exit_observers(&self) -> &AppExitObservers {
        &self.exit
    }

    pub(crate) fn register(
        &self,
        callback: impl FnMut(AppLifecycleStateChange) + 'static,
    ) -> Option<LifecycleRegistration> {
        let id = self.observers.upgrade()?.borrow_mut().insert(callback);
        Some(LifecycleRegistration {
            observers: self.observers.clone(),
            id,
        })
    }

    /// Adds a listener for later events. Returns None after the binding
    /// has been dropped; this handle does not keep it alive.
    #[must_use]
    pub fn observe(
        &self,
        callback: impl FnMut(AppLifecycleStateChange) + 'static,
    ) -> Option<AppLifecycleSubscription> {
        self.register(callback)
            .map(|registration| AppLifecycleSubscription {
                _registration: registration,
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
        AppLifecycleObservers {
            observers: Rc::downgrade(self.registry()),
            exit: self.exit_observers(),
        }
    }

    fn registry(&self) -> &Rc<RefCell<LifecycleObservers>> {
        self.observers.get_or_init(|| {
            Rc::new(RefCell::new(LifecycleObservers {
                state: self.state,
                ..LifecycleObservers::default()
            }))
        })
    }

    pub fn add_observer(&mut self, callback: impl FnMut(AppLifecycleStateChange) + 'static) -> u64 {
        self.registry().borrow_mut().insert(callback)
    }

    pub fn remove_observer(&mut self, id: u64) -> bool {
        let removed = self
            .observers
            .get()
            .and_then(|observers| observers.borrow_mut().callbacks.remove(&id));
        removed.is_some()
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
        self.transition_to(AppLifecycleState::from_message(payload)?);
        Ok(())
    }

    /// Clears the last state without delivering a lifecycle notification.
    pub fn reset_state(&mut self) {
        self.set_state(None);
    }

    fn set_state(&mut self, state: Option<AppLifecycleState>) {
        self.state = state;
        if let Some(observers) = self.observers.get() {
            observers.borrow_mut().state = state;
        }
    }

    /// Supplies the same ordered intermediate edges when the host omits them.
    pub fn transition_to(&mut self, state: AppLifecycleState) {
        for step in state.path_from(self.state) {
            self.publish(step);
        }
    }

    fn publish(&mut self, current: AppLifecycleState) {
        let previous = self.state;
        self.set_state(Some(current));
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
