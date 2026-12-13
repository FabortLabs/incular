//! The renderer-independent boundary used by opt-in state restoration.
//!
//! `incular-runtime` owns restoration hierarchy, persistence, diagnostics,
//! and duplicate-scope detection. Lower-level crates use this small boundary
//! to restore and update JSON values without depending on the runtime.

use std::{fmt, rc::Rc};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_json::Value;

/// A stable, application-provided segment in a restoration path.
///
/// A key is a segment, not a pre-concatenated path. In particular, a slash is
/// ordinary key content rather than an implicit hierarchy separator; runtime
/// stores paths structurally and applies its deterministic escaping only when
/// it needs a textual representation.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RestorationKey(String);

impl RestorationKey {
    /// Creates one stable restoration path segment.
    pub fn new(segment: impl Into<String>) -> Result<Self, RestorationKeyError> {
        let segment = segment.into();
        if segment.is_empty() {
            return Err(RestorationKeyError::Empty);
        }
        if segment.contains('\0') {
            return Err(RestorationKeyError::ContainsNul);
        }
        Ok(Self(segment))
    }

    /// Borrows the application-provided segment.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Consumes this key into its application-provided segment.
    #[must_use]
    pub fn into_inner(self) -> String {
        self.0
    }
}

impl TryFrom<String> for RestorationKey {
    type Error = RestorationKeyError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl TryFrom<&str> for RestorationKey {
    type Error = RestorationKeyError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl fmt::Display for RestorationKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for RestorationKey {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for RestorationKey {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        String::deserialize(deserializer)
            .and_then(|segment| Self::new(segment).map_err(de::Error::custom))
    }
}

/// Why a [`RestorationKey`] could not be created.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RestorationKeyError {
    /// A path segment must identify something explicitly.
    #[error("a restoration key cannot be empty")]
    Empty,
    /// NUL is rejected so a key remains suitable for portable storage paths.
    #[error("a restoration key cannot contain NUL")]
    ContainsNul,
}

/// Optional mount lease for a backend that tracks empty namespaces.
#[doc(hidden)]
pub trait RestorationNamespaceLease {
    /// Releases a moved mount and retires only an unused empty namespace.
    /// Dropping a lease normally never deletes persisted state.
    fn retire_empty(self: Box<Self>);
}

/// Raw JSON storage implemented by the runtime's restoration manager.
///
/// Implementations are UI-thread-affine by design. They update in-memory
/// state synchronously and are responsible for coalescing any asynchronous
/// persistence work. Paths are always structured key segments, avoiding
/// ambiguous string concatenation.
pub trait RestorationBackend {
    /// Reads a value at the fully-qualified path.
    fn read_value(&self, path: &[RestorationKey]) -> Option<Value>;

    /// Replaces a value at the fully-qualified path.
    fn write_value(&self, path: &[RestorationKey], value: Value);

    /// Removes a value at the fully-qualified path.
    fn remove_value(&self, path: &[RestorationKey]);

    /// Records the namespace of a mounted scope even when it stores no
    /// values. A value-only backend may leave this unimplemented.
    fn remember_scope(&self, _path: &[RestorationKey]) {}

    /// Records a mounted namespace and optionally guards it against
    /// retirement by another mount. Value-only backends need no lease.
    #[doc(hidden)]
    fn mount_namespace(
        &self,
        path: &[RestorationKey],
    ) -> Option<Box<dyn RestorationNamespaceLease>> {
        self.remember_scope(path);
        None
    }

    /// Removes stored descendant values under this fully-qualified scope.
    /// Backends without subtree support may leave this unimplemented.
    fn remove_scope(&self, _path: &[RestorationKey]) -> usize {
        0
    }

    /// Removes a value and returns the previous contents, if present.
    /// Backends with transactional storage can override this default.
    fn take_value(&self, path: &[RestorationKey]) -> Option<Value> {
        let value = self.read_value(path)?;
        self.remove_value(path);
        Some(value)
    }

    /// Records restoration recovery outcomes observed outside the runtime
    /// (scroll offsets, type-incompatible values). The default implementation
    /// ignores them so test backends stay trivial; the runtime counts
    /// `restored` as recovered positions and `invalid` as stale values.
    fn note_restoration_outcome(&self, _restored: u64, _invalid: u64) {}
}

/// A restoration location supplied by the runtime to an opt-in state owner.
///
/// Application code normally receives scopes from runtime build APIs rather
/// than constructing them. `new` remains public so embedded runtimes and
/// deterministic in-memory tests can provide their own backend.
#[derive(Clone)]
pub struct RestorationScope {
    backend: Rc<dyn RestorationBackend>,
    path: Vec<RestorationKey>,
    // One diagnostic identity per constructed bucket. Cloning a handle
    // keeps the same bucket alive and must not publish a second creation.
    #[cfg(debug_assertions)]
    _allocation: Option<Rc<crate::memory::allocations::ObjectLifetime>>,
}

impl fmt::Debug for RestorationScope {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RestorationScope")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl PartialEq for RestorationScope {
    fn eq(&self, other: &Self) -> bool {
        self.same_location(other)
    }
}

impl Eq for RestorationScope {}

impl RestorationScope {
    /// Creates the application-root restoration scope for a backend.
    #[must_use]
    pub fn root(backend: Rc<dyn RestorationBackend>) -> Self {
        Self::from_parts(backend, Vec::new())
    }

