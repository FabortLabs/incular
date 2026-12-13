use std::{
    any::Any,
    fmt,
    sync::{Arc, Weak},
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

/// Stable identity for a route in a navigator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RouteId(pub(crate) u64);

/// Version of the standalone navigator persistence payload.
///
/// This is deliberately independent from the framework-level restoration
/// format version. A runtime restoration store should retain this payload as a
/// value below the navigator's stable restoration scope.
pub const NAVIGATOR_SNAPSHOT_FORMAT_VERSION: u32 = 1;

/// An application-defined, stable identifier for a route registered for
/// restoration.
///
/// This is not [`RouteId`]: `RouteId` is a session-local, generational
/// identity used by a live navigator. `RestorableRouteId` is persisted and
/// therefore must remain stable across application versions which support the
/// route. It is normalized using the same rules as a registry location.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct RestorableRouteId(String);
impl RestorableRouteId {
    /// Creates a stable route identifier.
    ///
    /// Empty identifiers and identifiers containing control characters are
    /// rejected so a persisted route cannot be confused with an absent value
    /// or rendered ambiguously in diagnostics.
    pub fn new(value: impl AsRef<str>) -> Result<Self, RestorableRouteIdError> {
        let value = value.as_ref();
        if value.trim().is_empty() {
            return Err(RestorableRouteIdError::Empty);
        }
        if value.chars().any(char::is_control) {
            return Err(RestorableRouteIdError::ContainsControlCharacter);
        }
        Ok(Self(normalize_location(value)))
    }

    /// Returns the normalized application-defined route identifier.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl AsRef<str> for RestorableRouteId {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}
impl fmt::Display for RestorableRouteId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}
impl<'de> Deserialize<'de> for RestorableRouteId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Self::new(String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

/// Why a [`RestorableRouteId`] was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RestorableRouteIdError {
    /// The identifier was empty or whitespace only.
    #[error("a restorable route ID must not be empty")]
    Empty,
    /// The identifier contains a control character.
    #[error("a restorable route ID must not contain control characters")]
    ContainsControlCharacter,
}

/// Stable declarative reconciliation identity for a [`Page`](super::Page).
///
/// Three identities stay separate: the route name is routing/presentation
/// metadata, the page key is the stable identity reconciled across
/// declarative builds, and [`RouteId`] identifies one mounted route
/// lifetime. Two pages may share a name with different keys; one key
/// names one live entry.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PageKey(String);
impl PageKey {
    /// Creates a page key. Empty identifiers and identifiers containing
    /// control characters are rejected, mirroring restorable route IDs.
    pub fn new(value: impl AsRef<str>) -> Result<Self, PageKeyError> {
        let value = value.as_ref();
        if value.trim().is_empty() {
            return Err(PageKeyError::Empty);
        }
        if value.chars().any(char::is_control) {
            return Err(PageKeyError::ContainsControlCharacter);
        }
        Ok(Self(value.to_owned()))
    }

    /// Returns the application-defined key.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl AsRef<str> for PageKey {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}
impl fmt::Display for PageKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Why a [`PageKey`] was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PageKeyError {
    /// The key was empty or whitespace only.
    #[error("a page key must not be empty")]
    Empty,
    /// The key contains a control character.
    #[error("a page key must not contain control characters")]
    ContainsControlCharacter,
}

/// A stable, single-segment key for a route-specific restoration scope.
///
/// Route scope keys are optional. Supply one for dynamic route instances that
/// need independent state, for example `document-42`. The key intentionally
/// cannot contain path separators: callers may safely combine it with their
/// navigator scope using structured restoration paths rather than ambiguous
/// string concatenation.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct RouteScopeKey(String);
impl RouteScopeKey {
    pub fn new(value: impl AsRef<str>) -> Result<Self, RouteScopeKeyError> {
        let value = value.as_ref();
        if value.trim().is_empty() {
            return Err(RouteScopeKeyError::Empty);
        }
        if value.contains(['/', '\\']) {
            return Err(RouteScopeKeyError::ContainsPathSeparator);
        }
        if value.chars().any(char::is_control) {
            return Err(RouteScopeKeyError::ContainsControlCharacter);
        }
        Ok(Self(value.to_owned()))
    }

    /// Returns the stable key without exposing any live navigator identity.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl AsRef<str> for RouteScopeKey {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}
impl fmt::Display for RouteScopeKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}
impl<'de> Deserialize<'de> for RouteScopeKey {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Self::new(String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

/// Why a [`RouteScopeKey`] was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RouteScopeKeyError {
    /// The key was empty or whitespace only.
    #[error("a route scope key must not be empty")]
    Empty,
    /// Scope keys model exactly one restoration-path segment.
    #[error("a route scope key must not contain path separators")]
    ContainsPathSeparator,
    /// The key contains a control character.
    #[error("a route scope key must not contain control characters")]
    ContainsControlCharacter,
}

/// Serializable state for one restorable navigator entry.
///
/// It contains only declarative data. In particular it never contains the
/// closure used to build a page, the resulting widget, or a live
/// [`RouteId`]. The registered route builder receives `arguments`; `state` is
/// application-owned serializable route state that can be placed below the
/// route's restoration scope.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RestorableRoute {
    /// Registered stable route identifier.
    pub route_id: RestorableRouteId,
    /// Serializable arguments used to rebuild the route.
    #[serde(default, skip_serializing_if = "is_json_null")]
    pub arguments: Value,
    /// Serializable application-owned route state.
    #[serde(default, skip_serializing_if = "is_json_null")]
    pub state: Value,
    /// Optional stable scope key for this particular route instance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_key: Option<RouteScopeKey>,
    /// Whether an explicit permanent pop should remove `scope_key` state.
    ///
    /// This lifecycle policy is deliberately not serialized. The currently
    /// registered application policy is reapplied during restoration.
    #[serde(skip)]
    clear_scope_on_pop: bool,
}
impl RestorableRoute {
    /// Creates serializable state for a route registered in a
    /// route registry.
    #[must_use]
    pub fn new(route_id: RestorableRouteId, arguments: Value) -> Self {
        Self {
            route_id,
            arguments,
            state: Value::Null,
            scope_key: None,
            clear_scope_on_pop: false,
        }
    }

    /// Attaches application-owned, serializable route state.
    #[must_use]
    pub fn state(mut self, state: Value) -> Self {
        self.state = state;
        self
    }

    /// Assigns a stable scope key to this route instance.
    ///
    /// If omitted, a bound [`crate::NavigatorRestoration`] assigns a unique
    /// stable key when the route enters the navigator.
    #[must_use]
    pub fn scope_key(mut self, key: RouteScopeKey) -> Self {
        self.scope_key = Some(key);
        self
    }

    pub(crate) fn removes_scope_on_pop(&self) -> bool {
        self.clear_scope_on_pop
    }

    pub(crate) fn with_registered_scope_cleanup(mut self, clear_scope_on_pop: bool) -> Self {
        self.clear_scope_on_pop = clear_scope_on_pop;
        self
    }
}

fn is_json_null(value: &Value) -> bool {
    value.is_null()
}

pub(crate) type RebuiltRestorableRoute = (crate::Route, RestorableRoute, Option<PageKey>);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct PageRestorationGroup {
    pub(crate) page: RouteScopeKey,
    pub(crate) routes: Vec<RestorableRoute>,
}

/// A versioned, serde-compatible navigator persistence payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NavigatorSnapshot {
    /// Version for this navigator payload, independent of the application
    /// restoration schema and framework snapshot format.
    pub format_version: u32,
    /// Persistent stack order from root to active route.
    #[serde(default)]
    pub routes: Vec<RestorableRoute>,
    /// Index into `routes` of the active route. A stack navigator normally
    /// writes the final route here; it is retained explicitly so a future
    /// navigator presentation model can evolve without changing the payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_route: Option<usize>,
}
impl Default for NavigatorSnapshot {
    fn default() -> Self {
        Self {
            format_version: NAVIGATOR_SNAPSHOT_FORMAT_VERSION,
            routes: Vec::new(),
            active_route: None,
        }
    }
}

/// Errors returned by restorable page builders when route arguments cannot be
/// safely rebuilt.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RestorableRouteBuildError {
    /// The serialized arguments are not valid for the currently registered
    /// route definition.
    #[error("invalid route arguments: {0}")]
    InvalidArguments(String),
    /// The application declined to build the route for another safe reason.
    #[error("could not build route: {0}")]
    BuildFailed(String),
}
impl RestorableRouteBuildError {
    #[must_use]
    pub fn invalid_arguments(message: impl Into<String>) -> Self {
        Self::InvalidArguments(message.into())
    }

