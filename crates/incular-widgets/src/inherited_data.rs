//! Flutter's `SharedAppData` (`widgets/shared_app_data.dart`) and
//! `InheritedModel` (`widgets/inherited_model.dart`): inherited values whose
//! dependents rebuild only for the keys or aspects they read.

use std::{
    any::{Any, TypeId},
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    fmt,
    hash::Hash,
    rc::Rc,
};

use incular_core::{
    ConsumerId, Key, KeyHandle, fast_hash::FastHashMap, reactivity::DependencySource,
};

use crate::tree::{InheritedScopeValue, RetainedState};
use crate::{BuildContext, Widget};

/// A [`SharedAppData`] key. Strings use value equality; typed keys can
/// supply value or allocation identity independently of string keys.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SharedAppDataKey(SharedKey);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum SharedKey {
    Text(Rc<str>),
    Typed(Rc<KeyHandle>),
}

impl SharedAppDataKey {
    /// Uses the supplied key's equality, such as `ValueKey` equality by
    /// payload or `ObjectKey` equality by allocation identity.
    #[must_use]
    pub fn from_key(key: impl Key) -> Self {
        Self(SharedKey::Typed(Rc::new(KeyHandle::new(key))))
    }
}

impl From<&str> for SharedAppDataKey {
    fn from(value: &str) -> Self {
        Self(SharedKey::Text(value.into()))
    }
}

impl From<String> for SharedAppDataKey {
    fn from(value: String) -> Self {
        Self(SharedKey::Text(value.into()))
    }
}

#[derive(Default)]
struct SharedEntry {
    value: Option<Rc<dyn Any>>,
    changes: DependencySource,
}

/// The values a [`SharedAppData`] holds. Clones share the same values.
#[derive(Clone, Default)]
pub struct SharedAppDataStore {
    entries: Rc<RefCell<HashMap<SharedAppDataKey, SharedEntry>>>,
}

impl fmt::Debug for SharedAppDataStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SharedAppDataStore")
            .field("keys", &self.entries.borrow().keys().collect::<Vec<_>>())
            .finish()
    }
}

impl SharedAppDataStore {
    /// `SharedAppData.getValue`: the value for `key`, stored from `init` the
    /// first time without a rebuild. Reading it inside a build rebuilds that
    /// build when [`Self::set_value`] changes this key.
    ///
    /// # Panics
    /// Panics when the stored value is not a `V`, where Flutter's cast
    /// throws.
    pub fn get_value<V: Clone + 'static>(
        &self,
        key: impl Into<SharedAppDataKey>,
        init: impl FnOnce() -> V,
    ) -> V {
        self.get_nullable_value(key, || Some(init()))
            .expect("a non-null SharedAppData initializer returns a value")
    }

    /// A null result is not cached. A later read of the same key runs its
    /// initializer again unless a non-null value has been stored.
    pub fn get_nullable_value<V: Clone + 'static>(
        &self,
        key: impl Into<SharedAppDataKey>,
        init: impl FnOnce() -> Option<V>,
    ) -> Option<V> {
        let key = key.into();
        let stored = {
            let mut entries = self.entries.borrow_mut();
            let entry = entries.entry(key.clone()).or_default();
            entry.changes.track();
            entry.value.clone()
        };
        // User initialization and dropping displaced values run outside the
        // borrow. An initializer may itself read or write the store.
        let value = stored.or_else(|| {
            let value = init().map(|value| Rc::new(value) as Rc<dyn Any>);
            let previous = self
                .entries
                .borrow_mut()
                .get_mut(&key)
                .and_then(|entry| std::mem::replace(&mut entry.value, value.clone()));
            drop(previous);
            value
        });
        value.as_ref().map(|value| {
            value
                .downcast_ref::<V>()
                .unwrap_or_else(|| panic!("SharedAppData value for {key:?} has another type"))
                .clone()
        })
    }

    /// `SharedAppData.setValue`: stores `value` and rebuilds the builds that
    /// read `key`, unless it equals the stored value.
    pub fn set_value<V: PartialEq + 'static>(&self, key: impl Into<SharedAppDataKey>, value: V) {
        self.set_nullable_value(key, Some(value));
    }

    /// Sets or clears a nullable value. Clearing an already null key does
    /// not notify, while clearing a stored value retains the subscriptions.
    pub fn set_nullable_value<V: PartialEq + 'static>(
        &self,
        key: impl Into<SharedAppDataKey>,
        value: Option<V>,
    ) {
        let (previous, changes) = {
            let mut entries = self.entries.borrow_mut();
            let key = key.into();
            let entry = if value.is_some() {
                entries.entry(key).or_default()
            } else if let Some(entry) = entries.get_mut(&key) {
                entry
            } else {
                return;
            };
            let unchanged = match (&entry.value, &value) {
                (None, None) => true,
                (Some(previous), Some(next)) => previous.downcast_ref::<V>() == Some(next),
                _ => false,
            };
            if unchanged {
                return;
            }
            let next = value.map(|value| Rc::new(value) as Rc<dyn Any>);
            (
                std::mem::replace(&mut entry.value, next),
                entry.changes.clone(),
            )
        };
        drop(previous);
        changes.notify();
    }
}