    /// Creates a scope at an already-validated, fully-qualified path.
    #[must_use]
    pub fn new(
        backend: Rc<dyn RestorationBackend>,
        path: impl IntoIterator<Item = RestorationKey>,
    ) -> Self {
        Self::from_parts(backend, path.into_iter().collect())
    }

    fn from_parts(backend: Rc<dyn RestorationBackend>, path: Vec<RestorationKey>) -> Self {
        #[cfg(debug_assertions)]
        let allocation = {
            use crate::memory::allocations::{MemoryAllocations, ObjectLifetime};
            MemoryAllocations::current()
                .has_listeners()
                .then(|| Rc::new(ObjectLifetime::new("services", "RestorationBucket")))
        };
        Self {
            backend,
            path,
            #[cfg(debug_assertions)]
            _allocation: allocation,
        }
    }

    /// Extends this scope with one already-registered stable child segment.
    ///
    /// Runtime is responsible for registering and checking sibling scope
    /// identities before it exposes this scope. This method deliberately does
    /// no implicit child numbering or position-based identity assignment.
    #[must_use]
    pub fn child_unchecked(&self, key: RestorationKey) -> Self {
        let mut path = Vec::with_capacity(self.path.len() + 1);
        path.extend_from_slice(&self.path);
        path.push(key);
        Self::from_parts(self.backend.clone(), path)
    }

    /// Extends this scope with one stable child segment.
    ///
    /// This is pure namespacing: it performs no duplicate-scope validation.
    /// The runtime claims window scopes automatically, but application-owned
    /// dynamic scopes that must be unique while mounted should additionally
    /// hold a runtime scope claim (see `RestorationHandle::claim_scope`);
    /// two live writers to one path otherwise collide last-write-wins.
    #[must_use]
    pub fn child(&self, key: RestorationKey) -> Self {
        self.child_unchecked(key)
    }

    #[must_use]
    pub fn is_root(&self) -> bool {
        self.path.is_empty()
    }

    /// Returns the stable hierarchical path owned by this scope.
    #[must_use]
    pub fn path(&self) -> &[RestorationKey] {
        &self.path
    }

    /// Whether both handles address the same backend and hierarchical path.
    #[must_use]
    pub fn same_location(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.backend, &other.backend) && self.path == other.path
    }

    /// Reads the JSON value stored under a stable value key.
    #[must_use]
    pub fn get_json(&self, key: &RestorationKey) -> Option<Value> {
        self.backend.read_value(&self.value_path(key))
    }

    /// Stores a JSON value under a stable value key.
    ///
    /// This only updates the runtime manager's in-memory snapshot. Its
    /// persistence policy determines when an asynchronous disk save occurs.
    pub fn set_json(&self, key: &RestorationKey, value: Value) {
        self.backend.write_value(&self.value_path(key), value);
    }

    /// Ensures a mounted namespace can survive serialization without a
    /// placeholder value. This does not acquire exclusive ownership.
    #[doc(hidden)]
    pub fn remember_scope(&self) {
        self.backend.remember_scope(&self.path);
    }

    #[doc(hidden)]
    pub fn mount_namespace(&self) -> Option<Box<dyn RestorationNamespaceLease>> {
        self.backend.mount_namespace(&self.path)
    }

    /// Clears all stored values rooted in this scope and leaves siblings intact.
    pub fn clear(&self) -> usize {
        self.backend.remove_scope(&self.path)
    }

    /// Removes the JSON value stored under a stable value key.
    pub fn remove(&self, key: &RestorationKey) {
        self.backend.remove_value(&self.value_path(key));
    }

    /// Removes and returns the JSON value stored under this key.
    /// An explicit null is returned as `Some(Value::Null)`; an absent
    /// key returns `None` and leaves the snapshot unchanged.
    pub fn take_json(&self, key: &RestorationKey) -> Option<Value> {
        self.backend.take_value(&self.value_path(key))
    }

    /// Forwards a recovery outcome to the backend. Scroll restoration and
    /// typed-value fallbacks report here; backends that do not count outcomes
    /// ignore the call.
    pub fn note_restoration_outcome(&self, restored: u64, invalid: u64) {
        self.backend.note_restoration_outcome(restored, invalid);
    }

    fn value_path(&self, key: &RestorationKey) -> Vec<RestorationKey> {
        let mut path = Vec::with_capacity(self.path.len() + 1);
        path.extend_from_slice(&self.path);
        path.push(key.clone());
        path
    }
}
