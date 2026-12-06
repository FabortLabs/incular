//! Incoming Flutter-compatible navigation messages for retained applications.

use std::{
    cell::RefCell,
    future::{Future, poll_fn},
    panic::{AssertUnwindSafe, catch_unwind},
    pin::Pin,
    rc::{Rc, Weak},
    task::Poll,
};

use incular_core::{ErrorDescription, FlutterError, FlutterErrorDetails};
use incular_platform::message_codecs::{JsonMethodCodec, JsonMethodCodecError, MethodCall};
use incular_platform::{FlutterPlatformMessenger, SystemNavigator, WindowId};
use incular_widgets::{RouteInformation, RouteInformationProvider};
use serde_json::Value;

use crate::Application;
use crate::frame::BackAttempt;

type RouteFuture = Pin<Box<dyn Future<Output = bool>>>;
type RouteObserver = dyn Fn(RouteInformation) -> RouteFuture;

// A snapshot owns the callback, not the registration that makes it eligible
// for future pushes. An in-flight observer must not keep a subscription alive.
struct RouteObserverRegistration {
    callback: Rc<RouteObserver>,
}

/// A local host task that completes `SystemNavigator.pop` independently of
/// the incoming navigation message's reply.
pub type FlutterNavigationTask = Pin<Box<dyn Future<Output = ()> + 'static>>;