/// Flutter's `SharedAppData`: application-wide values keyed by name. Each
/// build that reads a key rebuilds only when that key changes.
pub struct SharedAppData {
    child: Widget,
}

impl SharedAppData {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
        }
    }

    /// The nearest store, to read in a build or keep for a callback.
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> Option<SharedAppDataStore> {
        context
            .find_shared::<SharedAppDataStore>()
            .map(|store| (*store).clone())
    }

    /// `SharedAppData.getValue` through the nearest store.
    ///
    /// # Panics
    /// Panics without a `SharedAppData` ancestor, or for a value of another
    /// type, as Flutter does.
    pub fn get_value<V: Clone + 'static>(
        context: &BuildContext<'_>,
        key: impl Into<SharedAppDataKey>,
        init: impl FnOnce() -> V,
    ) -> V {
        Self::of(context)
            .expect("SharedAppData.getValue needs a SharedAppData ancestor")
            .get_value(key, init)
    }

    /// Reads a nullable value through the nearest store.
    pub fn get_nullable_value<V: Clone + 'static>(
        context: &BuildContext<'_>,
        key: impl Into<SharedAppDataKey>,
        init: impl FnOnce() -> Option<V>,
    ) -> Option<V> {
        Self::of(context)
            .expect("SharedAppData.getValue needs a SharedAppData ancestor")
            .get_nullable_value(key, init)
    }

    /// Updates the nearest store without making this context a key reader.
    ///
    /// # Panics
    /// Panics without a `SharedAppData` ancestor.
    pub fn set_value<V: PartialEq + 'static>(
        context: &BuildContext<'_>,
        key: impl Into<SharedAppDataKey>,
        value: V,
    ) {
        Self::of(context)
            .expect("SharedAppData.setValue needs a SharedAppData ancestor")
            .set_value(key, value);
    }

    /// Updates a nullable value without making this context a key reader.
    pub fn set_nullable_value<V: PartialEq + 'static>(
        context: &BuildContext<'_>,
        key: impl Into<SharedAppDataKey>,
        value: Option<V>,
    ) {
        Self::of(context)
            .expect("SharedAppData.setValue needs a SharedAppData ancestor")
            .set_nullable_value(key, value);
    }
}

struct SharedAppDataState(Rc<SharedAppDataStore>);

impl RetainedState for SharedAppDataState {
    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
}

impl From<SharedAppData> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: SharedAppData) -> Self {
        Widget::mount_scoped_builder(
            |_| SharedAppDataState(Rc::new(SharedAppDataStore::default())),
            move |state, _| Widget::shared_environment_scope(state.0.clone(), value.child.clone()),
        )
    }
}