    #[must_use]
    pub fn build_failed(message: impl Into<String>) -> Self {
        Self::BuildFailed(message.into())
    }
}

/// Failure while registering a restorable route definition.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RestorableRouteRegistrationError {
    /// The supplied stable route identifier was invalid.
    #[error("{0}")]
    InvalidRouteId(RestorableRouteIdError),
    /// A route with the same normalized stable identifier is already present.
    #[error("a restorable route is already registered for {0}")]
    DuplicateRouteId(RestorableRouteId),
}

/// Failure while a caller tries to push a restorable route.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RestorableNavigationError {
    /// No restorable route builder is registered for the identifier.
    #[error("no restorable route is registered for {0}")]
    UnknownRoute(RestorableRouteId),
    /// The registered builder rejected the serializable arguments.
    #[error("{0}")]
    BuildFailed(RestorableRouteBuildError),
}

/// Outcome from reconstructing a navigator stack from a [`NavigatorSnapshot`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NavigationRestoreReport {
    /// Number of registered routes reconstructed into the live navigator.
    pub restored_routes: usize,
    /// Number of routes discarded because their ID, arguments, or active index
    /// were no longer valid. Restoration always retains the valid prefix.
    pub invalid_routes: usize,
    /// The serialized navigator payload used a future/unsupported format.
    pub unsupported_format: bool,
    /// The supplied fallback page was installed because no valid saved root
    /// route could be reconstructed.
    pub used_fallback: bool,
}

