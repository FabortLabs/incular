//! Route information, router delegates, and application back dispatch.
//!
//! This module is the renderer-independent counterpart of Flutter's
//! `Router` family. Parsing and delegate application run synchronously by
//! default, but can defer completion without blocking the UI or replacing the
//! currently accepted route. The router owns its subscriptions, restoration
//! snapshot, reporting policy, and back transaction.

use super::{Widget, link_routes::LinkedRouter};
use crate::back_gesture::{
    BackGestureObserver, BackGestureObserverRegistration, add_shared_back_gesture_observer,
};
use crate::{BuildContext, UiFuture};
use incular_animation::scheduler::{add_post_frame_callback, schedule_frame};
#[cfg(debug_assertions)]
use incular_core::FlutterErrorDetails;
use incular_core::{FlutterError, RestorationKey, RestorationScope};
use serde_json::{Value, json};
use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::BTreeMap,
    fmt,
    rc::{Rc, Weak},
};
type RouteParser<T> = Rc<dyn Fn(&RouteInformation) -> Result<T, RouterError>>;
type ContextRouteParser<T> =
    Rc<dyn for<'a> Fn(&RouteInformation, &BuildContext<'a>) -> RouteWork<T>>;
type RouteRestorer<T> = Rc<dyn Fn(&T) -> Result<RouteInformation, RouterError>>;
type SetRoutePath<T> = Rc<dyn Fn(T) -> Result<(), RouterError>>;
type PopRoute = Rc<dyn Fn() -> bool>;
type NavigationNotificationListeners = Rc<RefCell<Vec<Weak<dyn Fn(NavigationNotification)>>>>;

/// Normalizes a named route while retaining its query and fragment suffix.
///
/// Flutter's default route provider treats a route as a URI location but
/// application route tables conventionally use a leading slash.  Keeping the
/// suffix byte-for-byte makes deep links and browser-like providers lossless.
#[must_use]
pub fn normalize_route_location(location: &str) -> String {
    let location = location.trim();
    if location.is_empty() {
        return "/".to_owned();
    }
    let split = location
        .char_indices()
        .find(|(_, character)| matches!(character, '?' | '#'))
        .map(|(index, _)| index)
        .unwrap_or(location.len());
    let (path, suffix) = location.split_at(split);
    let path = if path.is_empty() {
        "/".to_owned()
    } else if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("/{path}")
    };
    format!("{path}{suffix}")
}

/// A location delivered to or reported by a router.
#[derive(Clone, Debug, PartialEq)]
pub struct RouteInformation {
    location: String,
    platform_uri: Option<Box<str>>,
    state: Option<Value>,
}

impl RouteInformation {
    /// Creates route information from a URI-like location.
    #[must_use]
    pub fn new(location: impl AsRef<str>) -> Self {
        Self {
            location: normalize_route_location(location.as_ref()),
            platform_uri: None,
            state: None,
        }
    }

    /// Creates route information with a serializable platform state value.
    #[must_use]
    pub fn with_state(location: impl AsRef<str>, state: Option<Value>) -> Self {
        Self {
            location: normalize_route_location(location.as_ref()),
            platform_uri: None,
            state,
        }
    }

    /// Parses a URI instead of normalizing it as a named route.
    ///
    /// Unlike [`Self::new`], this preserves a relative path as relative and
    /// keeps any scheme or authority in [`Self::uri`].
    #[must_use]
    pub fn from_uri(uri: impl AsRef<str>) -> Self {
        Self::with_uri_state(uri, None)
    }

    /// Parses a URI and associates a serializable platform state payload.
    #[must_use]
    pub fn with_uri_state(uri: impl AsRef<str>, state: Option<Value>) -> Self {
        super::route_uri::parse(uri.as_ref(), state)
    }

    /// Creates route information from an embedder's parsed URI. The legacy
    /// location omits the scheme and authority and may be a relative route.
    #[doc(hidden)]
    #[must_use]
    pub fn from_platform_uri(uri: String, location: String, state: Option<Value>) -> Self {
        Self {
            platform_uri: Some(uri.into_boxed_str()),
            location,
            state,
        }
    }

    /// Returns the named route location. For platform URIs this is the
    /// legacy path, query, and fragment without the scheme or authority.
    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }

    /// Returns the full URI when constructed from a URI; otherwise the
    /// normalized named location.
    #[must_use]
    pub fn uri(&self) -> &str {
        self.platform_uri.as_deref().unwrap_or(&self.location)
    }

    /// Whether these routes address the same history location, ignoring
    /// state, authority, scheme, and query ordering but not duplicates.
    #[must_use]
    pub fn same_history_location(&self, other: &Self) -> bool {
        super::route_uri::same_history_location(self.uri(), other.uri())
    }

    /// Returns the optional platform state payload.
    #[must_use]
    pub fn state(&self) -> Option<&Value> {
        self.state.as_ref()
    }

    /// Returns a copy with a different optional state payload.
    #[must_use]
    pub fn map_state(mut self, state: Option<Value>) -> Self {
        self.state = state;
        self
    }

    /// Encodes route information for a [`RestorationScope`].
    #[must_use]
    pub fn to_json(&self) -> Value {
        if let Some(uri) = self.platform_uri.as_deref() {
            json!({ "location": self.location, "state": self.state, "uri": uri })
        } else {
            json!({ "location": self.location, "state": self.state })
        }
    }

    /// Decodes route information written by [`Self::to_json`].
    pub fn from_json(value: &Value) -> Result<Self, RouterError> {
        let object = value
            .as_object()
            .ok_or_else(|| RouterError::Restoration("route information is not an object".into()))?;
        let location = object
            .get("location")
            .and_then(Value::as_str)
            .ok_or_else(|| RouterError::Restoration("route information has no location".into()))?;
        let state = object
            .get("state")
            .cloned()
            .filter(|state| !state.is_null());
        Ok(
            if let Some(uri) = object.get("uri").and_then(Value::as_str) {
                Self::from_platform_uri(uri.to_owned(), location.to_owned(), state)
            } else {
                Self::with_state(location, state)
            },
        )
    }
}

impl Default for RouteInformation {
    fn default() -> Self {
        Self::new("/")
    }
}

impl From<&str> for RouteInformation {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<String> for RouteInformation {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

/// How a router report should affect platform history.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RouteInformationReportingType {
    /// Use this provider's default history policy.
    #[default]
    None,
    /// Replace the current platform entry without adding history.
    Neglect,
    /// Add a new platform history entry.
    Navigate,
}

/// Error returned by route parsing, delegate updates, or restoration data.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RouterError {
    /// A provider or platform rejected a route report.
    #[error("route provider: {0}")]
    Provider(String),
    /// A parser rejected route information.
    #[error("route parser: {0}")]
    Parse(String),
    /// A named route could not be built by the route table or its fallback.
    #[error(transparent)]
    RouteGeneration(incular_core::FlutterError),
    /// A delegate rejected a parsed route configuration.
    #[error("router delegate: {0}")]
    Delegate(String),
    /// A restoration value was malformed or unavailable.
    #[error("router restoration: {0}")]
    Restoration(String),
    /// A router configuration violated the provider/parser pairing contract.
    #[error("invalid router configuration: {0}")]
    InvalidConfiguration(String),
}

impl RouterError {
    #[must_use]
    pub fn message(message: impl Into<String>) -> Self {
        Self::Delegate(message.into())
    }
}

/// A subscription that keeps one route-provider listener alive.
pub struct RouteInformationSubscription {
    _listener: Option<RouteInformationListener>,
}

impl RouteInformationSubscription {
    pub(super) fn new(listener: RouteInformationListener) -> Self {
        Self {
            _listener: Some(listener),
        }
    }
}

impl fmt::Debug for RouteInformationSubscription {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RouteInformationSubscription(..)")
    }
}

/// A retained route-information callback.
pub type RouteInformationListener = Rc<dyn Fn(RouteInformation)>;

/// The platform route-information boundary used by [`Router`].
pub trait RouteInformationProvider: 'static {
    /// Returns the current platform route.
    fn value(&self) -> RouteInformation;

    /// Whether the platform chose [`Self::value`], as a link or an address
    /// does. A plain start is at `/` because no route was named.
    fn names_route(&self) -> bool {
        self.value() != RouteInformation::default()
    }

    /// Whether an incoming platform message should be claimed. Explicit
    /// platform-history providers opt in only while they have listeners.
    fn accepts_platform_updates(&self) -> bool {
        true
    }

    /// Publishes a platform-originated route change into this provider.
    ///
    /// Native deep links and application activations use this path; it is
    /// deliberately distinct from [`Self::router_reports_new_route_information`],
    /// which reports a route chosen by the application back to platform history.
    fn set_platform_route_information(&self, information: RouteInformation);

    /// Subscribes to platform-originated route changes.
    fn subscribe(&self, listener: RouteInformationListener) -> RouteInformationSubscription;

    /// Reports a delegate-originated route change to platform history.
    fn router_reports_new_route_information(
        &self,
        information: RouteInformation,
        reporting: RouteInformationReportingType,
    ) -> Result<(), RouterError>;
}

#[derive(Default)]
struct MemoryProviderState {
    value: RouteInformation,
    listeners: Vec<Weak<dyn Fn(RouteInformation)>>,
    reports: Vec<(RouteInformation, RouteInformationReportingType)>,
}

/// A deterministic in-memory provider for desktop adapters and tests.
#[derive(Clone)]
pub struct MemoryRouteInformationProvider {
    state: Rc<RefCell<MemoryProviderState>>,
}

impl fmt::Debug for MemoryRouteInformationProvider {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MemoryRouteInformationProvider")
            .field("value", &self.value())
            .field("report_count", &self.report_count())
            .finish()
    }
}

impl MemoryRouteInformationProvider {
    /// Creates a provider with the supplied initial location.
    #[must_use]
    pub fn new(initial: impl Into<RouteInformation>) -> Self {
        Self {
            state: Rc::new(RefCell::new(MemoryProviderState {
                value: initial.into(),
                ..MemoryProviderState::default()
            })),
        }
    }

    /// Creates a provider with the platform's conventional root route.
    #[must_use]
    pub fn root() -> Self {
        Self::new(RouteInformation::default())
    }

    /// Publishes a platform-originated route and notifies listeners.
    pub fn set_value(&self, value: impl Into<RouteInformation>) {
        let value = value.into();
        let listeners = {
            let mut state = self.state.borrow_mut();
            state.value = value.clone();
            state
                .listeners
                .retain(|listener| listener.strong_count() > 0);
            state
                .listeners
                .iter()
                .filter_map(Weak::upgrade)
                .collect::<Vec<_>>()
        };
        for listener in listeners {
            listener(value.clone());
        }
    }

    /// Takes a route the router chose, without a word to the listeners or an
    /// entry in [`Self::reports`].
    pub(super) fn accept(&self, value: RouteInformation) {
        self.state.borrow_mut().value = value;
    }

    /// Convenience alias matching the platform provider vocabulary.
    pub fn push(&self, value: impl Into<RouteInformation>) {
        self.set_value(value);
    }