/// The data an [`InheritedModel`] provides: Flutter's `InheritedModel`
/// subclass, with its `updateShouldNotify` and
/// `updateShouldNotifyDependent`.
pub trait InheritedModelData: 'static {
    type Aspect: Hash + Eq + Clone + 'static;

    /// Whether this provider supplies an aspect. Unsupported aspects
    /// continue looking at outer model scopes.
    fn is_supported_aspect(&self, _aspect: &Self::Aspect) -> bool {
        true
    }

    /// Whether any dependent might need to rebuild. Include changes to
    /// the set of supported aspects when implementing this method.
    fn update_should_notify(&self, old: &Self) -> bool;

    /// Whether this dependent rebuilds, given the complete set of aspects it
    /// has read. Unconditional dependents bypass this predicate.
    fn update_should_notify_dependent(&self, old: &Self, aspects: &HashSet<Self::Aspect>) -> bool;
}

#[derive(Clone)]
enum ModelInterest<A> {
    Aspects(Rc<HashSet<A>>),
    All,
}

struct ModelDependent<A> {
    interest: ModelInterest<A>,
    source: DependencySource,
}

struct ModelCell<M: InheritedModelData> {
    model: RefCell<Option<Rc<M>>>,
    dependents: RefCell<FastHashMap<ConsumerId, ModelDependent<M::Aspect>>>,
    sweep_at: Cell<usize>,
}

impl<M: InheritedModelData> ModelCell<M> {
    const MIN_SWEEP: usize = 64;

    fn observe(&self, context: &BuildContext<'_>, aspect: Option<&M::Aspect>) {
        let id = context.inherited_dependency_consumer();
        let mut dependents = self.dependents.borrow_mut();
        if let Some(dependent) = dependents.get_mut(&id)
            && dependent.source.subscriber_count() != 0
        {
            match (&mut dependent.interest, aspect) {
                (ModelInterest::All, _) => {}
                (_, None) => dependent.interest = ModelInterest::All,
                (ModelInterest::Aspects(aspects), Some(aspect)) if !aspects.contains(aspect) => {
                    Rc::make_mut(aspects).insert(aspect.clone());
                }
                _ => {}
            }
            return;
        }

        // Models can outlive many replaced children without a value change.
        // Reclaim disconnected records before the map grows unbounded.
        if dependents.len() >= self.sweep_at.get() {
            self.sweep(&mut dependents);
        }
        let source = DependencySource::default();
        context.retain_inherited_source(&source);
        let interest = aspect.map_or(ModelInterest::All, |aspect| {
            ModelInterest::Aspects(Rc::new(HashSet::from([aspect.clone()])))
        });
        dependents.insert(id, ModelDependent { source, interest });
    }

    fn sweep(&self, dependents: &mut FastHashMap<ConsumerId, ModelDependent<M::Aspect>>) {
        dependents.retain(|_, dependent| dependent.source.subscriber_count() != 0);
        self.sweep_at
            .set(Self::MIN_SWEEP.max(dependents.len().saturating_mul(2)));
    }

    fn update(&self, model: Rc<M>) {
        let Some(old) = self.model.replace(Some(model.clone())) else {
            return;
        };
        if Rc::ptr_eq(&old, &model) || !model.update_should_notify(&old) {
            return;
        }

        let subscriptions: Vec<_> = {
            let mut dependents = self.dependents.borrow_mut();
            self.sweep(&mut dependents);
            dependents
                .values()
                .map(|d| (d.interest.clone(), d.source.clone()))
                .collect()
        };
        for (interest, source) in subscriptions {
            if match interest {
                ModelInterest::All => true,
                ModelInterest::Aspects(aspects) => {
                    model.update_should_notify_dependent(&old, &aspects)
                }
            } {
                source.notify();
            }
        }
    }
}

/// Stable provider identity separates topology changes from value changes.
/// One mounted model updates its cell without replacing the inherited scope.
struct ModelScope<M: InheritedModelData> {
    cell: ModelCell<M>,
}

struct ModelState<M: InheritedModelData>(Rc<ModelScope<M>>);

impl<M: InheritedModelData> RetainedState for ModelState<M> {
    const FLUSH_DEPENDENCIES_AFTER_BUILD: bool = true;

    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
}

/// Flutter's `InheritedModel`: provides `model` to descendants, which
/// rebuild only when the aspects they read change.
pub struct InheritedModel<M> {
    model: Rc<M>,
    child: Widget,
}

