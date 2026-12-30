//! Flutter's inline stateful builder, with a mount-scoped invalidation handle.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use incular_core::reactivity::DependencySource;

use crate::{BuildContext, Widget, tree::RetainedState};

pub(crate) struct StatefulBuilderState {
    changes: DependencySource,
    mounted: Cell<bool>,
    building: Cell<bool>,
    #[cfg(debug_assertions)]
    location: std::cell::OnceCell<crate::tree::build_invalidation::SetterBuildLocation>,
}

struct ActiveBuild<'a>(&'a Cell<bool>, bool);

impl<'a> ActiveBuild<'a> {
    fn enter(flag: &'a Cell<bool>) -> Self {
        Self(flag, flag.replace(true))
    }
}

impl Drop for ActiveBuild<'_> {
    fn drop(&mut self) {
        self.0.set(self.1);
    }
}

impl RetainedState for StatefulBuilderState {
    const DISPOSE_ON_UNMOUNT: bool = true;
    const REBUILD_ON_REACTIVATION: bool = true;

    fn dispose(&self) {
        self.mounted.set(false);
    }

    // Invalidation tracks the stable dependency source, not the descriptor's
    // layout revision. A retained replacement keeps existing setters live.
    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}
}

/// An update handle for one mounted [`StatefulBuilder`] instance.
///
/// A setter is supplied to the mounted builder callback; it cannot be
/// constructed before a builder is mounted.
///
/// ```compile_fail,E0277
/// use incular_widgets::StateSetter;
/// let _: StateSetter = Default::default();
/// ```
///
/// Cloning the handle does not keep the mounted builder alive.
#[derive(Clone)]
pub struct StateSetter(Weak<StatefulBuilderState>);

/// A mounted state setter failed to request a rebuild.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum StateSetterError {
    /// The update closure did not run because its original state was disposed.
    #[error(
        "StateSetter called after its StatefulBuilder was disposed. An asynchronous task may finish after unmount; after an await, check is_mounted() before updating or cancel the task."
    )]
    Unmounted,

    /// The closure ran, but in a debug build only the active builder and
    /// its descendants may request another build on that tree.
    #[error(
        "StateSetter called during build. Only the active builder or its descendants may request a rebuild. The state update ran, but did not schedule a rebuild."
    )]
    DuringBuild,

    /// The closure ran, but a retained disposal callback was holding the
    /// tree's lifecycle lock in this debug build.
    #[error(
        "StateSetter called while the widget tree was locked for disposal. The state update ran, but did not schedule a rebuild."
    )]
    DuringDisposal,
}

impl StateSetter {
    /// Whether this handle still refers to its original mounted builder.
    #[must_use]
    pub fn is_mounted(&self) -> bool {
        self.0.upgrade().is_some_and(|state| state.mounted.get())
    }

    /// Runs an update synchronously and requests a rebuild of this builder.
    ///
    /// Returns false without running the update when the builder is no
    /// longer mounted. In debug builds an unrelated build or a disposal
    /// callback may prevent scheduling after the closure runs. See
    /// [`Self::try_set_state`] to
    /// distinguish these outcomes.
    ///
    /// The callback returns unit. Await any asynchronous work before
    /// invoking the setter, then check whether it is still mounted.
    ///
    /// ```compile_fail,E0308
    /// use incular_widgets::StateSetter;
    /// fn update(setter: &StateSetter) {
    ///     setter.set_state(|| async {});
    /// }
    /// ```
    ///
    /// ```compile_fail,E0308
    /// use incular_widgets::StateSetter;
    /// fn update(setter: &StateSetter) {
    ///     setter.set_state(|| 1);
    /// }
    /// ```
    pub fn set_state(&self, update: impl FnOnce()) -> bool {
        self.try_set_state(update).is_ok()
    }