    /// Returns all reports made by a router delegate.
    #[must_use]
    pub fn reports(&self) -> Vec<(RouteInformation, RouteInformationReportingType)> {
        self.state.borrow().reports.clone()
    }

    /// Returns the number of reports made by a router delegate.
    #[must_use]
    pub fn report_count(&self) -> usize {
        self.state.borrow().reports.len()
    }

    /// Clears the report log without changing the current route.
    pub fn clear_reports(&self) {
        self.state.borrow_mut().reports.clear();
    }
}

impl Default for MemoryRouteInformationProvider {
    fn default() -> Self {
        Self::root()
    }
}

impl RouteInformationProvider for MemoryRouteInformationProvider {
    fn value(&self) -> RouteInformation {
        self.state.borrow().value.clone()
    }

    fn set_platform_route_information(&self, information: RouteInformation) {
        self.set_value(information);
    }

    fn subscribe(&self, listener: RouteInformationListener) -> RouteInformationSubscription {
        self.state
            .borrow_mut()
            .listeners
            .push(Rc::downgrade(&listener));
        RouteInformationSubscription {
            _listener: Some(listener),
        }
    }

    fn router_reports_new_route_information(
        &self,
        information: RouteInformation,
        reporting: RouteInformationReportingType,
    ) -> Result<(), RouterError> {
        let mut state = self.state.borrow_mut();
        state.value = information.clone();
        state.reports.push((information, reporting));
        Ok(())
    }
}

type RouteWorkCompletion<T> = Box<dyn FnOnce(Result<T, RouterError>)>;
type RouteWorkLease = Box<dyn Any>;
type DeferredRouteWork<T> = Box<dyn FnOnce(RouteWorkCompletion<T>) -> Option<RouteWorkLease>>;
type ResumeRouteWork<T, U> = fn(
    &Rc<RefCell<RouterRuntime<T>>>,
    RouteAttempt,
    Result<U, RouterError>,
) -> Result<(), RouterError>;

/// One parser or delegate operation: immediate, or deferred on the UI thread.
///
/// This leaves the ordinary synchronous path allocation-free and does not
/// require synchronous route types to implement `Clone`.
pub struct RouteWork<T>(RouteWorkState<T>);

enum RouteWorkState<T> {
    Ready(Result<T, RouterError>),
    Deferred(DeferredRouteWork<T>),
}

impl<T: 'static> RouteWork<T> {
    /// An operation which is already complete.
    pub fn ready(outcome: Result<T, RouterError>) -> Self {
        Self(RouteWorkState::Ready(outcome))
    }

    /// Completes when this UI-thread future finishes. The router keeps the
    /// completion subscribed only while the operation is current.
    pub fn from_future(future: UiFuture<T, RouterError>) -> Self
    where
        T: Clone,
    {
        Self(RouteWorkState::Deferred(Box::new(move |handle| {
            future
                .listen_once(handle)
                .map(move |lease| Box::new((lease, future)) as RouteWorkLease)
        })))
    }
}

/// Parses and restores a typed router configuration.
pub trait RouteInformationParser<T>: 'static {
    /// Parses platform route information into delegate configuration.
    fn parse_route_information(&self, _information: &RouteInformation) -> Result<T, RouterError> {
        Err(RouterError::Parse(
            "this parser requires asynchronous route work".into(),
        ))
    }

    /// Starts parsing platform route information. Implement this hook
    /// instead of the synchronous method when the result can be deferred.
    fn parse_route_information_work(&self, information: &RouteInformation) -> RouteWork<T>
    where
        T: 'static,
    {
        RouteWork::ready(self.parse_route_information(information))
    }

    /// Whether this parser must run at its mounted build context.
    fn uses_build_context(&self) -> bool {
        false
    }

    /// Parses with a mounted context. Tracked inherited reads invalidate only
    /// the router's parsing builder; untracked reads do not request a reparse.
    /// A custom implementation should return true from [`Self::uses_build_context`].
    fn parse_route_information_with_dependencies(
        &self,
        information: &RouteInformation,
        _context: &BuildContext<'_>,
    ) -> RouteWork<T>
    where
        T: 'static,
    {
        self.parse_route_information_work(information)
    }

    /// Converts the delegate's current configuration back into route information.
    fn restore_route_information(&self, configuration: &T)
    -> Result<RouteInformation, RouterError>;
}

/// A closure-backed route parser for application-owned route types.
pub struct ClosureRouteInformationParser<T> {
    parse: ClosureRouteParser<T>,
    restore: RouteRestorer<T>,
}

enum ClosureRouteParser<T> {
    Synchronous(RouteParser<T>),
    Contextual(ContextRouteParser<T>),
}

impl<T> Clone for ClosureRouteInformationParser<T> {
    fn clone(&self) -> Self {
        Self {
            parse: match &self.parse {
                ClosureRouteParser::Synchronous(parse) => {
                    ClosureRouteParser::Synchronous(parse.clone())
                }
                ClosureRouteParser::Contextual(parse) => {
                    ClosureRouteParser::Contextual(parse.clone())
                }
            },
            restore: self.restore.clone(),
        }
    }
}

impl<T> ClosureRouteInformationParser<T> {
    /// Creates a parser from parse and restore closures.
    #[must_use]
    pub fn new(
        parse: impl Fn(&RouteInformation) -> Result<T, RouterError> + 'static,
        restore: impl Fn(&T) -> Result<RouteInformation, RouterError> + 'static,
    ) -> Self {
        Self {
            parse: ClosureRouteParser::Synchronous(Rc::new(parse)),
            restore: Rc::new(restore),
        }
    }

    /// Creates a parser that reads inherited state during the router's build.
    #[must_use]
    pub fn with_dependencies(
        parse: impl for<'a> Fn(&RouteInformation, &BuildContext<'a>) -> Result<T, RouterError> + 'static,
        restore: impl Fn(&T) -> Result<RouteInformation, RouterError> + 'static,
    ) -> Self
    where
        T: 'static,
    {
        Self::with_dependency_work(
            move |info, context| RouteWork::ready(parse(info, context)),
            restore,
        )
    }

    /// Creates a context-dependent parser that may defer its result.
    #[must_use]
    pub fn with_dependency_work(
        parse: impl for<'a> Fn(&RouteInformation, &BuildContext<'a>) -> RouteWork<T> + 'static,
        restore: impl Fn(&T) -> Result<RouteInformation, RouterError> + 'static,
    ) -> Self {
        Self {
            parse: ClosureRouteParser::Contextual(Rc::new(parse)),
            restore: Rc::new(restore),
        }
    }
}

impl<T: 'static> RouteInformationParser<T> for ClosureRouteInformationParser<T> {
    fn parse_route_information(&self, information: &RouteInformation) -> Result<T, RouterError> {
        match &self.parse {
            ClosureRouteParser::Synchronous(parse) => parse(information),
            ClosureRouteParser::Contextual(_) => Err(RouterError::Parse(
                "this parser requires a mounted Router context".into(),
            )),
        }
    }

    fn uses_build_context(&self) -> bool {
        matches!(&self.parse, ClosureRouteParser::Contextual(_))
    }

    fn parse_route_information_with_dependencies(
        &self,
        information: &RouteInformation,
        context: &BuildContext<'_>,
    ) -> RouteWork<T> {
        match &self.parse {
            ClosureRouteParser::Synchronous(parse) => RouteWork::ready(parse(information)),
            ClosureRouteParser::Contextual(parse) => parse(information, context),
        }
    }

    fn restore_route_information(
        &self,
        configuration: &T,
    ) -> Result<RouteInformation, RouterError> {
        (self.restore)(configuration)
    }
}

/// A parser for applications whose route configuration is just a location.
#[derive(Clone, Copy, Debug, Default)]
pub struct StringRouteInformationParser;

impl RouteInformationParser<String> for StringRouteInformationParser {
    fn parse_route_information(
        &self,
        information: &RouteInformation,
    ) -> Result<String, RouterError> {
        Ok(information.location().to_owned())
    }

    fn restore_route_information(
        &self,
        configuration: &String,
    ) -> Result<RouteInformation, RouterError> {
        Ok(RouteInformation::new(configuration))
    }
}

/// A subscription that keeps one delegate listener alive.
pub struct RouterDelegateSubscription {
    _listener: Option<RouterDelegateListener>,
}

impl RouterDelegateSubscription {
    /// Keeps `listener`, of which the delegate holds a [`Weak`], alive.
    #[must_use]
    pub fn new(listener: RouterDelegateListener) -> Self {
        Self {
            _listener: Some(listener),
        }
    }
}

impl fmt::Debug for RouterDelegateSubscription {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RouterDelegateSubscription(..)")
    }
}

/// A callback fired after a router delegate's current configuration changes.
pub type RouterDelegateListener = Rc<dyn Fn()>;

/// The retained route delegate consumed by [`Router`].
pub trait RouterDelegate<T>: 'static {
    /// Builds the current route subtree.
    fn build(&self) -> Widget;

    /// Returns the state which should be reflected in platform history.
    fn current_configuration(&self) -> Option<T>;

    /// Applies a newly parsed route.
    fn set_new_route_path(&self, configuration: T) -> Result<(), RouterError>;

    /// Applies the platform's initial route.  The default matches Flutter's
    /// delegate contract and forwards to [`Self::set_new_route_path`].
    fn set_initial_route_path(&self, configuration: T) -> Result<(), RouterError> {
        self.set_new_route_path(configuration)
    }

    /// Applies restored state.  The default forwards to the new-route hook.
    fn set_restored_route_path(&self, configuration: T) -> Result<(), RouterError> {
        self.set_new_route_path(configuration)
    }

    /// Starts a new-route update. Override when applying a route can defer.
    fn set_new_route_path_work(&self, configuration: T) -> RouteWork<()> {
        RouteWork::ready(self.set_new_route_path(configuration))
    }

    /// Starts an initial-route update. The default preserves the synchronous
    /// initial-route hook; asynchronous delegates can forward to new-route work.
    fn set_initial_route_path_work(&self, configuration: T) -> RouteWork<()> {
        RouteWork::ready(self.set_initial_route_path(configuration))
    }

    /// Starts a restored-route update, preserving the synchronous hook by default.
    fn set_restored_route_path_work(&self, configuration: T) -> RouteWork<()> {
        RouteWork::ready(self.set_restored_route_path(configuration))
    }

    /// Handles one system back request.  `true` means the delegate consumed it.
    fn pop_route(&self) -> bool;

    /// Observes delegate state changes.
    fn subscribe(&self, listener: RouterDelegateListener) -> RouterDelegateSubscription;
}

struct BasicDelegateState<T> {
    configuration: Option<T>,
    /// Accepted-commit counter.  Each committed application bumps it, so an
    /// outer application can detect a nested commit and must not overwrite it.
    revision: u64,
    listeners: Vec<Weak<dyn Fn()>>,
}