impl<M: InheritedModelData> InheritedModel<M> {
    #[must_use]
    pub fn new(model: M, child: impl Into<Widget>) -> Self {
        Self {
            model: Rc::new(model),
            child: child.into(),
        }
    }

    /// Looks up the nearest model for an unconditional read. For an aspect
    /// read, visits scopes until one supports it and observes those searched
    /// on the way. If none supports it, returns the last available model.
    #[must_use]
    pub fn inherit_from(context: &BuildContext<'_>, aspect: Option<M::Aspect>) -> Option<Rc<M>> {
        let mut selected = None;
        context.visit_inherited_scopes::<ModelScope<M>>(|scope, track| {
            let cell = &scope.cell;
            let Some(model) = cell.model.borrow().clone() else {
                return true;
            };
            track();
            cell.observe(context, aspect.as_ref());
            let supported = aspect
                .as_ref()
                .is_none_or(|aspect| model.is_supported_aspect(aspect));
            selected = Some(model);
            !supported
        });
        if selected.is_none() {
            let _ = context.depend_on_shared::<ModelScope<M>>();
        }
        selected
    }
}

impl<M: InheritedModelData> From<InheritedModel<M>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: InheritedModel<M>) -> Self {
        Widget::mount_scoped_builder(
            |_| {
                ModelState::<M>(Rc::new(ModelScope {
                    cell: ModelCell {
                        model: RefCell::new(None),
                        dependents: RefCell::default(),
                        sweep_at: Cell::new(ModelCell::<M>::MIN_SWEEP),
                    },
                }))
            },
            move |state, _| {
                state.0.cell.update(value.model.clone());
                Widget::shared_environment_scope(state.0.clone(), value.child.clone())
            },
        )
    }
}

struct InheritedNotifierScope<N> {
    notifier: Option<N>,
    track: Option<fn(&N)>,
}

struct AbsentRawNotifier<N>(std::marker::PhantomData<fn() -> N>);

/// Flutter's `InheritedNotifier`: publishes a notifier and tracks reads
/// by the descendants that obtained it. A listening scope can present an
/// absent notifier without revealing a more distant one of the same type.
#[derive(Clone)]
pub struct InheritedNotifier<N> {
    notifier: Option<N>,
    track: Option<fn(&N)>,
    child: Widget,
}

impl<N: Clone + 'static> InheritedNotifier<N> {
    /// Publishes a handle without subscribing on lookup. Reactive reads on
    /// the handle itself can still register their own dependencies.
    #[must_use]
    pub fn new(notifier: N, child: impl Into<Widget>) -> Self {
        Self {
            notifier: Some(notifier),
            track: None,
            child: child.into(),
        }
    }

    /// Publishes an optional listenable. A descendant that uses [`Self::of`]
    /// rebuilds when it notifies, even if it never reads the notifier's value.
    #[must_use]
    pub fn listening(notifier: Option<N>, child: impl Into<Widget>) -> Self
    where
        N: crate::Listenable,
    {
        Self {
            notifier,
            track: Some(<N as crate::Listenable>::track),
            child: child.into(),
        }
    }

    /// Gets the nearest notifier, subscribing to its scope and, when
    /// configured with [`Self::listening`], to its notifications.
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> Option<N> {
        match context.depend_on_shared::<InheritedNotifierScope<N>>() {
            Some(scope) => {
                let notifier = scope.notifier.as_ref()?;
                if let Some(track) = scope.track {
                    track(notifier);
                }
                Some(notifier.clone())
            }
            None => context.depend_on::<N>(),
        }
    }

    /// Gets the nearest notifier without subscribing to either its scope or
    /// its notifications.
    #[must_use]
    pub fn get(context: &BuildContext<'_>) -> Option<N> {
        match context.find_shared::<InheritedNotifierScope<N>>() {
            Some(scope) => scope.notifier.clone(),
            None => context.find::<N>(),
        }
    }
}

