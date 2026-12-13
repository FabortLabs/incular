//! The platform-facing route provider and its multi-entry history policy.

use super::route_uri::same_history_location;
use super::router::{
    RouteInformation, RouteInformationListener, RouteInformationProvider,
    RouteInformationReportingType, RouteInformationSubscription, RouterError,
};
use incular_platform::{FlutterPlatformMessenger, RouteInformationUpdate, SystemNavigator};
use std::{
    cell::RefCell,
    future::{Future, poll_fn},
    pin::Pin,
    rc::{Rc, Weak},
    task::{Context, Poll, Waker},
};

/// An outstanding route history update to poll on the host's UI executor.
pub type RouteHistoryTask = Pin<Box<dyn Future<Output = ()> + 'static>>;

type HistoryReporter = dyn Fn(RouteInformation, bool);
pub(super) type HistoryCall = Pin<Box<dyn Future<Output = Result<(), RouterError>> + 'static>>;

struct ProviderState {
    value: RouteInformation,
    engine_uri: String,
    listeners: Vec<Weak<dyn Fn(RouteInformation)>>,
    #[cfg(debug_assertions)]
    _allocation: Option<incular_core::memory::allocations::ObjectLifetime>,
}

/// Synchronizes the router's route information with the platform history.
/// Use an application route-information bridge to deliver incoming links.
#[derive(Clone)]
pub struct PlatformRouteInformationProvider {
    state: Rc<RefCell<ProviderState>>,
    report: Rc<HistoryReporter>,
}

impl PlatformRouteInformationProvider {
    /// Creates a provider with a route to display and the host's initial URI.
    /// These can differ, for example when an application replaces its startup
    /// route after restoring previously saved state.
    ///
    /// `schedule` drives outstanding acknowledgements on the host's UI
    /// executor; the two host messages are sent in order without waiting for
    /// either acknowledgment. Channel failures are delivered to `on_error`.
    pub fn new<M>(
        initial: RouteInformation,
        platform_default_route_name: impl AsRef<str>,
        messenger: M,
        schedule: impl Fn(RouteHistoryTask) + 'static,
        on_error: impl Fn(RouterError) + 'static,
    ) -> Self
    where
        M: FlutterPlatformMessenger + Clone + 'static,
        M::Error: std::fmt::Display,
    {
        let on_error = Rc::new(on_error);
        let report = move |route: RouteInformation, replace| {
            let mut mode_channel = SystemNavigator::new(messenger.clone());
            let mut route_channel = SystemNavigator::new(messenger.clone());
            let calls: [HistoryCall; 2] = [
                Box::pin(async move {
                    mode_channel
                        .select_multi_entry_history()
                        .await
                        .map_err(|error| RouterError::Provider(error.to_string()))
                }),
                Box::pin(async move {
                    route_channel
                        .route_information_updated(
                            route.uri(),
                            RouteInformationUpdate {
                                state: route.state().cloned().unwrap_or_default(),
                                replace,
                            },
                        )
                        .await
                        .map_err(|error| RouterError::Provider(error.to_string()))
                }),
            ];
            let on_error = on_error.clone();
            dispatch_history_calls(calls, &schedule, move |error| on_error(error));
        };
        Self {
            state: Rc::new(RefCell::new(ProviderState {
                value: initial,
                engine_uri: RouteInformation::from_uri(platform_default_route_name)
                    .uri()
                    .to_owned(),
                listeners: Vec::new(),
                #[cfg(debug_assertions)]
                _allocation: {
                    use incular_core::memory::allocations::{MemoryAllocations, ObjectLifetime};
                    MemoryAllocations::current()
                        .has_listeners()
                        .then(|| ObjectLifetime::new("widgets", "PlatformRouteInformationProvider"))
                },
            })),
            report: Rc::new(report),
        }
    }
}

pub(super) fn dispatch_history_calls<const N: usize>(
    calls: [HistoryCall; N],
    schedule: &impl Fn(RouteHistoryTask),
    on_error: impl Fn(RouterError) + 'static,
) {
    let mut task = Box::pin(await_history_calls(calls, on_error));
    if task
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
        .is_pending()
    {
        schedule(task);
    }
}

async fn await_history_calls<const N: usize>(
    calls: [HistoryCall; N],
    on_error: impl Fn(RouterError),
) {
    let mut calls = calls.map(Some);
    poll_fn(|cx| {
        let outcomes = calls.each_mut().map(|slot| {
            let call = slot.as_mut()?;
            if let Poll::Ready(outcome) = call.as_mut().poll(cx) {
                *slot = None;
                return outcome.err();
            }
            None
        });
        // Both calls are first polled before reporting an error. A host can
        // delay or reject the mode acknowledgment without suppressing a route.
        for error in outcomes.into_iter().flatten() {
            on_error(error);
        }
        if calls.iter().all(Option::is_none) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
}

fn has_live_listeners(listeners: &[Weak<dyn Fn(RouteInformation)>]) -> bool {
    listeners.iter().any(|entry| entry.strong_count() != 0)
}

impl RouteInformationProvider for PlatformRouteInformationProvider {
    fn value(&self) -> RouteInformation {
        self.state.borrow().value.clone()
    }

    fn accepts_platform_updates(&self) -> bool {
        has_live_listeners(&self.state.borrow().listeners)
    }

    fn set_platform_route_information(&self, information: RouteInformation) {
        let listeners = {
            let mut state = self.state.borrow_mut();
            state.engine_uri = information.uri().to_owned();
            state.value = information.clone();
            state.listeners.retain(|entry| entry.strong_count() != 0);
            state.listeners.clone()
        };
        for listener in listeners.into_iter().filter_map(|entry| entry.upgrade()) {
            listener(information.clone());
        }
    }

    fn subscribe(&self, listener: RouteInformationListener) -> RouteInformationSubscription {
        let mut state = self.state.borrow_mut();
        state.listeners.retain(|entry| entry.strong_count() != 0);
        state.listeners.push(Rc::downgrade(&listener));
        RouteInformationSubscription::new(listener)
    }

    fn router_reports_new_route_information(
        &self,
        information: RouteInformation,
        reporting: RouteInformationReportingType,
    ) -> Result<(), RouterError> {
        let replace = {
            let mut state = self.state.borrow_mut();
            let replace = match reporting {
                RouteInformationReportingType::None => {
                    same_history_location(&state.engine_uri, information.uri())
                }
                RouteInformationReportingType::Neglect => true,
                RouteInformationReportingType::Navigate => false,
            };
            state.engine_uri = information.uri().to_owned();
            state.value = information.clone();
            replace
        };
        (self.report)(information, replace);
        Ok(())
    }
}