#[derive(Debug, thiserror::Error)]
pub enum FlutterRouteMessageError {
    #[error(transparent)]
    Codec(#[from] JsonMethodCodecError),
    #[error("{0} requires a route location string")]
    MissingLocation(&'static str),
}

/// Removes an incoming route observer when dropped.
#[must_use = "retain the subscription to receive incoming routes"]
pub struct FlutterRouteSubscription {
    _registration: Rc<RouteObserverRegistration>,
}

/// Cloneable route registration handle usable by a running observer.
#[derive(Clone, Default)]
pub struct FlutterRouteObservers {
    observers: Rc<RefCell<Vec<Weak<RouteObserverRegistration>>>>,
}

impl FlutterRouteObservers {
    /// Registers an asynchronous observer for later route pushes.
    pub fn observe<F>(
        &self,
        observer: impl Fn(RouteInformation) -> F + 'static,
    ) -> FlutterRouteSubscription
    where
        F: Future<Output = bool> + 'static,
    {
        self.add(move |route| Box::pin(observer(route)))
    }

    fn add(
        &self,
        callback: impl Fn(RouteInformation) -> RouteFuture + 'static,
    ) -> FlutterRouteSubscription {
        let registration = Rc::new(RouteObserverRegistration {
            callback: Rc::new(callback),
        });
        let mut observers = self.observers.borrow_mut();
        observers.retain(|observer| observer.strong_count() != 0);
        observers.push(Rc::downgrade(&registration));
        FlutterRouteSubscription {
            _registration: registration,
        }
    }

    async fn dispatch(&self, route: RouteInformation) -> bool {
        let snapshot: Vec<_> = {
            let mut observers = self.observers.borrow_mut();
            observers.retain(|observer| observer.strong_count() != 0);
            observers
                .iter()
                .filter_map(Weak::upgrade)
                .map(|registration| registration.callback.clone())
                .collect()
        };
        for observer in snapshot {
            let call = catch_unwind(AssertUnwindSafe(|| observer(route.clone())));
            let result = match call {
                Ok(mut future) => {
                    poll_fn(|cx| {
                        match catch_unwind(AssertUnwindSafe(|| future.as_mut().poll(cx))) {
                            Ok(poll) => poll.map(Ok),
                            Err(payload) => Poll::Ready(Err(payload)),
                        }
                    })
                    .await
                }
                Err(payload) => Err(payload),
            };
            match result {
                Ok(true) => return true,
                Ok(false) => {}
                Err(payload) => {
                    let message = payload
                        .downcast_ref::<&str>()
                        .copied()
                        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                        .unwrap_or("route observer panicked");
                    FlutterError::report_error(
                        &FlutterErrorDetails::new(message)
                            .library("widgets library")
                            .context(ErrorDescription::new(
                                "while dispatching notifications for WidgetsBindingObserver.didPushRouteInformation",
                            )),
                    );
                }
            }
        }
        false
    }
}

impl Application {
    /// Returns a registration handle independent of the mutable host.
    #[must_use]
    pub fn flutter_route_observers(&self) -> FlutterRouteObservers {
        self.flutter_route_observers.clone()
    }

    /// Observes incoming platform routes. Listeners run in registration order
    /// until one claims the route, and may resolve asynchronously.
    pub fn observe_flutter_route_information<F>(
        &self,
        observer: impl Fn(RouteInformation) -> F + 'static,
    ) -> FlutterRouteSubscription
    where
        F: Future<Output = bool> + 'static,
    {
        self.flutter_route_observers.observe(observer)
    }

    /// Observes the URI's legacy path, query, and fragment instead of the
    /// full URI and platform state.
    pub fn observe_flutter_named_route<F>(
        &self,
        observer: impl Fn(String) -> F + 'static,
    ) -> FlutterRouteSubscription
    where
        F: Future<Output = bool> + 'static,
    {
        self.observe_flutter_route_information(move |route| observer(route.location().to_owned()))
    }

    /// Routes Flutter engine pushes into the same provider as a mounted Router.
    /// Register this after any observers that may intercept a route first.
    pub fn bridge_flutter_route_information(
        &self,
        provider: Rc<dyn RouteInformationProvider>,
    ) -> FlutterRouteSubscription {
        self.observe_flutter_route_information(move |route| {
            let accepted = provider.accepts_platform_updates();
            if accepted {
                provider.set_platform_route_information(route);
            }
            std::future::ready(accepted)
        })
    }

    /// Delivers a Flutter JSON method call for an incoming platform push.
    /// Returns a JSON success envelope containing whether an observer used
    /// the route, or `None` for an operation owned by another host handler.
    pub async fn handle_flutter_route_push_message(
        &self,
        channel: &str,
        payload: &[u8],
    ) -> Result<Option<Vec<u8>>, FlutterRouteMessageError> {
        if channel != "flutter/navigation" {
            return Ok(None);
        }
        let call = JsonMethodCodec::decode_method_call(payload)?;
        self.dispatch_flutter_route_push(&call)
            .await?
            .map(encode_navigation_reply)
            .transpose()
    }

    /// Routes all Flutter navigation method calls. An unclaimed pop
    /// starts the host fallback and returns false without waiting for its
    /// platform reply. The supplied host runs the pending task on its UI
    /// executor. A stale window cannot initiate a native pop.
    pub async fn handle_flutter_navigation_message<M>(
        &mut self,
        window: WindowId,
        channel: &str,
        payload: &[u8],
        messenger: M,
        spawn_host_fallback: impl FnOnce(FlutterNavigationTask),
    ) -> Result<Option<Vec<u8>>, FlutterRouteMessageError>
    where
        M: FlutterPlatformMessenger + 'static,
        M::Error: std::fmt::Display,
    {
        if channel != "flutter/navigation" {
            return Ok(None);
        }
        let call = JsonMethodCodec::decode_method_call(payload)?;
        let handled = if call.method == "popRoute" {
            // Release the window registry before invoking asynchronous
            // legacy pop callbacks. They may reenter navigation.
            let attempt = self.with_window_mut(window, |record| record.runtime.begin_pop_route());
            let reply = match attempt {
                Some(BackAttempt::Immediate(handled)) => Some(handled),
                Some(BackAttempt::Deferred(future)) => Some(future.await),
                None => None,
            };
            match reply {
                Some(true) => {
                    let _ = self.with_window_mut(window, |record| record.runtime.request_frame());
                    true
                }
                Some(false) => {
                    let mut request = Box::pin(async move {
                        SystemNavigator::new(messenger)
                            .pop(None)
                            .await
                            .map_err(|error| error.to_string())
                    });
                    // Enter the outgoing method before replying, but do
                    // not await the platform's acknowledgment. The native
                    // executor polls pending work with its own waker.
                    match poll_fn(|cx| Poll::Ready(request.as_mut().poll(cx))).await {
                        Poll::Ready(Ok(())) => {}
                        Poll::Ready(Err(message)) => {
                            spawn_host_fallback(Box::pin(
                                async move { report_host_pop_error(message) },
                            ));
                        }
                        Poll::Pending => spawn_host_fallback(Box::pin(async move {
                            if let Err(message) = request.await {
                                report_host_pop_error(message);
                            }
                        })),
                    }
                    false
                }
                None => false,
            }
        } else {
            self.dispatch_flutter_route_push(&call)
                .await?
                .unwrap_or(false)
        };
        Ok(Some(encode_navigation_reply(handled)?))
    }

    async fn dispatch_flutter_route_push(
        &self,
        call: &MethodCall<Value>,
    ) -> Result<Option<bool>, FlutterRouteMessageError> {
        let (uri, state) = match call.method.as_str() {
            "pushRoute" => (
                call.arguments
                    .as_str()
                    .ok_or(FlutterRouteMessageError::MissingLocation("pushRoute"))?,
                None,
            ),
            "pushRouteInformation" => (
                call.arguments
                    .get("location")
                    .and_then(Value::as_str)
                    .ok_or(FlutterRouteMessageError::MissingLocation(
                        "pushRouteInformation",
                    ))?,
                call.arguments
                    .get("state")
                    .filter(|state| !state.is_null())
                    .cloned(),
            ),
            _ => return Ok(None),
        };
        let accepted = self
            .flutter_route_observers
            .dispatch(RouteInformation::with_uri_state(uri, state))
            .await;
        Ok(Some(accepted))
    }
}

fn report_host_pop_error(message: String) {
    FlutterError::report_error(
        &FlutterErrorDetails::new(message)
            .library("widgets library")
            .context(ErrorDescription::new("while popping route")),
    );
}

fn encode_navigation_reply(accepted: bool) -> Result<Vec<u8>, FlutterRouteMessageError> {
    Ok(JsonMethodCodec::encode_success_envelope(&Value::Bool(
        accepted,
    ))?)
}