impl<N: Clone + 'static> From<InheritedNotifier<N>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: InheritedNotifier<N>) -> Self {
        let child = if let Some(notifier) = value.notifier.clone() {
            // Keep the earlier direct typed environment lookup available.
            Widget::environment_scope(notifier, value.child)
        } else {
            Widget::environment_scope(
                AbsentRawNotifier::<N>(std::marker::PhantomData),
                value.child,
            )
        };
        Widget::environment_scope(
            InheritedNotifierScope {
                notifier: value.notifier,
                track: value.track,
            },
            child,
        )
    }
}

pub(crate) type ThemeWrapper = Rc<dyn Fn(Widget) -> Widget>;

/// How [`InheritedTheme::capture`] takes a snapshot of a published theme.
pub(crate) struct ThemeCapture {
    pub(crate) theme_type: TypeId,
    /// Publishes the theme around another widget. It holds the values alone,
    /// not the widgets below the scope they came from.
    pub(crate) snapshot: fn(&InheritedScopeValue) -> ThemeWrapper,
}

/// Design-system-independent inherited themes. Capturing takes a snapshot
/// from the source subtree; it does not move or subscribe to that subtree.
pub struct InheritedTheme;

impl InheritedTheme {
    /// Publishes a custom theme value and makes it eligible for capture.
    /// Unmarked inherited values are not captured.
    #[must_use]
    pub fn scope<T: Any + Clone>(value: T, child: impl Into<Widget>) -> Widget {
        Self::shared_scope(Rc::new(value), child.into())
    }

    fn shared_scope<T: Any + Clone>(value: Rc<T>, child: Widget) -> Widget {
        let capture = const {
            &ThemeCapture {
                theme_type: TypeId::of::<T>(),
                snapshot: |scope| {
                    let value = scope.shared_value::<T>().expect("the captured theme");
                    Rc::new(move |child| Self::shared_scope(value.clone(), child))
                },
            }
        };
        Widget::scope_value(
            InheritedScopeValue::from_shared(value).captured_by(capture),
            child,
        )
    }

    /// Captures only the nearest marked ancestor of each theme type.
    #[must_use]
    pub fn capture(context: &BuildContext<'_>) -> CapturedThemes {
        let mut seen = HashSet::new();
        let mut wrappers = Vec::new();
        context.visit_ancestor_elements(|_, ancestor| {
            for scope in ancestor.published_values() {
                if let Some(theme) = scope.theme_capture
                    && seen.insert(theme.theme_type)
                {
                    wrappers.push((theme.snapshot)(scope));
                }
            }
            true
        });
        wrappers.reverse();
        CapturedThemes { wrappers }
    }

    /// Captures the source themes and wraps content to be mounted elsewhere.
    #[must_use]
    pub fn capture_all(context: &BuildContext<'_>, child: impl Into<Widget>) -> Widget {
        Self::capture(context).wrap(child)
    }
}

/// Flutter's `CapturedThemes` (`InheritedTheme.capture`): inherited values
/// read at one place in the tree and re-published around a widget built
/// elsewhere, such as a dialog or menu shown in another overlay.
///
/// Use [`InheritedTheme::capture`] for marked scopes or [`Self::capture`]
/// to add a selected inherited value to an explicit snapshot.
#[derive(Clone, Default)]
pub struct CapturedThemes {
    wrappers: Vec<ThemeWrapper>,
}

impl fmt::Debug for CapturedThemes {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CapturedThemes")
            .field("captured", &self.wrappers.len())
            .finish()
    }
}

impl CapturedThemes {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Captures the nearest `T` above `context`, if any.
    #[must_use]
    pub fn capture<T: Any + Clone>(mut self, context: &BuildContext<'_>) -> Self {
        if let Some(value) = context.find::<T>() {
            self.wrappers.push(Rc::new(move |child| {
                Widget::environment_scope(value.clone(), child)
            }));
        }
        self
    }

    /// The number of captured values.
    #[must_use]
    pub fn len(&self) -> usize {
        self.wrappers.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.wrappers.is_empty()
    }

    /// `CapturedThemes.wrap`: publishes every captured value around `child`,
    /// the first captured outermost.
    #[must_use]
    pub fn wrap(&self, child: impl Into<Widget>) -> Widget {
        self.wrappers
            .iter()
            .rev()
            .fold(child.into(), |child, wrap| wrap(child))
    }
}
