//! Typed notifications after a host commits new retained view state.

use std::{
    cell::RefCell,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::{Rc, Weak},
};

use incular_config::RuntimeEnvironment;
use incular_core::{ErrorDescription, FlutterError, FlutterErrorDetails};
use incular_platform::WindowId;

use crate::{Application, environment::EnvironmentFields};

/// The platform binding property that changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WindowEnvironmentChangeKind {
    Metrics,
    TextScale,
    Brightness,
    AccessibilityFeatures,
    Locales,
}

impl WindowEnvironmentChangeKind {
    fn callback_name(self) -> &'static str {
        match self {
            Self::Metrics => "didChangeMetrics",
            Self::TextScale => "didChangeTextScaleFactor",
            Self::Brightness => "didChangePlatformBrightness",
            Self::AccessibilityFeatures => "didChangeAccessibilityFeatures",
            Self::Locales => "didChangeLocales",
        }
    }
}

/// A notification and the committed view snapshot that produced it.
#[derive(Clone, Copy, Debug)]
pub struct WindowEnvironmentChange<'a> {
    pub window: WindowId,
    pub kind: WindowEnvironmentChangeKind,
    pub environment: &'a RuntimeEnvironment,
}

type Observer = dyn for<'a> Fn(WindowEnvironmentChange<'a>);

/// Drops the platform environment callback when released.
#[must_use = "retain the subscription to receive platform environment updates"]
pub struct WindowEnvironmentSubscription {
    _observer: Rc<Observer>,
}

/// A registration handle that can be cloned into an environment callback.
/// New listeners join the next notification, not the snapshot in progress.
#[derive(Clone, Default)]
pub struct WindowEnvironmentObservers {
    observers: Rc<RefCell<Vec<Weak<Observer>>>>,
}

const METRICS_FIELDS: EnvironmentFields = EnvironmentFields::VIEWPORT
    .union(EnvironmentFields::SCALE)
    .union(EnvironmentFields::SAFE_INSETS)
    .union(EnvironmentFields::VIEW_INSETS)
    .union(EnvironmentFields::VIEW_PADDING)
    .union(EnvironmentFields::SYSTEM_GESTURE_INSETS);
const ACCESSIBILITY_FIELDS: EnvironmentFields = EnvironmentFields::ACCESSIBILITY
    .union(EnvironmentFields::REDUCED_MOTION)
    .union(EnvironmentFields::HIGH_CONTRAST);

const OBSERVED_FIELDS: [(EnvironmentFields, WindowEnvironmentChangeKind); 5] = [
    (METRICS_FIELDS, WindowEnvironmentChangeKind::Metrics),
    (
        EnvironmentFields::TEXT_SCALE,
        WindowEnvironmentChangeKind::TextScale,
    ),
    (
        EnvironmentFields::BRIGHTNESS,
        WindowEnvironmentChangeKind::Brightness,
    ),
    (
        ACCESSIBILITY_FIELDS,
        WindowEnvironmentChangeKind::AccessibilityFeatures,
    ),
    (
        EnvironmentFields::LOCALE,
        WindowEnvironmentChangeKind::Locales,
    ),
];

impl WindowEnvironmentObservers {
    /// Observes each changed environment category in registration order.
    pub fn observe(
        &self,
        callback: impl for<'a> Fn(WindowEnvironmentChange<'a>) + 'static,
    ) -> WindowEnvironmentSubscription {
        let observer: Rc<Observer> = Rc::new(callback);
        let mut observers = self.observers.borrow_mut();
        observers.retain(|callback| callback.strong_count() != 0);
        observers.push(Rc::downgrade(&observer));
        WindowEnvironmentSubscription {
            _observer: observer,
        }
    }

    pub(crate) fn has_live_observers(&self) -> bool {
        self.observers
            .borrow()
            .iter()
            .any(|callback| callback.strong_count() != 0)
    }

    pub(crate) fn observes(fields: EnvironmentFields) -> bool {
        OBSERVED_FIELDS
            .iter()
            .any(|(category, _)| fields.intersects(*category))
    }

    pub(crate) fn notify(
        &self,
        window: WindowId,
        environment: &RuntimeEnvironment,
        fields: EnvironmentFields,
    ) {
        for (mask, kind) in OBSERVED_FIELDS {
            if !fields.intersects(mask) {
                continue;
            }
            let snapshot: Vec<_> = {
                let mut observers = self.observers.borrow_mut();
                observers.retain(|callback| callback.strong_count() != 0);
                observers.iter().filter_map(Weak::upgrade).collect()
            };
            let event = WindowEnvironmentChange {
                window,
                kind,
                environment,
            };
            for observer in snapshot {
                if let Err(payload) = catch_unwind(AssertUnwindSafe(|| observer(event))) {
                    let message = payload
                        .downcast_ref::<&str>()
                        .copied()
                        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                        .unwrap_or("platform environment observer panicked");
                    FlutterError::report_error(
                        &FlutterErrorDetails::new(message)
                            .library("widgets library")
                            .context(ErrorDescription::new(format!(
                                "while dispatching notifications for WidgetsBindingObserver.{}",
                                kind.callback_name(),
                            ))),
                    );
                }
            }
        }
    }
}

impl Application {
    /// Returns a registration handle that does not borrow the application.
    #[must_use]
    pub fn window_environment_observers(&self) -> WindowEnvironmentObservers {
        self.window_environment_observers.clone()
    }

    /// Observes committed metrics, text scale, brightness, accessibility
    /// settings, and locale changes for live application views.
    pub fn observe_window_environment(
        &self,
        observer: impl for<'a> Fn(WindowEnvironmentChange<'a>) + 'static,
    ) -> WindowEnvironmentSubscription {
        self.window_environment_observers.observe(observer)
    }
}