/// A small retained delegate useful for app shells that own their route state
/// in a controller rather than implementing a bespoke delegate type.
///
/// Reentrancy contracts for the application-provided `T`:
/// - `T::drop` may reenter the delegate: replaced configurations retire
///   outside state borrows.
/// - `T::clone` must not reenter the delegate: `current_configuration`
///   clones under a state borrow because the source cannot be released
///   mid-clone, while the route callback receives its copy outside borrows.
///   Every other clone under a runtime borrow is a framework-owned type.
#[derive(Clone)]
pub struct BasicRouterDelegate<T: Clone + 'static> {
    state: Rc<RefCell<BasicDelegateState<T>>>,
    builder: Rc<dyn Fn() -> Widget>,
    set_path: Rc<RefCell<Option<SetRoutePath<T>>>>,
    pop: Rc<RefCell<Option<PopRoute>>>,
}

impl<T: Clone + 'static> fmt::Debug for BasicRouterDelegate<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BasicRouterDelegate")
            .field(
                "configuration",
                &self.state.borrow().configuration.is_some(),
            )
            .finish_non_exhaustive()
    }
}

impl<T: Clone + 'static> BasicRouterDelegate<T> {
    /// Creates a delegate whose widget is rebuilt from `builder`.
    #[must_use]
    pub fn new(builder: impl Fn() -> Widget + 'static) -> Self {
        Self {
            state: Rc::new(RefCell::new(BasicDelegateState {
                configuration: None,
                revision: 0,
                listeners: Vec::new(),
            })),
            builder: Rc::new(builder),
            set_path: Rc::new(RefCell::new(None)),
            pop: Rc::new(RefCell::new(None)),
        }
    }

    /// Seeds the current configuration before the router is built.
    pub fn set_configuration(&self, configuration: T) {
        let mut state = self.state.borrow_mut();
        state.revision = state.revision.checked_add(1).expect("revision exhausted");
        let previous = state.configuration.replace(configuration);
        drop(state);
        // The replaced configuration drops outside the borrow: `T` is
        // application-provided and its destructor may reenter the delegate.
        drop(previous);
        self.notify();
    }

    /// Installs application logic invoked for new and initial route paths.
    pub fn on_set_new_route_path(&self, callback: impl Fn(T) -> Result<(), RouterError> + 'static) {
        // Retire the replaced callback outside the registration borrow: its
        // destructor is application code and may reenter registration.
        let previous = self.set_path.borrow_mut().replace(Rc::new(callback));
        drop(previous);
    }

    /// Installs the system-back callback.
    pub fn on_pop_route(&self, callback: impl Fn() -> bool + 'static) {
        // Retire the replaced callback outside the registration borrow: its
        // destructor is application code and may reenter registration.
        let previous = self.pop.borrow_mut().replace(Rc::new(callback));
        drop(previous);
    }

    /// Notifies the router that the delegate's current configuration changed.
    pub fn notify(&self) {
        let listeners = {
            let mut state = self.state.borrow_mut();
            state
                .listeners
                .retain(|listener| listener.strong_count() > 0);
            state
                .listeners
                .iter()
                .filter_map(Weak::upgrade)
                .collect::<Vec<_>>()
        };
        for listener in listeners {
            listener();
        }
    }

    /// Applies one route, atomically from the caller's perspective.
    ///
    /// The callback handle is cloned before invocation so no registration
    /// borrow spans application code, and the accepted revision is snapshotted
    /// so a nested application is detected below.  A rejection leaves the
    /// previously accepted configuration untouched and emits nothing.  When a
    /// nested application committed meanwhile, the outer acceptance is
    /// superseded: it still reports success (the callback accepted the route)
    /// but must not overwrite the newer configuration — and there is no
    /// rollback, which would erase the reentrant change.
    fn apply(&self, configuration: T) -> Result<(), RouterError> {
        let callback = self.set_path.borrow().as_ref().cloned();
        let revision = self.state.borrow().revision;
        if let Some(callback) = callback {
            callback(configuration.clone())?;
        }
        {
            let mut state = self.state.borrow_mut();
            if state.revision != revision {
                return Ok(());
            }
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
            let previous = state.configuration.replace(configuration);
            drop(state);
            // Retired outside the borrow for the same reason as in
            // `set_configuration`: a `T` destructor may reenter.
            drop(previous);
        }
        self.notify();
        Ok(())
    }
}

impl<T: Clone + 'static> RouterDelegate<T> for BasicRouterDelegate<T> {
    fn build(&self) -> Widget {
        (self.builder)()
    }

    fn current_configuration(&self) -> Option<T> {
        self.state.borrow().configuration.clone()
    }

    fn set_new_route_path(&self, configuration: T) -> Result<(), RouterError> {
        self.apply(configuration)
    }

    fn pop_route(&self) -> bool {
        // Clone the handle first: the callback is application code and may
        // replace the registration while it runs.
        let callback = self.pop.borrow().as_ref().cloned();
        callback.is_some_and(|callback| callback())
    }

    fn subscribe(&self, listener: RouterDelegateListener) -> RouterDelegateSubscription {
        self.state
            .borrow_mut()
            .listeners
            .push(Rc::downgrade(&listener));
        RouterDelegateSubscription {
            _listener: Some(listener),
        }
    }
}

type DispatcherCell = RefCell<BackDispatcherState>;

struct BackCallbackEntry {
    callback: Weak<dyn Fn() -> bool>,
    /// A [`Router`]'s own callback. It pops routes, and the mounted navigator
    /// already says whether there is one to pop.
    is_router: bool,
}

#[derive(Default)]
struct BackDispatcherState {
    next_id: u64,
    callbacks: BTreeMap<u64, BackCallbackEntry>,
    /// Flutter `BackButtonDispatcher._children`: the child dispatchers that
    /// took priority, in order; the last has the highest priority.
    children: Vec<Weak<DispatcherCell>>,
    /// Flutter `ChildBackButtonDispatcher.parent`; `None` for a root.
    parent: Option<Weak<DispatcherCell>>,
    /// True for a root dispatcher even after conversion into the common type.
    observes_platform_back: bool,
    /// Set by a [`RootBackButtonDispatcher`] when its first callback is
    /// added: the platform back reaches this dispatcher's callbacks while it
    /// lives. Released with the dispatcher state.
    platform_observer: Option<BackGestureObserverRegistration>,
}

/// Flutter's `BackButtonDispatcher` (`widgets/router.dart`): routes a back
/// request to the child dispatchers that took priority, newest first, and
/// then to this dispatcher's own callbacks, newest first.
///
/// A [`Router`] registers its delegate's `pop_route` here. Nested routers
/// use a [`ChildBackButtonDispatcher`] from [`Self::create_child`] and call
/// [`ChildBackButtonDispatcher::take_priority`] when they become active.
#[derive(Clone, Default)]
pub struct BackButtonDispatcher {
    state: Rc<DispatcherCell>,
}

impl fmt::Debug for BackButtonDispatcher {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.state.borrow();
        formatter
            .debug_struct("BackButtonDispatcher")
            .field("callback_count", &state.callbacks.len())
            .field("child_count", &state.children.len())
            .finish()
    }
}

impl BackButtonDispatcher {
    pub(crate) fn same_dispatcher(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.state, &other.state)
    }

    /// Adds a callback.  Newer callbacks get first refusal, matching nested
    /// Flutter back-dispatcher priority.
    pub fn add_callback(&self, callback: impl Fn() -> bool + 'static) -> BackCallbackSubscription {
        self.insert_callback(Rc::new(callback), false)
    }

    fn insert_callback(
        &self,
        callback: Rc<dyn Fn() -> bool>,
        is_router: bool,
    ) -> BackCallbackSubscription {
        let id = {
            let mut state = self.state.borrow_mut();
            if state.observes_platform_back && state.platform_observer.is_none() {
                state.platform_observer = Some(add_shared_back_gesture_observer(Rc::new(
                    RootBackObserver {
                        dispatcher: Rc::downgrade(&self.state),
                    },
                )));
            }
            state.next_id = state
                .next_id
                .checked_add(1)
                .expect("back callback identity space exhausted");
            let id = state.next_id;
            state.callbacks.insert(
                id,
                BackCallbackEntry {
                    callback: Rc::downgrade(&callback),
                    is_router,
                },
            );
            id
        };
        BackCallbackSubscription {
            dispatcher: Rc::downgrade(&self.state),
            id,
            _callback: callback,
        }
    }

    /// Flutter `hasCallbacks`: whether a live callback or prioritized child
    /// can handle a notification.
    #[must_use]
    pub fn has_callbacks(&self) -> bool {
        self.state.borrow().has_callbacks()
    }

    /// Flutter `createChildBackButtonDispatcher`: a dispatcher for a nested
    /// router. Back requests reach it through this one once it calls
    /// [`ChildBackButtonDispatcher::take_priority`].
    #[must_use]
    pub fn create_child(&self) -> ChildBackButtonDispatcher {
        let child = Self::default();
        child.state.borrow_mut().parent = Some(Rc::downgrade(&self.state));
        ChildBackButtonDispatcher { dispatcher: child }
    }

    /// Flutter `deferTo`: gives `child` the highest priority among this
    /// dispatcher's children. A dispatcher that is not this one's child is
    /// ignored, so priority never forms a cycle.
    pub fn defer_to(&self, child: &ChildBackButtonDispatcher) {
        if !child.is_child_of(self) {
            return;
        }
        self.prioritize_child(&child.dispatcher);
    }

    fn prioritize_child(&self, child: &Self) {
        let target = Rc::downgrade(&child.state);
        let ancestor = {
            let mut state = self.state.borrow_mut();
            state
                .children
                .retain(|entry| entry.strong_count() > 0 && !entry.ptr_eq(&target));
            state.children.push(target);
            state.parent.as_ref().and_then(Weak::upgrade)
        };
        // Flutter's ChildBackButtonDispatcher.deferTo promotes this branch
        // all the way to the root without clearing its own prioritized child.
        if let Some(state) = ancestor {
            Self { state }.prioritize_child(self);
        }
    }

    /// Flutter `forget`: stops consulting `child` before this dispatcher's
    /// own callbacks.
    pub fn forget(&self, child: &ChildBackButtonDispatcher) {
        forget_child(&self.state, &Rc::downgrade(&child.dispatcher.state));
    }

    /// Flutter `BackButtonDispatcher.takePriority`: this dispatcher's own
    /// callbacks take precedence over every child again.
    pub fn take_priority(&self) {
        self.state.borrow_mut().children.clear();
    }

    /// Flutter `invokeCallback`: offers the request to the children that took
    /// priority, newest first, then to the callbacks, newest first. Returns
    /// whether one handled it.
    pub fn dispatch_back(&self) -> bool {
        let (children, callbacks) = {
            let mut state = self.state.borrow_mut();
            state
                .callbacks
                .retain(|_, entry| entry.callback.strong_count() > 0);
            state.children.retain(|child| child.strong_count() > 0);
            (
                state
                    .children
                    .iter()
                    .rev()
                    .filter_map(Weak::upgrade)
                    .collect::<Vec<_>>(),
                state
                    .callbacks
                    .values()
                    .rev()
                    .filter_map(|entry| entry.callback.upgrade())
                    .collect::<Vec<_>>(),
            )
        };
        // The borrow ends first: callbacks are application code and may
        // register, remove or reprioritize dispatchers.
        children
            .into_iter()
            .any(|child| Self { state: child }.dispatch_back())
            || callbacks.into_iter().any(|callback| callback())
    }
}

