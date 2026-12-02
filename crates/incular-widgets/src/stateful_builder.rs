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

/// An update was attempted after the StatefulBuilder instance was disposed.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error(
    "StateSetter called after its StatefulBuilder was disposed. An asynchronous task may finish after unmount; after an await, check is_mounted() before updating or cancel the task."
)]
pub struct StateSetterUnmounted;

impl StateSetter {
    /// Whether this handle still refers to its original mounted builder.
    #[must_use]
    pub fn is_mounted(&self) -> bool {
        self.0.upgrade().is_some_and(|state| state.mounted.get())
    }

    /// Runs an update synchronously and requests a rebuild of this builder.
    ///
    /// Returns false without running the update when the builder is no
    /// longer mounted. Store mutable values outside the build callback so
    /// they survive the rebuild.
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

    /// Runs an update if the original builder is live. Otherwise returns a
    /// lifecycle error without executing the closure or scheduling a rebuild.
    pub fn try_set_state(&self, update: impl FnOnce()) -> Result<(), StateSetterUnmounted> {
        let state = self.0.upgrade().filter(|state| state.mounted.get())
            .ok_or(StateSetterUnmounted)?;
        update();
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
    fn from(value: StatefulBuilder) -> Self {
        Widget::mount_scoped_builder(
            |_| StatefulBuilderState {
                changes: DependencySource::default(),
                mounted: Cell::new(true),
                building: Cell::new(false),
            },
            move |state, context| {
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

struct MountedValue<T>(T);

impl<T: 'static> RetainedState for MountedValue<T> {
    const REBUILD_ON_REACTIVATION: bool = true;

    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}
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
        &self.0.0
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
        Self::mount_scoped_builder(
            move |_| MountedValue(init()),
            move |value, context| build(&value.0, context),
        )
    }
}