    /// Runs the update for the live builder, then requests a rebuild.
    /// Unmounted setters run no user code. In debug builds, updating an
    /// ancestor or unrelated element during a build runs the closure
    /// but returns [`StateSetterError::DuringBuild`] without invalidating it.
    /// A disposal callback on that tree similarly rejects invalidation
    /// with [`StateSetterError::DuringDisposal`].
    pub fn try_set_state(&self, update: impl FnOnce()) -> Result<(), StateSetterError> {
        let state = self
            .0
            .upgrade()
            .filter(|state| state.mounted.get())
            .ok_or(StateSetterError::Unmounted)?;
        update();
        #[cfg(debug_assertions)]
        if let Some(error) = state
            .location
            .get()
            .and_then(|location| location.rejection())
        {
            return Err(error);
        }
        if !state.building.get() {
            state.changes.notify();
        }
        Ok(())
    }
}

type Build = dyn for<'a> Fn(&BuildContext<'a>, StateSetter) -> Widget;

/// Builds a subtree with a local update handle, without introducing a
/// separate widget implementation. Only the mounted builder that issued the
/// handle is invalidated when [`StateSetter::set_state`] runs.
#[derive(Clone)]
pub struct StatefulBuilder(Rc<Build>);

impl StatefulBuilder {
    /// Creates an inline builder that rebuilds in response to its setter,
    /// parent updates, and inherited dependencies read while building.
    #[must_use]
    pub fn new(
        builder: impl for<'a> Fn(&BuildContext<'a>, StateSetter) -> Widget + 'static,
    ) -> Self {
        Self(Rc::new(builder))
    }
}

impl From<StatefulBuilder> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: StatefulBuilder) -> Self {
        Widget::mount_scoped_builder(
            |_| StatefulBuilderState {
                changes: DependencySource::default(),
                mounted: Cell::new(true),
                building: Cell::new(false),
                #[cfg(debug_assertions)]
                location: std::cell::OnceCell::new(),
            },
            move |state, context| {
                #[cfg(debug_assertions)]
                if state.location.get().is_none()
                    && let Some(location) = context.setter_build_location()
                {
                    let _ = state.location.set(location);
                }
                state.changes.track();
                // A synchronous self update can affect this very build.
                // Flutter already considers the element dirty until the
                // callback returns; do not enqueue a second build for it.
                let _active = ActiveBuild::enter(&state.building);
                (value.0)(context, StateSetter(Rc::downgrade(state)))
            },
        )
    }
}

pub(crate) type DependencyEffectCallback = dyn for<'a> Fn(&BuildContext<'a>);

/// Runs a callback when a mounted widget first resolves its dependencies and
/// whenever a dependency it read changes. A retained move also invokes the
/// effect if it subscribed to a dependency, even when a requested scope was
/// missing. Non-subscribing lookup and ordinary layout do not trigger it.
#[derive(Clone)]
pub struct DependencyEffect {
    callback: Rc<DependencyEffectCallback>,
    child: Widget,
}

impl DependencyEffect {
    #[must_use]
    pub fn new(
        child: impl Into<Widget>,
        callback: impl for<'a> Fn(&BuildContext<'a>) + 'static,
    ) -> Self {
        Self {
            callback: Rc::new(callback),
            child: child.into(),
        }
    }
}

impl From<DependencyEffect> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(effect: DependencyEffect) -> Self {
        Widget::environment_scope(effect.callback, effect.child)
    }
}

type MountedCallback = Rc<dyn Fn(bool)>;

struct ObservedMount(RefCell<Option<MountedCallback>>);

impl ObservedMount {
    fn finish(&self) {
        let observer = self.0.borrow_mut().take();
        if let Some(observer) = observer {
            observer(false);
        }
    }
}

impl RetainedState for ObservedMount {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn dispose(&self) {
        self.finish();
    }

    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}
}

impl Drop for ObservedMount {
    fn drop(&mut self) {
        self.finish();
    }
}

impl Widget {
    /// Observes actual mount and unmount of this retained declaration.
    /// Used by state handles that can exist before any element is mounted.
    #[doc(hidden)]
    #[must_use]
    pub fn observe_retained_mount(self, observer: impl Fn(bool) + 'static) -> Self {
        let observer: MountedCallback = Rc::new(observer);
        Self::mount_scoped_builder(
            move |_| {
                let mounted = ObservedMount(RefCell::new(Some(observer.clone())));
                observer(true);
                mounted
            },
            move |_, _| self.clone(),
        )
    }
}

