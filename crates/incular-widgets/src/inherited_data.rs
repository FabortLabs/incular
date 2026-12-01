//! Flutter's `SharedAppData` (`widgets/shared_app_data.dart`) and
//! `InheritedModel` (`widgets/inherited_model.dart`): inherited values whose
//! dependents rebuild only for the keys or aspects they read.

use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    fmt,
    hash::Hash,
    rc::Rc,
};

use incular_core::reactivity::DependencySource;

use crate::tree::RetainedState;
use crate::{BuildContext, Widget};

/// A [`SharedAppData`] key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SharedAppDataKey(Rc<str>);

impl From<&str> for SharedAppDataKey {
    fn from(value: &str) -> Self {
        Self(value.into())
    }
}

impl From<String> for SharedAppDataKey {
    fn from(value: String) -> Self {
        Self(value.into())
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
        let key = key.into();
        let stored = {
            let mut entries = self.entries.borrow_mut();
            let entry = entries.entry(key.clone()).or_default();
            entry.changes.track();
            entry.value.clone()
        };
        // `init` runs without a borrow, so it may use the store itself.
        let value = stored.unwrap_or_else(|| {
            let value: Rc<dyn Any> = Rc::new(init());
            if let Some(entry) = self.entries.borrow_mut().get_mut(&key) {
                entry.value.get_or_insert_with(|| value.clone());
            }
            value
        });
        value
            .downcast_ref::<V>()
            .unwrap_or_else(|| panic!("SharedAppData value for {key:?} has another type"))
            .clone()
    }

    /// `SharedAppData.setValue`: stores `value` and rebuilds the builds that
    /// read `key`, unless it equals the stored value.
    pub fn set_value<V: PartialEq + 'static>(&self, key: impl Into<SharedAppDataKey>, value: V) {
        let changes = {
            let mut entries = self.entries.borrow_mut();
            let entry = entries.entry(key.into()).or_default();
            if entry
                .value
                .as_ref()
                .and_then(|current| current.downcast_ref::<V>())
                .is_some_and(|current| *current == value)
            {
                return;
            }
            entry.value = Some(Rc::new(value));
            entry.changes.clone()
        };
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
}

struct SharedAppDataState(Rc<SharedAppDataStore>);

impl RetainedState for SharedAppDataState {
    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
}

impl From<SharedAppData> for Widget {
    fn from(value: SharedAppData) -> Self {
        Widget::retained_builder(
            |_| SharedAppDataState(Rc::new(SharedAppDataStore::default())),
            move |state, _, _| {
                Widget::shared_environment_scope(state.0.clone(), value.child.clone())
            },
            false,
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

    /// Whether a dependent on `aspects` rebuilds. Each aspect a dependent
    /// reads is asked about on its own, so a dependent rebuilds when any of
    /// its aspects needs it.
    fn update_should_notify_dependent(&self, old: &Self, aspects: &HashSet<Self::Aspect>) -> bool;
}

struct ModelCell<M: InheritedModelData> {
    model: RefCell<Option<Rc<M>>>,
    /// Dependents that read no aspect.
    all: DependencySource,
    aspects: RefCell<HashMap<M::Aspect, DependencySource>>,
}

impl<M: InheritedModelData> ModelCell<M> {
    fn update(&self, model: Rc<M>) {
        let Some(old) = self.model.replace(Some(model.clone())) else {
            return;
        };
        if Rc::ptr_eq(&old, &model) || !model.update_should_notify(&old) {
            return;
        }
        self.all.notify();
        let aspects: Vec<_> = self
            .aspects
            .borrow()
            .iter()
            .map(|(aspect, source)| (aspect.clone(), source.clone()))
            .collect();
        for (aspect, source) in aspects {
            if model.update_should_notify_dependent(&old, &HashSet::from([aspect])) {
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
            let supported = if let Some(aspect) = aspect.as_ref() {
                cell.aspects
                    .borrow_mut()
                    .entry(aspect.clone())
                    .or_default()
                    .track();
                model.is_supported_aspect(aspect)
            } else {
                cell.all.track();
                true
            };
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
    fn from(value: InheritedModel<M>) -> Self {
        Widget::mount_scoped_builder(
            |_| {
                ModelState::<M>(Rc::new(ModelScope {
                    cell: ModelCell {
                        model: RefCell::new(None),
                        all: DependencySource::default(),
                        aspects: RefCell::new(HashMap::new()),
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

type ThemeWrapper = Rc<dyn Fn(Widget) -> Widget>;

/// Flutter's `CapturedThemes` (`InheritedTheme.capture`): inherited values
/// read at one place in the tree and re-published around a widget built
/// elsewhere, such as a dialog or menu shown in another overlay.
///
/// Flutter discovers every `InheritedTheme` above the context; Incular names
/// the captured types with [`Self::capture`].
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