fn forget_child(parent: &DispatcherCell, child: &Weak<DispatcherCell>) {
    parent
        .borrow_mut()
        .children
        .retain(|entry| entry.strong_count() > 0 && !entry.ptr_eq(child));
}

/// Flutter's `ChildBackButtonDispatcher`: a nested router's dispatcher. Its
/// parent consults it only after it calls [`Self::take_priority`], and stops
/// once its last callback is removed (Flutter's `removeCallback` forgets a
/// child that has none left).
#[derive(Clone, Debug)]
pub struct ChildBackButtonDispatcher {
    dispatcher: BackButtonDispatcher,
}

impl ChildBackButtonDispatcher {
    /// The dispatcher this child reports to, while it is alive.
    #[must_use]
    pub fn parent(&self) -> Option<BackButtonDispatcher> {
        self.dispatcher
            .state
            .borrow()
            .parent
            .as_ref()
            .and_then(Weak::upgrade)
            .map(|state| BackButtonDispatcher { state })
    }

    fn is_child_of(&self, parent: &BackButtonDispatcher) -> bool {
        self.dispatcher
            .state
            .borrow()
            .parent
            .as_ref()
            .is_some_and(|candidate| candidate.ptr_eq(&Rc::downgrade(&parent.state)))
    }

    /// Flutter `ChildBackButtonDispatcher.takePriority`: the parent defers to
    /// this child, and this child's callbacks take precedence over its own
    /// children.
    pub fn take_priority(&self) {
        if let Some(parent) = self.parent() {
            parent.defer_to(self);
        }
        self.dispatcher.take_priority();
    }

    /// Registers a callback; see [`BackButtonDispatcher::add_callback`].
    pub fn add_callback(&self, callback: impl Fn() -> bool + 'static) -> BackCallbackSubscription {
        self.dispatcher.add_callback(callback)
    }

    /// Creates a grandchild dispatcher.
    #[must_use]
    pub fn create_child(&self) -> ChildBackButtonDispatcher {
        self.dispatcher.create_child()
    }

    /// Dispatches as the parent does when it reaches this child (Flutter
    /// `notifiedByParent`).
    pub fn dispatch_back(&self) -> bool {
        self.dispatcher.dispatch_back()
    }

    /// The underlying dispatcher.
    #[must_use]
    pub fn dispatcher(&self) -> BackButtonDispatcher {
        self.dispatcher.clone()
    }
}

impl From<ChildBackButtonDispatcher> for BackButtonDispatcher {
    fn from(child: ChildBackButtonDispatcher) -> Self {
        child.dispatcher
    }
}

/// Keeps a callback registered with a [`BackButtonDispatcher`].
pub struct BackCallbackSubscription {
    dispatcher: Weak<DispatcherCell>,
    id: u64,
    _callback: Rc<dyn Fn() -> bool>,
}

impl fmt::Debug for BackCallbackSubscription {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BackCallbackSubscription")
            .field("id", &self.id)
            .finish()
    }
}

impl BackDispatcherState {
    fn has_callbacks(&self) -> bool {
        self.callbacks
            .values()
            .any(|entry| entry.callback.strong_count() > 0)
            || self.children.iter().any(|entry| entry.strong_count() > 0)
    }

    /// Whether the app's own callback, here or in a child that took priority,
    /// may use the next Back.
    fn wants_back(&self) -> bool {
        self.callbacks
            .values()
            .any(|entry| !entry.is_router && entry.callback.strong_count() > 0)
            || self
                .children
                .iter()
                .filter_map(Weak::upgrade)
                .any(|child| child.borrow().wants_back())
    }
}

impl Drop for BackCallbackSubscription {
    fn drop(&mut self) {
        let Some(dispatcher) = self.dispatcher.upgrade() else {
            return;
        };
        let (parent, platform_observer) = {
            let mut state = dispatcher.borrow_mut();
            state.callbacks.remove(&self.id);
            if !state.has_callbacks() {
                (
                    state.parent.as_ref().and_then(Weak::upgrade),
                    state.platform_observer.take(),
                )
            } else {
                (None, None)
            }
        };
        drop(platform_observer);
        // Flutter `ChildBackButtonDispatcher.removeCallback`: a child left
        // without callbacks is forgotten by its parent.
        if let Some(parent) = parent {
            forget_child(&parent, &self.dispatcher);
        }
    }
}

/// The root back dispatcher used by an application bootstrap.
///
/// Like Flutter's `RootBackButtonDispatcher`, it listens to the platform
/// back: its first callback registers it as a back gesture observer, so a
/// system back that nothing else handled reaches its callbacks, newest first.
#[derive(Clone)]
pub struct RootBackButtonDispatcher {
    dispatcher: BackButtonDispatcher,
}

impl Default for RootBackButtonDispatcher {
    fn default() -> Self {
        let dispatcher = BackButtonDispatcher::default();
        dispatcher.state.borrow_mut().observes_platform_back = true;
        Self { dispatcher }
    }
}

/// Forwards a system back to a root dispatcher's callbacks. Holds the
/// dispatcher state weakly, so the registration never keeps it alive.
struct RootBackObserver {
    dispatcher: Weak<DispatcherCell>,
}

impl BackGestureObserver for RootBackObserver {
    fn handle_pop_route(&self) -> bool {
        self.dispatcher
            .upgrade()
            .is_some_and(|state| BackButtonDispatcher { state }.dispatch_back())
    }

    fn wants_pop_route(&self) -> bool {
        self.dispatcher
            .upgrade()
            .is_some_and(|state| state.borrow().wants_back())
    }
}

impl fmt::Debug for RootBackButtonDispatcher {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RootBackButtonDispatcher")
            .field("dispatcher", &self.dispatcher)
            .finish()
    }
}

impl RootBackButtonDispatcher {
    /// Creates an empty root dispatcher.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a root-level callback. The first one also registers the
    /// dispatcher with the platform back observers.
    pub fn add_callback(&self, callback: impl Fn() -> bool + 'static) -> BackCallbackSubscription {
        self.dispatcher.add_callback(callback)
    }

    /// Dispatches a native back/pop-route event.
    pub fn dispatch_back(&self) -> bool {
        self.dispatcher.dispatch_back()
    }

    /// Creates a dispatcher for a nested router; see
    /// [`BackButtonDispatcher::create_child`].
    #[must_use]
    pub fn create_child(&self) -> ChildBackButtonDispatcher {
        self.dispatcher.create_child()
    }

    /// Returns the shared dispatcher used by nested routers.
    #[must_use]
    pub fn dispatcher(&self) -> BackButtonDispatcher {
        self.dispatcher.clone()
    }
}

impl From<RootBackButtonDispatcher> for BackButtonDispatcher {
    fn from(root: RootBackButtonDispatcher) -> Self {
        root.dispatcher
    }
}

/// Why a [`NavigationNotification`] was emitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavigationNotificationKind {
    RouteInformationChanged,
    RouteStackChanged,
    DelegateChanged,
    Restored,
    BackHandled,
    BackUnhandled,
    ParseFailed,
}

/// A route event delivered to a router listener or bubbled by a mounted navigator.
#[derive(Clone, Debug, PartialEq)]
pub struct NavigationNotification {
    pub kind: NavigationNotificationKind,
    pub route_information: Option<RouteInformation>,
    pub can_handle_pop: bool,
    pub error: Option<RouterError>,
}

/// A subscription that keeps one navigation listener alive.
pub struct NavigationNotificationSubscription {
    pub(super) _listener: Option<NavigationNotificationListener>,
}

impl fmt::Debug for NavigationNotificationSubscription {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NavigationNotificationSubscription(..)")
    }
}

/// Application callback for router notifications.
pub type NavigationNotificationListener = Rc<dyn Fn(NavigationNotification)>;

/// A validated collection of router integration objects.
pub struct RouterConfig<T> {
    route_information_provider: Option<Rc<dyn RouteInformationProvider>>,
    route_information_parser: Option<Rc<dyn RouteInformationParser<T>>>,
    router_delegate: Rc<dyn RouterDelegate<T>>,
    back_button_dispatcher: Option<BackButtonDispatcher>,
}

impl<T> Clone for RouterConfig<T> {
    fn clone(&self) -> Self {
        Self {
            route_information_provider: self.route_information_provider.clone(),
            route_information_parser: self.route_information_parser.clone(),
            router_delegate: self.router_delegate.clone(),
            back_button_dispatcher: self.back_button_dispatcher.clone(),
        }
    }
}

impl<T> fmt::Debug for RouterConfig<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RouterConfig")
            .field("has_provider", &self.route_information_provider.is_some())
            .field("has_parser", &self.route_information_parser.is_some())
            .field(
                "has_back_dispatcher",
                &self.back_button_dispatcher.is_some(),
            )
            .finish()
    }
}

impl<T: 'static> RouterConfig<T> {
    /// Creates a delegate-only router configuration.
    #[must_use]
    pub fn new(delegate: impl RouterDelegate<T>) -> Self {
        Self {
            route_information_provider: None,
            route_information_parser: None,
            router_delegate: Rc::new(delegate),
            back_button_dispatcher: None,
        }
    }

    /// Creates a configuration with the provider/parser pair required for
    /// platform deep links and route reporting.
    pub fn with_provider_parser(
        delegate: impl RouterDelegate<T>,
        provider: impl RouteInformationProvider,
        parser: impl RouteInformationParser<T>,
    ) -> Self {
        Self {
            route_information_provider: Some(Rc::new(provider)),
            route_information_parser: Some(Rc::new(parser)),
            router_delegate: Rc::new(delegate),
            back_button_dispatcher: None,
        }
    }

    /// Fallible constructor for callers holding trait objects.
    pub fn try_from_parts(
        delegate: Rc<dyn RouterDelegate<T>>,
        provider: Option<Rc<dyn RouteInformationProvider>>,
        parser: Option<Rc<dyn RouteInformationParser<T>>>,
    ) -> Result<Self, RouterError> {
        if provider.is_some() != parser.is_some() {
            return Err(RouterError::InvalidConfiguration(
                "route information provider and parser must be supplied together".into(),
            ));
        }
        Ok(Self {
            route_information_provider: provider,
            route_information_parser: parser,
            router_delegate: delegate,
            back_button_dispatcher: None,
        })
    }

    /// Flutter `Router.backButtonDispatcher`: the dispatcher this router's
    /// delegate listens to. The application root passes a
    /// [`RootBackButtonDispatcher`]; a nested router passes a
    /// [`ChildBackButtonDispatcher`] from its parent's dispatcher and calls
    /// [`ChildBackButtonDispatcher::take_priority`] to receive back requests
    /// before the parent's delegate.
    #[must_use]
    pub fn with_back_button_dispatcher(
        mut self,
        dispatcher: impl Into<BackButtonDispatcher>,
    ) -> Self {
        self.back_button_dispatcher = Some(dispatcher.into());
        self
    }

    #[must_use]
    pub fn route_information_provider(&self) -> Option<Rc<dyn RouteInformationProvider>> {
        self.route_information_provider.clone()
    }

    #[must_use]
    pub fn route_information_parser(&self) -> Option<Rc<dyn RouteInformationParser<T>>> {
        self.route_information_parser.clone()
    }

    #[must_use]
    pub fn router_delegate(&self) -> Rc<dyn RouterDelegate<T>> {
        self.router_delegate.clone()
    }

    #[must_use]
    pub fn back_button_dispatcher(&self) -> Option<BackButtonDispatcher> {
        self.back_button_dispatcher.clone()
    }
}