/// Stable, serializable metadata associated with a route.
///
/// Flutter exposes route arguments as an untyped `Object?`. Incular keeps the
/// persisted representation explicit JSON and lets applications recover a
/// concrete Rust type at the boundary with [`RouteSettings::arguments`].
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct RouteSettings {
    #[serde(default)]
    name: Option<String>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    arguments: Value,
    #[serde(skip)]
    shared_arguments: Option<SharedRouteArguments>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    restoration_scope: Option<RouteScopeKey>,
}

type ErasedRouteObject = dyn Any + Send + Sync;

#[derive(Clone)]
enum SharedRouteArguments {
    Owned(Arc<ErasedRouteObject>),
    Mounted(Weak<ErasedRouteObject>),
}

impl SharedRouteArguments {
    fn as_ptr(&self) -> *const ErasedRouteObject {
        match self {
            Self::Owned(value) => Arc::as_ptr(value),
            Self::Mounted(value) => value.as_ptr(),
        }
    }

    fn weak(&self) -> Weak<ErasedRouteObject> {
        match self {
            Self::Owned(value) => Arc::downgrade(value),
            Self::Mounted(value) => value.clone(),
        }
    }

    fn get(&self) -> Option<Arc<ErasedRouteObject>> {
        match self {
            Self::Owned(value) => Some(value.clone()),
            Self::Mounted(value) => value.upgrade(),
        }
    }
}

impl fmt::Debug for SharedRouteArguments {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("<in-memory argument>")
    }
}

impl PartialEq for SharedRouteArguments {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::addr_eq(self.as_ptr(), other.as_ptr())
    }
}

impl Serialize for RouteSettings {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.shared_arguments.is_some() {
            return Err(serde::ser::Error::custom(
                "in-memory route arguments cannot be serialized",
            ));
        }
        // Keep the existing JSON format for all serializable settings.
        #[derive(Serialize)]
        #[serde(rename = "RouteSettings")]
        struct PersistentSettings<'a> {
            name: Option<&'a str>,
            #[serde(skip_serializing_if = "Value::is_null")]
            arguments: &'a Value,
            #[serde(skip_serializing_if = "Option::is_none")]
            restoration_scope: Option<&'a RouteScopeKey>,
        }
        PersistentSettings {
            name: self.name.as_deref(),
            arguments: &self.arguments,
            restoration_scope: self.restoration_scope.as_ref(),
        }
        .serialize(serializer)
    }
}

/// Settings comparison for mounted dependency tracking. The observer
/// must not keep an opaque application object alive after its route ends.
pub(crate) struct ObservedRouteSettings {
    name: Option<String>,
    arguments: Value,
    shared_arguments: Option<Weak<ErasedRouteObject>>,
    restoration_scope: Option<RouteScopeKey>,
}

impl ObservedRouteSettings {
    pub(crate) fn matches(&self, settings: &RouteSettings) -> bool {
        self.name == settings.name
            && self.arguments == settings.arguments
            && self.restoration_scope == settings.restoration_scope
            && match (&self.shared_arguments, &settings.shared_arguments) {
                (Some(stored), Some(live)) => std::ptr::addr_eq(stored.as_ptr(), live.as_ptr()),
                (None, None) => true,
                _ => false,
            }
    }
}

