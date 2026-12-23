//! An independently disposable listener for the Flutter-compatible application binding.

use std::{fmt, future::Future, pin::Pin};

#[cfg(debug_assertions)]
use incular_core::memory::allocations::ObjectLifetime;

use crate::{
    AppExitResponse, AppExitSubscription, AppLifecycleBinding, AppLifecycleCallback,
    AppLifecycleObservers, AppLifecycleState, AppLifecycleStateChange,
    flutter_lifecycle::LifecycleRegistration,
};

/// Asynchronous decision for a cancelable host exit request.
pub type AppExitRequestCallback = Box<dyn Fn() -> Pin<Box<dyn Future<Output = AppExitResponse>>>>;

/// Callbacks attached to one lifecycle listener. An omitted callback does
/// not suppress any other callback, including the generic state-change hook.
#[derive(Default)]
pub struct AppLifecycleListenerOptions {
    pub on_state_change: Option<Box<dyn FnMut(AppLifecycleState)>>,
    pub on_inactive: Option<Box<dyn FnMut()>>,
    pub on_resume: Option<Box<dyn FnMut()>>,
    pub on_hide: Option<Box<dyn FnMut()>>,
    pub on_show: Option<Box<dyn FnMut()>>,
    pub on_pause: Option<Box<dyn FnMut()>>,
    pub on_restart: Option<Box<dyn FnMut()>>,
    pub on_exit_requested: Option<AppExitRequestCallback>,
    pub on_detach: Option<Box<dyn FnMut()>>,
}

impl AppLifecycleListenerOptions {
    fn configured(&self) -> [bool; 9] {
        [
            self.on_state_change.is_some(),
            self.on_inactive.is_some(),
            self.on_resume.is_some(),
            self.on_hide.is_some(),
            self.on_show.is_some(),
            self.on_pause.is_some(),
            self.on_restart.is_some(),
            self.on_exit_requested.is_some(),
            self.on_detach.is_some(),
        ]
    }

    fn dispatch(&mut self, event: AppLifecycleStateChange) {
        let specific = match event.callback() {
            AppLifecycleCallback::Detach => &mut self.on_detach,
            AppLifecycleCallback::Resume => &mut self.on_resume,
            AppLifecycleCallback::Inactive => &mut self.on_inactive,
            AppLifecycleCallback::Show => &mut self.on_show,
            AppLifecycleCallback::Hide => &mut self.on_hide,
            AppLifecycleCallback::Restart => &mut self.on_restart,
            AppLifecycleCallback::Pause => &mut self.on_pause,
        };
        if let Some(callback) = specific {
            callback();
        }
        if let Some(callback) = &mut self.on_state_change {
            callback(event.current);
        }
    }
}

/// Owns callbacks on the supplied application binding. Drop or explicitly
/// dispose the listener to unregister both lifecycle and exit callbacks.
#[must_use = "dropping the listener unregisters its callbacks"]
pub struct AppLifecycleListener {
    lifecycle: Option<LifecycleRegistration>,
    exit: Option<AppExitSubscription>,
    #[cfg(debug_assertions)]
    allocation: Option<ObjectLifetime>,
    configured: [bool; 9],
    disposed: bool,
}

impl AppLifecycleListener {
    /// Registers callbacks without replaying the binding's current state.
    pub fn new(binding: &mut AppLifecycleBinding, options: AppLifecycleListenerOptions) -> Self {
        Self::attach(&binding.observers(), options)
    }

    pub(crate) fn attach(
        application: &AppLifecycleObservers,
        mut options: AppLifecycleListenerOptions,
    ) -> Self {
        let configured = options.configured();
        #[cfg(debug_assertions)]
        let allocation = Some(ObjectLifetime::new("widgets", "AppLifecycleListener"));
        let exit = options
            .on_exit_requested
            .take()
            .map(|callback| application.exit_observers().add_observer(callback));
        let mut previous = application.state();
        let lifecycle = options
            .configured()
            .into_iter()
            .any(|configured| configured)
            .then(|| {
                application.register(move |event| {
                    let current = event.current;
                    if previous != Some(current) {
                        let previous = previous.replace(current);
                        options.dispatch(AppLifecycleStateChange { previous, current });
                    }
                })
            })
            .flatten();
        Self {
            lifecycle,
            exit,
            #[cfg(debug_assertions)]
            allocation,
            configured,
            disposed: false,
        }
    }

    /// Stops observing and releases captured values. The first call returns
    /// true; later calls do nothing.
    pub fn dispose(&mut self) -> bool {
        if std::mem::replace(&mut self.disposed, true) {
            return false;
        }
        #[cfg(debug_assertions)]
        self.allocation.take();
        self.lifecycle.take();
        self.exit.take();
        true
    }
}

impl Drop for AppLifecycleListener {
    fn drop(&mut self) {
        self.dispose();
    }
}

impl fmt::Display for AppLifecycleListener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const NAMES: [&str; 9] = [
            "onStateChange",
            "onInactive",
            "onResume",
            "onHide",
            "onShow",
            "onPause",
            "onRestart",
            "onExitRequested",
            "onDetach",
        ];
        f.write_str("AppLifecycleListener(binding: <AppLifecycleBinding>")?;
        for (set, name) in self.configured.into_iter().zip(NAMES) {
            if set {
                write!(f, ", {name}")?;
            }
        }
        f.write_str(")")
    }
}

impl fmt::Debug for AppLifecycleListener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