#[derive(Clone)]
struct RouterRestoration {
    scope: RestorationScope,
    key: RestorationKey,
}

/// A declarative router descriptor that owns its retained subscriptions after
/// conversion to a [`Widget`].
pub struct Router<T> {
    config: RouterConfig<T>,
    from_explicit_config: bool,
    restoration: Option<RouterRestoration>,
    restoration_id: Option<RestorationKey>,
    listeners: NavigationNotificationListeners,
}

impl<T> Clone for Router<T> {
    fn clone(&self) -> Self {
        Self {
            config: self.config.clone(),
            from_explicit_config: self.from_explicit_config,
            restoration: self.restoration.clone(),
            restoration_id: self.restoration_id.clone(),
            listeners: self.listeners.clone(),
        }
    }
}

impl<T> fmt::Debug for Router<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Router")
            .field("config", &self.config)
            .field(
                "restorable",
                &(self.restoration.is_some() || self.restoration_id.is_some()),
            )
            .finish()
    }
}

impl<T: 'static> Router<T> {
    /// Creates a delegate-only router.
    #[must_use]
    pub fn new(delegate: impl RouterDelegate<T>) -> Self {
        Self::from_parts(RouterConfig::new(delegate), false)
    }

    /// Creates a router with platform route information and parsing.
    #[must_use]
    pub fn with_provider_parser(
        delegate: impl RouterDelegate<T>,
        provider: impl RouteInformationProvider,
        parser: impl RouteInformationParser<T>,
    ) -> Self {
        Self::from_parts(
            RouterConfig::with_provider_parser(delegate, provider, parser),
            false,
        )
    }

    /// Supplies a parser without installing a platform provider.
    ///
    /// A delegate can manage its own routes while the parser serializes its
    /// configuration for restoration. No platform startup path is invented.
    #[must_use]
    pub fn with_route_information_parser(
        delegate: impl RouterDelegate<T>,
        parser: impl RouteInformationParser<T>,
    ) -> Self {
        let mut config = RouterConfig::new(delegate);
        config.route_information_parser = Some(Rc::new(parser));
        Self::from_parts(config, false)
    }

    /// Uses the default platform route, `/`, with a parser. Hosts with a
    /// different initial location can pass an explicit provider instead.
    #[must_use]
    pub fn with_default_route_information_provider(
        delegate: impl RouterDelegate<T>,
        parser: impl RouteInformationParser<T>,
    ) -> Self {
        Self::with_provider_parser(delegate, MemoryRouteInformationProvider::root(), parser)
    }

    /// Creates a router from a validated configuration.
    #[must_use]
    pub fn from_config(config: RouterConfig<T>) -> Self {
        Self::from_parts(config, true)
    }

    pub(super) fn from_parts(config: RouterConfig<T>, from_explicit_config: bool) -> Self {
        Self {
            config,
            from_explicit_config,
            restoration: None,
            restoration_id: None,
            listeners: Rc::new(RefCell::new(Vec::new())),
        }
    }

    /// Enables route-information restoration at a stable scope/key.
    #[must_use]
    pub fn restoration_scope(mut self, scope: RestorationScope, key: RestorationKey) -> Self {
        self.restoration = Some(RouterRestoration { scope, key });
        self.restoration_id = None;
        self
    }

    /// Claims a child bucket in the mounted restoration scope. Rebinding the
    /// ambient scope applies its saved route through the restoration hook
    /// without replacing this router's delegate or its mounted subtree.
    #[must_use]
    pub fn restoration_id(mut self, id: RestorationKey) -> Self {
        self.restoration = None;
        self.restoration_id = Some(id);
        self
    }

    /// Subscribes to route, delegate, parse, and back notifications.
    pub fn on_navigation_notification(
        &self,
        listener: impl Fn(NavigationNotification) + 'static,
    ) -> NavigationNotificationSubscription {
        let listener: NavigationNotificationListener = Rc::new(listener);
        self.listeners.borrow_mut().push(Rc::downgrade(&listener));
        NavigationNotificationSubscription {
            _listener: Some(listener),
        }
    }

    /// Returns the nearest router when its route type is `T`.
    ///
    /// The lookup stops at the nearest router, even if its route type is
    /// different from `T`.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<Rc<Self>> {
        context
            .depend_on_shared::<RouterScope>()?
            .descriptor
            .clone()
            .downcast()
            .ok()
    }

    /// Returns the nearest router of the requested route type.
    ///
    /// # Panics
    /// Panics with a [`FlutterError`] if the context is not below a router
    /// of this route type.
    #[track_caller]
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> Rc<Self> {
        Self::maybe_of(context).unwrap_or_else(|| {
            std::panic::panic_any(FlutterError::new(
                "Router operation requested with a context that does not include a Router of the requested route type.\nUse a descendant BuildContext from that Router's subtree.",
            ))
        })
    }

    /// Captures the nearest router's history handle for event callbacks.
    #[must_use]
    pub fn maybe_history_of(context: &BuildContext<'_>) -> Option<RouterHistory> {
        Some(context.find_shared::<RouterScope>()?.history.clone())
    }

    /// Captures the nearest router's history handle.
    ///
    /// # Panics
    /// Panics if the context has no router ancestor.
    #[track_caller]
    #[must_use]
    pub fn history_of(context: &BuildContext<'_>) -> RouterHistory {
        Self::maybe_history_of(context).unwrap_or_else(|| {
            std::panic::panic_any(FlutterError::new(
                "Router history requested with a context that does not include a Router.",
            ))
        })
    }

    /// Forces a history push even if the URI does not change.
    pub fn navigate<R>(context: &BuildContext<'_>, action: impl FnOnce() -> R) -> R {
        Self::history_of(context).navigate(action)
    }

    /// Updates the current history entry without pushing a new one.
    pub fn neglect<R>(context: &BuildContext<'_>, action: impl FnOnce() -> R) -> R {
        Self::history_of(context).neglect(action)
    }

    /// Returns this router's configuration without replacing its components.
    #[must_use]
    pub fn config(&self) -> &RouterConfig<T> {
        &self.config
    }

    /// Returns the configured route provider, if one is installed.
    #[must_use]
    pub fn route_information_provider(&self) -> Option<Rc<dyn RouteInformationProvider>> {
        self.config.route_information_provider()
    }

    /// Dispatches a back event through the configured root dispatcher.
    #[must_use]
    pub fn dispatch_back(&self) -> bool {
        self.config
            .back_button_dispatcher()
            .is_some_and(|dispatcher| dispatcher.dispatch_back())
    }

    /// The app supplies a default dispatcher for the delegate constructor,
    /// but an explicit RouterConfig owns that choice itself.
    pub(crate) fn into_app_widget(mut self) -> Widget {
        if !self.from_explicit_config && self.config.back_button_dispatcher.is_none() {
            self.config.back_button_dispatcher = Some(RootBackButtonDispatcher::new().into());
        }
        self.into_widget()
    }

    /// Builds a retained router widget.
    #[must_use]
    pub fn into_widget(self) -> Widget {
        let runtime = RouterRuntime::new(self);
        Widget::mount_scoped_builder(
            |_| RouterReportMount(RefCell::new(Weak::<RefCell<RouterRuntime<T>>>::new())),
            move |mount, context| {
                mount.bind(&runtime);
                RouterRuntime::sync_ambient_restoration(&runtime, context);
                RouterRuntime::content_widget(&runtime)
            },
        )
    }

    /// Alias for [`Self::into_widget`] useful in an application root builder.
    #[must_use]
    pub fn widget(self) -> Widget {
        self.into_widget()
    }
}

impl<T: 'static> From<Router<T>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Router<T>) -> Self {
        value.into_widget()
    }
}

/// A mounted router's history controls, safe to keep in UI event handlers.
#[derive(Clone)]
pub struct RouterHistory {
    set_mode: Rc<dyn Fn(RouteInformationReportingType)>,
}

impl RouterHistory {
    /// Routes resulting from this callback push an entry, including runs
    /// where only state changes or the route information stays identical.
    pub fn navigate<R>(&self, action: impl FnOnce() -> R) -> R {
        (self.set_mode)(RouteInformationReportingType::Navigate);
        action()
    }

    /// Routes resulting from this callback replace the current history
    /// entry, including runs that change the location.
    pub fn neglect<R>(&self, action: impl FnOnce() -> R) -> R {
        (self.set_mode)(RouteInformationReportingType::Neglect);
        action()
    }
}

struct RouterReportMount<T: 'static>(RefCell<Weak<RefCell<RouterRuntime<T>>>>);

impl<T: 'static> crate::tree::RetainedState for RouterReportMount<T> {
    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}
}

impl<T: 'static> RouterReportMount<T> {
    fn bind(&self, runtime: &Rc<RefCell<RouterRuntime<T>>>) {
        let target = Rc::downgrade(runtime);
        if self.0.borrow().ptr_eq(&target) {
            return;
        }
        let old = self.0.replace(target);
        if let Some(old) = old.upgrade() {
            old.borrow_mut().release_report_mount();
        }
        runtime.borrow_mut().report_mounts += 1;
        RouterRuntime::schedule_route_report(runtime);
    }
}