struct MountedValue<T> {
    value: T,
    hooks: Option<Rc<MountedValueHooks<T>>>,
    attached: Cell<bool>,
}

struct MountedValueHooks<T> {
    deactivate: fn(&T),
    activate: Option<fn(&T)>,
}

impl<T: 'static> RetainedState for MountedValue<T> {
    const HAS_ATTACHMENT_HOOK: bool = true;
    const REBUILD_ON_REACTIVATION: bool = true;

    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}

    fn attachment_changed(&self, attached: bool) {
        if let Some(hooks) = &self.hooks
            && self.attached.replace(attached) != attached
        {
            let callback = if attached {
                hooks.activate
            } else {
                Some(hooks.deactivate)
            };
            if let Some(callback) = callback {
                callback(&self.value);
            }
        }
    }
}

/// A typed handle to one mounted widget's application-owned state.
/// Cloning the handle preserves identity; inspecting it does not subscribe
/// or rebuild the widget.
pub struct MountedState<T>(Rc<MountedValue<T>>);

impl<T> Clone for MountedState<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> MountedState<T> {
    #[must_use]
    pub fn value(&self) -> &T {
        &self.0.value
    }

    #[must_use]
    pub fn same_state(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Widget {
    pub(crate) fn mounted_state<T: 'static>(&self) -> Option<MountedState<T>> {
        let crate::tree::WidgetKind::LayoutBuilder {
            retained: Some(slot),
            ..
        } = self.kind()
        else {
            return None;
        };
        slot.mounted::<MountedValue<T>>().map(MountedState)
    }

    /// Allocates one value for this retained element, not for the reusable
    /// declaration. A compatible update may replace the builder without
    /// replacing its value.
    #[doc(hidden)]
    #[must_use]
    pub fn with_mounted_value<T: 'static>(
        init: impl Fn() -> T + 'static,
        build: impl for<'a> Fn(&T, &BuildContext<'a>) -> Self + 'static,
    ) -> Self {
        Self::mounted_value_builder(init, build, None, None)
    }

    /// Allocates retained state and calls `deactivate` when its element
    /// detaches, whether it is reparented in the same frame or removed.
    /// The callback receives the live value, not an ancestor lookup
    /// context. It can be called repeatedly across distinct attachments;
    /// it is not a final destructor.
    #[must_use]
    pub fn with_mounted_value_and_deactivate<T: 'static>(
        init: impl Fn() -> T + 'static,
        build: impl for<'a> Fn(&T, &BuildContext<'a>) -> Self + 'static,
        deactivate: fn(&T),
    ) -> Self {
        Self::mounted_value_builder(init, build, Some(deactivate), None)
    }

    /// Allocates a retained value with callbacks around attachment changes.
    /// `activate` runs when the same element is adopted by a new parent, before
    /// its next build. It does not run on first mount. `deactivate` runs both for
    /// a move and for final detachment. Neither callback gets an ancestor
    /// lookup context; do lookups in the builder after reattachment.
    /// These callbacks belong to the mounted value and remain the same
    /// when a compatible descriptor replaces its builder.
    #[must_use]
    pub fn with_mounted_value_lifecycle<T: 'static>(
        init: impl Fn() -> T + 'static,
        build: impl for<'a> Fn(&T, &BuildContext<'a>) -> Self + 'static,
        deactivate: fn(&T),
        activate: fn(&T),
    ) -> Self {
        Self::mounted_value_builder(init, build, Some(deactivate), Some(activate))
    }

    fn mounted_value_builder<T: 'static>(
        init: impl Fn() -> T + 'static,
        build: impl for<'a> Fn(&T, &BuildContext<'a>) -> Self + 'static,
        deactivate: Option<fn(&T)>,
        activate: Option<fn(&T)>,
    ) -> Self {
        let hooks = deactivate.map(|deactivate| {
            Rc::new(MountedValueHooks {
                deactivate,
                activate,
            })
        });
        Self::mount_scoped_builder(
            move |_| MountedValue {
                value: init(),
                hooks: hooks.clone(),
                attached: Cell::new(true),
            },
            move |value, context| build(&value.value, context),
        )
    }
}
