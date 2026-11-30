//! Incoming Flutter-compatible navigation messages for retained applications.

use std::{
    cell::RefCell,
    collections::HashMap,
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

type RouteFuture = Pin<Box<dyn Future<Output = bool>>>;
type RouteObserver = dyn Fn(RouteInformation) -> RouteFuture;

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
    _observer: Rc<RouteObserver>,
}

#[derive(Default)]
pub(crate) struct FlutterRouteObservers {
    observers: RefCell<Vec<Weak<RouteObserver>>>,
}

impl FlutterRouteObservers {
    fn add(
        &self,
        callback: impl Fn(RouteInformation) -> RouteFuture + 'static,
    ) -> FlutterRouteSubscription {
        let observer: Rc<RouteObserver> = Rc::new(callback);
        let mut observers = self.observers.borrow_mut();
        observers.retain(|observer| observer.strong_count() != 0);
        observers.push(Rc::downgrade(&observer));
        FlutterRouteSubscription {
            _observer: observer,
        }
    }

    async fn dispatch(&self, route: RouteInformation) -> bool {
        let snapshot: Vec<_> = {
            let mut observers = self.observers.borrow_mut();
            observers.retain(|observer| observer.strong_count() != 0);
            observers.iter().filter_map(Weak::upgrade).collect()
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
    /// Observes incoming platform routes. Listeners run in registration order
    /// until one claims the route, and may resolve asynchronously.
    pub fn observe_flutter_route_information<F>(
        &self,
        observer: impl Fn(RouteInformation) -> F + 'static,
    ) -> FlutterRouteSubscription
    where
        F: Future<Output = bool> + 'static,
    {
        self.flutter_route_observers
            .add(move |route| Box::pin(observer(route)))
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
            provider.set_platform_route_information(route);
            std::future::ready(true)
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
            match self.with_window_mut(window, |record| record.runtime.handle_pop_route()) {
                Some(true) => true,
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
            .dispatch(route_information(uri, state))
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

fn route_information(input: &str, state: Option<Value>) -> RouteInformation {
    let network_path = input.starts_with("//");
    let absolute_input = if network_path {
        format!("http:{input}")
    } else {
        input.to_owned()
    };
    let parsed = url::Url::parse(&absolute_input).ok();
    let serialized = match parsed.as_ref() {
        Some(parsed) => {
            let start = if network_path { "http:".len() } else { 0 };
            let mut serialized = parsed.as_str()[start..].to_owned();
            // WHATWG URLs add a root slash for a bare authority. Dart Uri
            // retains the empty original path while its legacy view uses "/".
            if parsed.path() == "/"
                && let Some((_, authority)) = absolute_input.split_once("://")
                && !authority
                    .split(['?', '#'])
                    .next()
                    .unwrap_or("")
                    .contains('/')
            {
                serialized.remove(parsed[..url::Position::BeforePath].len() - start);
            }
            serialized
        }
        None => input.to_owned(),
    };
    let uri = normalize_percent_escapes(&serialized);
    let (path, query, fragment) = if let Some(parsed) = parsed.as_ref() {
        (parsed.path(), parsed.query(), parsed.fragment())
    } else {
        let (before_fragment, fragment) = uri
            .split_once('#')
            .map_or((&*uri, None), |(a, b)| (a, Some(b)));
        let (path, query) = before_fragment
            .split_once('?')
            .map_or((before_fragment, None), |(a, b)| (a, Some(b)));
        (path, query, fragment)
    };

    let mut location = if path.is_empty() {
        "/".to_owned()
    } else {
        percent_encoding::percent_decode_str(path)
            .decode_utf8_lossy()
            .into_owned()
    };
    if let Some(query) = query {
        // Dart Uri.queryParametersAll groups repeats in first-key order.
        // Building the legacy Uri uses form encoding for spaces, then
        // decodes percent escapes but not the literal query plus sign.
        let mut groups: Vec<(std::borrow::Cow<'_, str>, Vec<std::borrow::Cow<'_, str>>)> =
            Vec::new();
        let mut key_index = HashMap::new();
        for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
            let index = *key_index.entry(key.clone()).or_insert_with(|| {
                groups.push((key, Vec::new()));
                groups.len() - 1
            });
            groups[index].1.push(value);
        }
        let mut separator = '?';
        for (key, values) in groups {
            for value in values {
                location.push(separator);
                separator = '&';
                append_legacy_query_part(&mut location, &key);
                if !value.is_empty() {
                    location.push('=');
                    append_legacy_query_part(&mut location, &value);
                }
            }
        }
    }
    if let Some(fragment) = fragment.filter(|fragment| !fragment.is_empty()) {
        location.push('#');
        location.push_str(&percent_encoding::percent_decode_str(fragment).decode_utf8_lossy());
    }
    RouteInformation::from_platform_uri(uri, location, state)
}

fn append_legacy_query_part(location: &mut String, part: &str) {
    location.extend(
        part.chars()
            .map(|character| if character == ' ' { '+' } else { character }),
    );
}

fn normalize_percent_escapes(value: &str) -> String {
    fn hex(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut result = Vec::with_capacity(value.len());
    let mut bytes = value.as_bytes();
    while let Some((&first, rest)) = bytes.split_first() {
        if first == b'%'
            && let [high, low, tail @ ..] = rest
            && let (Some(high), Some(low)) = (hex(*high), hex(*low))
        {
            let decoded = high * 16 + low;
            if decoded.is_ascii_alphanumeric() || matches!(decoded, b'-' | b'.' | b'_' | b'~') {
                result.push(decoded);
            } else {
                result.extend_from_slice(&[b'%', HEX[high as usize], HEX[low as usize]]);
            }
            bytes = tail;
        } else {
            if !first.is_ascii() || first <= b' ' || first == b'%' {
                result.extend_from_slice(&[
                    b'%',
                    HEX[(first >> 4) as usize],
                    HEX[(first & 15) as usize],
                ]);
            } else {
                result.push(first);
            }
            bytes = rest;
        }
    }
    String::from_utf8(result).expect("URI serialization is ASCII")
}