impl<T: 'static> Drop for RouterReportMount<T> {
    fn drop(&mut self) {
        if let Some(runtime) = self.0.get_mut().upgrade() {
            runtime.borrow_mut().release_report_mount();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RouteApplyKind {
    Initial,
    Restored,
    New,
}

struct RouteAttempt {
    information: RouteInformation,
    kind: RouteApplyKind,
    transaction: u64,
    operation: u64,
    generation: u64,
    deferred: bool,
}

#[derive(Default)]
struct ContextualRouteParse {
    revision: Rc<Cell<u64>>,
    pending: Option<(RouteInformation, RouteApplyKind)>,
}

struct AmbientRouterRestoration {
    id: RestorationKey,
    initialized: bool,
    parent: Option<RestorationScope>,
}

struct RouterRuntime<T: 'static> {
    provider: Option<Rc<dyn RouteInformationProvider>>,
    parser: Option<Rc<dyn RouteInformationParser<T>>>,
    delegate: Rc<dyn RouterDelegate<T>>,
    scope: Rc<RouterScope>,
    restoration: Option<RouterRestoration>,
    ambient_restoration: Option<AmbientRouterRestoration>,
    listeners: NavigationNotificationListeners,
    current: Option<RouteInformation>,
    revision: Rc<Cell<u64>>,
    /// Committed-transaction counter.  An operation snapshots it before
    /// invoking application code and may commit only while it is unchanged:
    /// a newer commit preempts older operations.  Failed operations never
    /// bump it, so they preempt nothing.
    transaction: u64,
    /// A new request or back dispatch invalidates deferred continuations,
    /// even if it has not yet committed a new route.
    generation: u64,
    pending_work: Option<(u64, RouteWorkLease)>,
    contextual_parse: Option<ContextualRouteParse>,
    report_mounts: usize,
    report_epoch: u64,
    report_queued: bool,
    report_intent: RouteInformationReportingType,
    /// Allocates operation numbers, one per route application, at that
    /// application's entry.  Numbers are never compared for commit rights
    /// (only `transaction` grants those); they attribute delegate reactions
    /// to the application whose window observed them.
    next_operation: u64,
    /// Operation currently invoking application code, if any.  Set for the
    /// whole application body (parse, delegate hooks, commit, observers) and
    /// restored on exit, so nested applications save and restore the outer
    /// mark.  A set mark tells `delegate_changed` that its reaction belongs
    /// to an open window and must be staged — never stealth-committed.
    open_operation: Option<u64>,
    /// Delegate reaction observed while an application is open, tagged by
    /// that application.  The owning application commits or adopts it when
    /// its window closes; foreign tags are left for their owner.
    pending_delegate: Option<(u64, RouteInformation)>,
    subscriptions: Vec<SubscriptionKeepAlive>,
    /// Without a provider there is no parser for a link either.
    _linked: Option<Rc<LinkedRouter>>,
    /// A link from before this router names its first route, which then goes
    /// before the saved one.
    opened_by_link: bool,
}

/// Restores the previously open operation when an application ends.  The
/// guard owns no borrow, so dropping it during unwinding through an
/// application-code panic only re-marks — it never touches live state.
struct OpenOperationGuard<T: 'static> {
    runtime: Weak<RefCell<RouterRuntime<T>>>,
    previous: Option<u64>,
}

impl<T: 'static> Drop for OpenOperationGuard<T> {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.upgrade() {
            runtime.borrow_mut().open_operation = self.previous;
        }
    }
}

enum SubscriptionKeepAlive {
    Provider(RouteInformationSubscription),
    Delegate(RouterDelegateSubscription),
    Back(BackCallbackSubscription),
}

impl SubscriptionKeepAlive {
    fn touch(&self) {
        match self {
            Self::Provider(subscription) => {
                let _ = subscription;
            }
            Self::Delegate(subscription) => {
                let _ = subscription;
            }
            Self::Back(subscription) => {
                let _ = subscription;
            }
        }
    }
}