impl RouteSettings {
    pub(crate) fn as_mounted_metadata(&mut self) {
        self.shared_arguments = self
            .shared_arguments
            .as_ref()
            .map(|value| SharedRouteArguments::Mounted(value.weak()));
    }

    pub(crate) fn take_public_metadata(mut self) -> Self {
        if let Some(SharedRouteArguments::Mounted(value)) = &self.shared_arguments
            && let Some(value) = value.upgrade()
        {
            self.shared_arguments = Some(SharedRouteArguments::Owned(value));
        }
        self
    }

    pub(crate) fn observe(&self) -> ObservedRouteSettings {
        ObservedRouteSettings {
            name: self.name.clone(),
            arguments: self.arguments.clone(),
            shared_arguments: self
                .shared_arguments
                .as_ref()
                .map(SharedRouteArguments::weak),
            restoration_scope: self.restoration_scope.clone(),
        }
    }

    /// Creates settings with no untyped arguments.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: Some(name.into()),
            arguments: Value::Null,
            shared_arguments: None,
            restoration_scope: None,
        }
    }

    /// Sets serializable route arguments. The value remains JSON only at the
    /// persistence boundary; callers can use [`Self::arguments`] to decode it
    /// into their application enum/struct.
    pub fn with_arguments<T: Serialize>(
        mut self,
        arguments: &T,
    ) -> Result<Self, serde_json::Error> {
        self.arguments = serde_json::to_value(arguments)?;
        self.shared_arguments = None;
        Ok(self)
    }

    /// Stores an application object without serializing it. Reading this
    /// argument yields the same object across clones of these settings.
    /// Settings with such arguments cannot be serialized or restored.
    #[must_use]
    pub fn with_shared_arguments<T: Any + Send + Sync>(mut self, arguments: Arc<T>) -> Self {
        self.arguments = Value::Null;
        self.shared_arguments = Some(SharedRouteArguments::Owned(arguments));
        self
    }

    /// Reads an in-memory argument of the specified type, preserving identity.
    #[must_use]
    pub fn shared_arguments<T: Any + Send + Sync>(&self) -> Option<Arc<T>> {
        self.shared_arguments.as_ref()?.get()?.downcast::<T>().ok()
    }

    /// Attaches a stable restoration scope to this route.
    #[must_use]
    pub fn restoration_scope(mut self, scope: RouteScopeKey) -> Self {
        self.restoration_scope = Some(scope);
        self
    }

    /// Renames the settings mirror in place, preserving arguments and
    /// scope. Keyed reconciliation uses this so a renamed page keeps the
    /// entry's unrelated metadata instead of dropping it.
    pub(crate) fn rename(&mut self, name: impl Into<String>) {
        self.name = Some(name.into());
    }

    /// Returns the route's name, or an empty string for an anonymous route.
    #[must_use]
    pub fn name(&self) -> &str {
        self.name.as_deref().unwrap_or_default()
    }

    /// Distinguishes an anonymous route from an explicitly empty route name.
    #[must_use]
    pub fn name_option(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Serialized arguments only. Use [`Self::shared_arguments`] for
    /// an in-memory object.
    #[must_use]
    pub fn raw_arguments(&self) -> &Value {
        &self.arguments
    }

    /// Decodes the route arguments into an application-owned type.
    pub fn arguments<T: DeserializeOwned>(&self) -> Result<T, serde_json::Error> {
        serde_json::from_value(self.arguments.clone())
    }

    #[must_use]
    pub fn restoration_scope_key(&self) -> Option<&RouteScopeKey> {
        self.restoration_scope.as_ref()
    }
}

impl fmt::Display for RouteSettings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RouteSettings(")?;
        if let Some(name) = self.name_option() {
            write!(formatter, "\"{name}\"")?;
        } else {
            formatter.write_str("none")?;
        }
        formatter.write_str(", ")?;
        if self.shared_arguments.is_some() {
            formatter.write_str("<in-memory argument>")?;
        } else if let Value::String(argument) = &self.arguments {
            formatter.write_str(argument)?;
        } else {
            write!(formatter, "{}", self.arguments)?;
        }
        formatter.write_str(")")
    }
}

pub(crate) fn normalize_location(location: &str) -> String {
    let location = location.trim();
    if location.is_empty() || location == "/" {
        "/".to_owned()
    } else if location.starts_with('/') {
        location.trim_end_matches('/').to_owned()
    } else {
        format!("/{}", location.trim_end_matches('/'))
    }
}