impl<T: 'static> RouterRuntime<T> {
    fn new(router: Router<T>) -> Rc<RefCell<Self>> {
        let descriptor = Rc::new(router);
        let config = descriptor.config.clone();
        let contextual_parse = config
            .route_information_parser
            .as_ref()
            .filter(|parser| parser.uses_build_context())
            .map(|_| ContextualRouteParse::default());
        let runtime = Rc::new_cyclic(|weak: &Weak<RefCell<Self>>| {
            let history = RouterHistory {
                set_mode: Rc::new({
                    let weak = weak.clone();
                    move |mode| {
                        if let Some(runtime) = weak.upgrade() {
                            Self::set_report_intent(&runtime, mode);
                        }
                    }
                }),
            };
            RefCell::new(Self {
                provider: config.route_information_provider,
                parser: config.route_information_parser,
                delegate: config.router_delegate,
                scope: Rc::new(RouterScope {
                    descriptor: descriptor.clone(),
                    back_dispatcher: config.back_button_dispatcher,
                    history,
                }),
                restoration: descriptor.restoration.clone(),
                ambient_restoration: descriptor.restoration_id.clone().map(|id| {
                    AmbientRouterRestoration {
                        id,
                        initialized: false,
                        parent: None,
                    }
                }),
                listeners: descriptor.listeners.clone(),
                current: None,
                revision: Rc::new(Cell::new(0)),
                transaction: 0,
                generation: 0,
                pending_work: None,
                contextual_parse,
                report_mounts: 0,
                report_epoch: 0,
                report_queued: false,
                report_intent: RouteInformationReportingType::None,
                next_operation: 0,
                open_operation: None,
                pending_delegate: None,
                subscriptions: Vec::new(),
                _linked: None,
                opened_by_link: false,
            })
        });

        let weak_runtime = Rc::downgrade(&runtime);
        // Release the borrow before `subscribe`: the provider is application
        // code and may report its current route synchronously.
        let provider = runtime.borrow().provider.clone();
        // Before it reads the first route, which a link may name.
        let linked = provider.clone().map(LinkedRouter::register);
        let provider_subscription = provider.map(|provider| {
            let weak_runtime = weak_runtime.clone();
            provider.subscribe(Rc::new(move |information| {
                if let Some(runtime) = weak_runtime.upgrade() {
                    Self::receive_route_information(&runtime, information, RouteApplyKind::New);
                }
            }))
        });

        let weak_runtime = Rc::downgrade(&runtime);
        let delegate_subscription = {
            let delegate = runtime.borrow().delegate.clone();
            delegate.subscribe(Rc::new(move || {
                if let Some(runtime) = weak_runtime.upgrade() {
                    Self::delegate_changed(&runtime);
                }
            }))
        };

        let weak_runtime = Rc::downgrade(&runtime);
        let back_subscription = runtime
            .borrow()
            .scope
            .back_dispatcher
            .as_ref()
            .map(|dispatcher| {
                let handle_back = move || {
                    weak_runtime
                        .upgrade()
                        .is_some_and(|runtime| Self::handle_back(&runtime))
                };
                dispatcher.insert_callback(Rc::new(handle_back), true)
            });

        {
            let mut state = runtime.borrow_mut();
            if let Some((router, opened_by_link)) = linked {
                state._linked = Some(router);
                state.opened_by_link = opened_by_link;
            }
            if let Some(subscription) = provider_subscription {
                state
                    .subscriptions
                    .push(SubscriptionKeepAlive::Provider(subscription));
            }
            state
                .subscriptions
                .push(SubscriptionKeepAlive::Delegate(delegate_subscription));
            if let Some(subscription) = back_subscription {
                state
                    .subscriptions
                    .push(SubscriptionKeepAlive::Back(subscription));
            }
        }
        if runtime.borrow().ambient_restoration.is_none() {
            Self::initialize(&runtime);
        }
        runtime
    }

    fn sync_ambient_restoration(runtime: &Rc<RefCell<Self>>, context: &BuildContext<'_>) {
        if runtime.borrow().ambient_restoration.is_none() {
            return;
        }
        let parent = crate::current_restoration_scope(context);
        let (first, retired) = {
            let mut state = runtime.borrow_mut();
            let ambient = state.ambient_restoration.as_mut().unwrap();
            if ambient.initialized && ambient.parent == parent {
                return;
            }
            let first = !ambient.initialized;
            ambient.initialized = true;
            let restoration = parent.as_ref().map(|parent| RouterRestoration {
                scope: parent.child_unchecked(ambient.id.clone()),
                key: RestorationKey::new("route").expect("valid router state key"),
            });
            ambient.parent = parent;
            state.restoration = restoration;
            state.generation = state.generation.wrapping_add(1);
            let retired = state.cancel_pending_work();
            if let Some(context) = &mut state.contextual_parse {
                context.pending = None;
            }
            (first, retired)
        };
        drop(retired);
        let revision = runtime.borrow().revision.clone();
        revision.set(revision.get().checked_add(1).expect("revision exhausted"));
        if first || runtime.borrow().restoration.is_some() {
            Self::initialize(runtime);
        }
    }

    fn release_report_mount(&mut self) {
        self.report_mounts -= 1;
        if self.report_mounts == 0 {
            self.report_epoch = self.report_epoch.wrapping_add(1);
            self.report_queued = false;
            self.report_intent = RouteInformationReportingType::None;
        }
    }

    fn set_report_intent(runtime: &Rc<RefCell<Self>>, intent: RouteInformationReportingType) {
        let previous = {
            let mut state = runtime.borrow_mut();
            if state.report_mounts == 0 {
                return;
            }
            std::mem::replace(&mut state.report_intent, intent)
        };
        #[cfg(debug_assertions)]
        if previous != intent && previous != RouteInformationReportingType::None {
            FlutterError::report_error(&FlutterErrorDetails::new(
                "Both Router.navigate and Router.neglect were called in the same frame. Use only one history mode per frame.",
            ));
        }
        #[cfg(not(debug_assertions))]
        let _ = previous;
        Self::schedule_route_report(runtime);
        schedule_frame();
    }

    fn schedule_route_report(runtime: &Rc<RefCell<Self>>) {
        let epoch = {
            let mut state = runtime.borrow_mut();
            if state.report_mounts == 0 || state.provider.is_none() || state.report_queued {
                return;
            }
            state.report_queued = true;
            state.report_epoch
        };
        let runtime = Rc::downgrade(runtime);
        add_post_frame_callback(move |_| {
            if let Some(runtime) = runtime.upgrade() {
                Self::report_route_information(&runtime, epoch);
            }
        });
    }

    fn report_route_information(runtime: &Rc<RefCell<Self>>, epoch: u64) {
        let (delegate, parser, provider, intent, revision) = {
            let mut state = runtime.borrow_mut();
            if state.report_epoch != epoch || state.report_mounts == 0 {
                return;
            }
            state.report_queued = false;
            (
                state.delegate.clone(),
                state.parser.clone(),
                state.provider.clone(),
                std::mem::take(&mut state.report_intent),
                state.revision.get(),
            )
        };
        if let (Some(parser), Some(provider), Some(config)) =
            (parser, provider, delegate.current_configuration())
            && let Ok(info) = parser.restore_route_information(&config)
        {
            // Configuration and restoration are application calls. A newer
            // route or mount may have taken over while restoring this one.
            let current = {
                let state = runtime.borrow();
                state.revision.get() == revision && state.report_epoch == epoch
            };
            if current {
                let _ = provider.router_reports_new_route_information(info, intent);
            }
        }
    }

    fn initialize(runtime: &Rc<RefCell<Self>>) {
        let (restoration, opened_by_link) = {
            let mut state = runtime.borrow_mut();
            let opened_by_link = std::mem::take(&mut state.opened_by_link);
            (state.restoration.clone(), opened_by_link)
        };

        if !opened_by_link
            && let Some(restoration) = restoration
            && let Some(value) = restoration.scope.get_json(&restoration.key)
        {
            match RouteInformation::from_json(&value) {
                Ok(information) => {
                    if Self::start_route(runtime, information, RouteApplyKind::Restored).is_ok() {
                        return;
                    }
                }
                // A malformed persisted value is reported rather than
                // silently skipped, then falls through to the provider
                // fallback below: partial restoration, not all-or-nothing.
                Err(error) => {
                    Self::notify(
                        runtime,
                        NavigationNotification {
                            kind: NavigationNotificationKind::ParseFailed,
                            route_information: None,
                            can_handle_pop: false,
                            error: Some(error),
                        },
                    );
                }
            }
        }

        Self::initialize_from_provider(runtime);
    }

    fn initialize_from_provider(runtime: &Rc<RefCell<Self>>) {
        let (provider, parser, installed) = {
            let state = runtime.borrow();
            // Restoration and subscription callbacks may already have
            // installed or requested a route.
            (
                state.provider.clone(),
                state.parser.clone(),
                state.current.is_some() || state.pending_work.is_some() || state.has_queued_parse(),
            )
        };
        if !installed && let (Some(provider), Some(_parser)) = (provider, parser) {
            let information = provider.value();
            // Provider code can publish reentrantly during this read.
            let res = {
                let state = runtime.borrow();
                state.current.is_some() || state.pending_work.is_some() || state.has_queued_parse()
            };
            if res {
                return;
            }
            if Self::start_route(runtime, information, RouteApplyKind::Initial).is_ok() {
                return;
            }
        }

        let revision = runtime.borrow().revision.clone();
        revision.set(revision.get().checked_add(1).expect("revision exhausted"));
    }

    fn receive_route_information(
        runtime: &Rc<RefCell<Self>>,
        information: RouteInformation,
        kind: RouteApplyKind,
    ) {
        // Before an ambient scope mounts, its saved value must have
        // precedence over a provider that publishes during subscription.
        // Without a saved value, startup reads the provider's latest value.
        if runtime
            .borrow()
            .ambient_restoration
            .as_ref()
            .is_some_and(|scope| !scope.initialized)
        {
            return;
        }
        // Every failure inside `apply_route` already notified exactly once;
        // adding another notification here would double-report.
        let _ = Self::start_route(runtime, information, kind);
    }

    fn has_queued_parse(&self) -> bool {
        self.contextual_parse
            .as_ref()
            .is_some_and(|parse| parse.pending.is_some())
    }

    fn start_route(
        runtime: &Rc<RefCell<Self>>,
        information: RouteInformation,
        kind: RouteApplyKind,
    ) -> Result<(), RouterError> {
        if runtime.borrow().contextual_parse.is_none() {
            return Self::apply_route(runtime, information, kind, None);
        }
        let (revision, retired) = {
            let mut state = runtime.borrow_mut();
            state.generation = state.generation.wrapping_add(1);
            let retired = state.cancel_pending_work();
            let parse = state.contextual_parse.as_mut().unwrap();
            parse.pending = Some((information, kind));
            (parse.revision.clone(), retired)
        };
        drop(retired);
        revision.set(revision.get().checked_add(1).expect("revision exhausted"));
        Ok(())
    }

    fn drive_contextual_parse(runtime: &Rc<RefCell<Self>>, context: &BuildContext<'_>) {
        let (pending, current, provider) = {
            let mut state = runtime.borrow_mut();
            (
                state.contextual_parse.as_mut().unwrap().pending.take(),
                state.current.clone(),
                state.provider.clone(),
            )
        };
        let Some((information, kind)) = pending.or_else(|| {
            current
                .or_else(|| provider.map(|provider| provider.value()))
                .map(|value| (value, RouteApplyKind::New))
        }) else {
            return;
        };
        if Self::apply_route(runtime, information, kind, Some(context)).is_err()
            && kind == RouteApplyKind::Restored
        {
            Self::initialize_from_provider(runtime);
        }
    }

    /// Applies one route attempt with exactly-once failure reporting.
    ///
    /// Every failed attempt notifies from inside this function, so
    /// [`Self::receive_route_information`] never adds another notification:
    ///
    /// | Failure source           | Typed result                  | Notification (one per attempt)              |
    /// |--------------------------|-------------------------------|-----------------------------------------------|
    /// | Missing parser           | `Err(InvalidConfiguration)`   | none: unreachable — [`RouterConfig::try_from_parts`] rejects an unpaired provider/parser at construction |
    /// | Parser rejection         | `Err(Parse(..))`              | `ParseFailed` with the route information      |
    /// | Delegate rejection       | `Err(Delegate(..))`           | `ParseFailed` with the route information; the router commits nothing |
    /// | Malformed persisted data | `Err(Restoration(..))`        | `ParseFailed` with no route information; the provider fallback is a separate attempt |
    /// | Superseded transaction   | `Ok(())` with no commit       | none: not a failure — the winning transaction's commit notification is the single record |
    ///
    /// A rejection notifies without committing: no success notification
    /// follows a failed attempt, and the accepted route, delegate
    /// configuration, and persisted scope all survive until a later attempt
    /// commits.  Delegate configuration and router state are distinct layers:
    /// the delegate owns its atomicity (`BasicRouterDelegate` preserves the
    /// previously accepted configuration), while current route and persisted
    /// scope commit only through [`Self::commit_route`].
    ///
    /// A delegate reaction observed while this application is open is
    /// reported immediately but staged for it: a matching reaction lets the
    /// application complete normally, a divergent one is adopted silently
    /// (its reaction already reported it), and reactions of failed or
    /// preempted attempts are discarded.  This keeps one commit per route
    /// without letting an ordinary notification suppress its completion.
    fn apply_route(
        runtime: &Rc<RefCell<Self>>,
        information: RouteInformation,
        kind: RouteApplyKind,
        context: Option<&BuildContext<'_>>,
    ) -> Result<(), RouterError> {
        let (attempt, parser, previous_work, _open) = {
            let mut state = runtime.borrow_mut();
            let operation = state.next_operation;
            state.next_operation = state
                .next_operation
                .checked_add(1)
                .expect("router operation identity space exhausted");
            state.generation = state.generation.wrapping_add(1);
            let previous = state.open_operation.replace(operation);
            (
                RouteAttempt {
                    information,
                    kind,
                    transaction: state.transaction,
                    operation,
                    generation: state.generation,
                    deferred: false,
                },
                state.parser.clone(),
                state.cancel_pending_work(),
                OpenOperationGuard {
                    runtime: Rc::downgrade(runtime),
                    previous,
                },
            )
        };
        drop(previous_work);
        let parser = parser.ok_or_else(|| {
            RouterError::InvalidConfiguration("a route provider requires a route parser".into())
        })?;
        let work = match context {
            Some(context) => {
                parser.parse_route_information_with_dependencies(&attempt.information, context)
            }
            None => parser.parse_route_information_work(&attempt.information),
        };
        match work.0 {
            RouteWorkState::Ready(configuration) => {
                Self::route_parsed(runtime, attempt, configuration)
            }
            RouteWorkState::Deferred(work) => {
                Self::defer_route_work(runtime, attempt, work, Self::route_parsed);
                Ok(())
            }
        }
    }

    fn defer_route_work<U: 'static>(
        runtime: &Rc<RefCell<Self>>,
        mut attempt: RouteAttempt,
        work: DeferredRouteWork<U>,
        resume: ResumeRouteWork<T, U>,
    ) {
        let generation = attempt.generation;
        let operation = attempt.operation;
        if runtime.borrow().generation != generation {
            Self::take_pending_delegate(runtime, operation);
            return;
        }
        attempt.deferred = true;
        let weak = Rc::downgrade(runtime);
        let kind = attempt.kind;
        let lease = work(Box::new(move |outcome| {
            let Some(runtime) = weak.upgrade() else {
                return;
            };
            let (_open, previous_work) = {
                let mut state = runtime.borrow_mut();
                if state.generation != generation {
                    return;
                }
                let previous = state.open_operation.replace(attempt.operation);
                (
                    OpenOperationGuard {
                        runtime: Rc::downgrade(&runtime),
                        previous,
                    },
                    state.pending_work.take(),
                )
            };
            drop(previous_work);
            let failed = resume(&runtime, attempt, outcome).is_err();
            drop(_open);
            if failed
                && kind == RouteApplyKind::Restored
                && runtime.borrow().generation == generation
            {
                Self::initialize_from_provider(&runtime);
            }
        }));
        // An already complete future may reenter synchronously and install
        // a second-stage lease. Such a future returns no lease of its own.
        if let Some(lease) = lease {
            let retired = {
                let mut state = runtime.borrow_mut();
                if state.generation == generation {
                    state.pending_work.replace((operation, lease))
                } else {
                    Some((operation, lease))
                }
            };
            drop(retired);
        }
    }

    fn route_parsed(
        runtime: &Rc<RefCell<Self>>,
        attempt: RouteAttempt,
        configuration: Result<T, RouterError>,
    ) -> Result<(), RouterError> {
        if Self::has_superseded_work(runtime, &attempt) {
            return Ok(());
        }
        let configuration = match configuration {
            Ok(configuration) => configuration,
            Err(error) => return Self::route_failed(runtime, attempt, error),
        };
        if Self::accept_staged_route(runtime, &attempt) {
            return Ok(());
        }
        let delegate = runtime.borrow().delegate.clone();
        let work = match attempt.kind {
            RouteApplyKind::Initial => delegate.set_initial_route_path_work(configuration),
            RouteApplyKind::Restored => delegate.set_restored_route_path_work(configuration),
            RouteApplyKind::New => delegate.set_new_route_path_work(configuration),
        };
        match work.0 {
            RouteWorkState::Ready(outcome) => Self::route_applied(runtime, attempt, outcome),
            RouteWorkState::Deferred(work) => {
                Self::defer_route_work(runtime, attempt, work, Self::route_applied);
                Ok(())
            }
        }
    }

    fn route_applied(
        runtime: &Rc<RefCell<Self>>,
        attempt: RouteAttempt,
        outcome: Result<(), RouterError>,
    ) -> Result<(), RouterError> {
        if Self::has_superseded_work(runtime, &attempt) {
            return Ok(());
        }
        if let Err(error) = outcome {
            return Self::route_failed(runtime, attempt, error);
        }
        if Self::accept_staged_route(runtime, &attempt) {
            return Ok(());
        }
        Self::commit_route(
            runtime,
            attempt.information,
            if attempt.kind == RouteApplyKind::Restored {
                NavigationNotificationKind::Restored
            } else {
                NavigationNotificationKind::RouteInformationChanged
            },
            None,
            attempt.transaction,
        );
        Ok(())
    }

    fn has_superseded_work(runtime: &Rc<RefCell<Self>>, attempt: &RouteAttempt) -> bool {
        let stale = {
            let state = runtime.borrow();
            state.generation != attempt.generation
                && (attempt.deferred || state.pending_work.is_some() || state.has_queued_parse())
        };
        if stale {
            Self::take_pending_delegate(runtime, attempt.operation);
        }
        stale
    }

    fn cancel_pending_work(&mut self) -> Option<RouteWorkLease> {
        let (operation, lease) = self.pending_work.take()?;
        if self
            .pending_delegate
            .as_ref()
            .is_some_and(|(owner, _)| *owner == operation)
        {
            self.pending_delegate = None;
        }
        Some(lease)
    }

    fn accept_staged_route(runtime: &Rc<RefCell<Self>>, attempt: &RouteAttempt) -> bool {
        if let Some(adopted) = Self::reconcile_staged_reaction(
            runtime,
            &attempt.information,
            attempt.transaction,
            attempt.operation,
        ) {
            Self::adopt_route(runtime, adopted, attempt.transaction);
            true
        } else {
            Self::is_superseded(runtime, attempt.transaction)
        }
    }

    fn route_failed(
        runtime: &Rc<RefCell<Self>>,
        attempt: RouteAttempt,
        error: RouterError,
    ) -> Result<(), RouterError> {
        Self::take_pending_delegate(runtime, attempt.operation);
        Self::notify(
            runtime,
            NavigationNotification {
                kind: NavigationNotificationKind::ParseFailed,
                route_information: Some(attempt.information),
                can_handle_pop: false,
                error: Some(error.clone()),
            },
        );
        Err(error)
    }

    /// Reconciles a delegate reaction staged while this application was open.
    /// Returns the staged route when it diverges from the application's own
    /// (the caller adopts it); a matching reaction — or none — means the
    /// application proceeds.  A superseded application adopts nothing.
    fn reconcile_staged_reaction(
        runtime: &Rc<RefCell<Self>>,
        information: &RouteInformation,
        transaction: u64,
        operation: u64,
    ) -> Option<RouteInformation> {
        let staged = Self::take_pending_delegate(runtime, operation)?;
        if Self::is_superseded(runtime, transaction) || staged == *information {
            return None;
        }
        Some(staged)
    }

    /// Takes this operation's staged delegate reaction, if any.  Foreign tags
    /// belong to a live owner and are left alone.
    fn take_pending_delegate(
        runtime: &Rc<RefCell<Self>>,
        operation: u64,
    ) -> Option<RouteInformation> {
        let mut state = runtime.borrow_mut();
        match state.pending_delegate {
            Some((tag, _)) if tag == operation => state
                .pending_delegate
                .take()
                .map(|(_, information)| information),
            _ => None,
        }
    }

    /// Commits a staged divergent reaction without notifying: its reaction
    /// already reported it through `delegate_changed`, so notifying again
    /// would double-report.  Current route, persisted scope, and both
    /// counters still follow the accepted change exactly like a commit.
    fn adopt_route(runtime: &Rc<RefCell<Self>>, information: RouteInformation, transaction: u64) {
        let (restoration, revision) = {
            let mut state = runtime.borrow_mut();
            if state.transaction != transaction {
                return;
            }
            state.transaction = state.transaction.wrapping_add(1);
            state.current = Some(information.clone());
            (state.restoration.clone(), state.revision.clone())
        };
        if let Some(restoration) = restoration {
            restoration
                .scope
                .set_json(&restoration.key, information.to_json());
        }
        revision.set(revision.get().checked_add(1).expect("revision exhausted"));
        Self::schedule_route_report(runtime);
    }

    /// Reports whether a newer transaction committed since `transaction` was
    /// snapshotted, revoking the snapshotting operation's right to commit.
    fn is_superseded(runtime: &Rc<RefCell<Self>>, transaction: u64) -> bool {
        runtime.borrow().transaction != transaction
    }

    fn commit_route(
        runtime: &Rc<RefCell<Self>>,
        information: RouteInformation,
        kind: NavigationNotificationKind,
        error: Option<RouterError>,
        transaction: u64,
    ) {
        let (restoration, delegate, revision) = {
            let state = runtime.borrow();
            (
                state.restoration.clone(),
                state.delegate.clone(),
                state.revision.clone(),
            )
        };
        // A delegate query is application code and may reenter the router,
        // so it runs outside the borrow and the commit right is rechecked.
        let can_handle_pop = delegate.current_configuration().is_some();
        {
            let mut state = runtime.borrow_mut();
            if state.transaction != transaction {
                return;
            }
            state.transaction = state.transaction.wrapping_add(1);
            state.current = Some(information.clone());
        }
        if let Some(restoration) = restoration {
            restoration
                .scope
                .set_json(&restoration.key, information.to_json());
        }
        revision.set(revision.get().checked_add(1).expect("revision exhausted"));
        Self::schedule_route_report(runtime);
        Self::notify(
            runtime,
            NavigationNotification {
                kind,
                route_information: Some(information),
                can_handle_pop,
                error,
            },
        );
    }

    fn delegate_changed(runtime: &Rc<RefCell<Self>>) {
        // The delegate query is application code and may reenter the router,
        // so it runs without any runtime borrow held; a nested commit meanwhile
        // makes this reaction stale before it even starts.
        let (delegate, transaction, open) = {
            let state = runtime.borrow();
            (
                state.delegate.clone(),
                state.transaction,
                state.open_operation,
            )
        };
        let configuration = delegate.current_configuration();
        if Self::is_superseded(runtime, transaction) {
            return;
        }
        let (parser, restoration, revision) = {
            let state = runtime.borrow();
            (
                state.parser.clone(),
                state.restoration.clone(),
                state.revision.clone(),
            )
        };
        let Some(configuration) = configuration else {
            revision.set(revision.get().checked_add(1).expect("revision exhausted"));
            Self::schedule_route_report(runtime);
            return;
        };
        let Some(parser) = parser else {
            revision.set(revision.get().checked_add(1).expect("revision exhausted"));
            Self::notify(
                runtime,
                NavigationNotification {
                    kind: NavigationNotificationKind::DelegateChanged,
                    route_information: None,
                    can_handle_pop: true,
                    error: None,
                },
            );
            return;
        };
        match parser.restore_route_information(&configuration) {
            Ok(information) => {
                // The restorer is application code: a nested commit meanwhile
                // owns the route state and this reaction commits nothing.
                if Self::is_superseded(runtime, transaction) {
                    return;
                }
                if let Some(operation) = open {
                    // An application is open: this reaction belongs to its
                    // window.  Report and stage it, but write no router
                    // state — the owning application reconciles below, which
                    // is what keeps one commit per route while letting the
                    // ordinary notification complete through its own commit.
                    // Newest wins: a later reaction in the same window
                    // replaces the staged one.
                    {
                        let mut state = runtime.borrow_mut();
                        state.pending_delegate = Some((operation, information.clone()));
                    }
                    Self::notify(
                        runtime,
                        NavigationNotification {
                            kind: NavigationNotificationKind::DelegateChanged,
                            route_information: Some(information),
                            can_handle_pop: true,
                            error: None,
                        },
                    );
                    return;
                }
                if let Some(restoration) = restoration {
                    restoration
                        .scope
                        .set_json(&restoration.key, information.to_json());
                }
                {
                    // Standalone, with no application open, there is no
                    // contender: this reaction commits directly without
                    // claiming a transaction number, and the newest commit
                    // still wins by time order.
                    let mut state = runtime.borrow_mut();
                    state.current = Some(information.clone());
                }
                revision.set(revision.get().checked_add(1).expect("revision exhausted"));
                Self::schedule_route_report(runtime);
                Self::notify(
                    runtime,
                    NavigationNotification {
                        kind: NavigationNotificationKind::DelegateChanged,
                        route_information: Some(information),
                        can_handle_pop: true,
                        error: None,
                    },
                );
            }
            Err(error) => {
                revision.set(revision.get().checked_add(1).expect("revision exhausted"));
                Self::notify(
                    runtime,
                    NavigationNotification {
                        kind: NavigationNotificationKind::DelegateChanged,
                        route_information: None,
                        can_handle_pop: true,
                        error: Some(error),
                    },
                );
            }
        }
    }

    fn handle_back(runtime: &Rc<RefCell<Self>>) -> bool {
        let (delegate, generation, pending) = {
            let mut state = runtime.borrow_mut();
            state.generation = state.generation.wrapping_add(1);
            (
                state.delegate.clone(),
                state.generation,
                state.cancel_pending_work(),
            )
        };
        drop(pending);
        let handled = delegate.pop_route();
        // A back handler that started a newer route has already handled
        // navigation. Do not bubble that back gesture to a parent.
        let handled = handled || runtime.borrow().generation != generation;
        let can_handle_pop = delegate.current_configuration().is_some();
        let information = runtime.borrow().current.clone();
        let revision = runtime.borrow().revision.clone();
        revision.set(revision.get().checked_add(1).expect("revision exhausted"));
        Self::schedule_route_report(runtime);
        Self::notify(
            runtime,
            NavigationNotification {
                kind: if handled {
                    NavigationNotificationKind::BackHandled
                } else {
                    NavigationNotificationKind::BackUnhandled
                },
                route_information: information,
                can_handle_pop,
                error: None,
            },
        );
        handled
    }

    fn notify(runtime: &Rc<RefCell<Self>>, notification: NavigationNotification) {
        let listeners = {
            let listeners = runtime.borrow().listeners.clone();
            let mut listeners = listeners.borrow_mut();
            listeners.retain(|listener| listener.strong_count() > 0);
            listeners
                .iter()
                .filter_map(Weak::upgrade)
                .collect::<Vec<_>>()
        };
        for listener in listeners {
            listener(notification.clone());
        }
    }

    fn content_widget(runtime: &Rc<RefCell<Self>>) -> Widget {
        let revision = runtime.borrow().revision.clone();
        let retained = runtime.clone();
        let content = Widget::stateful_builder(revision, move |_| Self::build_widget(&retained));
        let parse_revision = runtime
            .borrow()
            .contextual_parse
            .as_ref()
            .map(|parse| parse.revision.clone());
        if let Some(parse_revision) = parse_revision {
            let retained = runtime.clone();
            // The delegate lives in its own builder. Its inherited reads
            // and ordinary notifications never invalidate this parser.
            Widget::stateful_builder(parse_revision, move |context| {
                Self::drive_contextual_parse(&retained, context);
                content.clone()
            })
        } else {
            content
        }
    }

    fn build_widget(runtime: &Rc<RefCell<Self>>) -> Widget {
        let (delegate, current_route, revision, scope, ambient_restoration) = {
            let state = runtime.borrow();
            for subscription in &state.subscriptions {
                subscription.touch();
            }
            (
                state.delegate.clone(),
                state.current.clone(),
                state.revision.get(),
                state.scope.clone(),
                state.ambient_restoration.as_ref().map(|_| {
                    state
                        .restoration
                        .as_ref()
                        .map(|restoration| restoration.scope.clone())
                }),
            )
        };
        // Delegate queries are application code and run outside the borrow.
        let data = RouterData {
            current_route,
            can_pop: delegate.current_configuration().is_some(),
            revision,
        };
        let mut content = delegate.build();
        if let Some(restoration) = ambient_restoration {
            content =
                crate::UnmanagedRestorationScope::with_optional_scope(restoration, content).into();
        }
        Widget::shared_environment_scope(scope, Widget::environment_scope(data, content))
    }
}

/// Shared identity of the nearest router, independent of its current route.
pub(crate) struct RouterScope {
    descriptor: Rc<dyn Any>,
    pub(crate) back_dispatcher: Option<BackButtonDispatcher>,
    history: RouterHistory,
}

/// Ambient router state installed above a delegate's current route subtree.
#[derive(Clone, Debug, PartialEq)]
pub struct RouterData {
    pub current_route: Option<RouteInformation>,
    pub can_pop: bool,
    pub revision: u64,
}

impl RouterData {
    /// Returns the current location or `/` when no provider has initialized.
    #[must_use]
    pub fn location(&self) -> &str {
        self.current_route
            .as_ref()
            .map_or("/", RouteInformation::location)
    }
}
