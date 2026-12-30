//! Globally keyed, application-owned state exposed from a retained widget.

use std::marker::PhantomData;

use crate::{
    BuildContext, GlobalKey, GlobalObjectKey, MountedState, Widget,
    internal::{Key, WidgetTree},
};

/// A stateful widget that can be mounted only once per widget tree.
///
/// Its global key retains the same typed state across a same-frame
/// reparent. The declaration is reusable and does not own live state.
pub struct UniqueWidget<T> {
    key: GlobalKey,
    widget: Widget,
    state: PhantomData<fn() -> T>,
}

impl<T> Clone for UniqueWidget<T> {
    fn clone(&self) -> Self {
        Self {
            key: self.key,
            widget: self.widget.clone(),
            state: PhantomData,
        }
    }
}

impl<T: 'static> UniqueWidget<T> {
    /// Creates a unique widget with a required global identity, a
    /// per-mount state factory, and a retained builder.
    #[must_use]
    pub fn new(
        key: GlobalKey,
        create_state: impl Fn() -> T + 'static,
        build: impl for<'a> Fn(&T, &BuildContext<'a>) -> Widget + 'static,
    ) -> Self {
        Self::from_global_key(key.into(), create_state, build)
    }

    /// Uses an object-backed global identity and keeps that object alive.
    #[must_use]
    pub fn new_with_object_key(
        key: GlobalObjectKey,
        create_state: impl Fn() -> T + 'static,
        build: impl for<'a> Fn(&T, &BuildContext<'a>) -> Widget + 'static,
    ) -> Self {
        Self::from_global_key(key.into(), create_state, build)
    }

    fn from_global_key(
        key: Key,
        create_state: impl Fn() -> T + 'static,
        build: impl for<'a> Fn(&T, &BuildContext<'a>) -> Widget + 'static,
    ) -> Self {
        Self {
            key: key
                .global_identity()
                .expect("unique widgets require a global key"),
            widget: Widget::with_mounted_value(create_state, build).with_key(key),
            state: PhantomData,
        }
    }

    /// The global identity used when inflating this declaration.
    #[must_use]
    pub const fn key(&self) -> GlobalKey {
        self.key
    }

    /// Looks up live state in the given tree, without building or
    /// subscribing. An absent key or a different mounted state type
    /// returns `None`. Separate trees never share mounted state.
    #[must_use]
    pub fn current_state(&self, tree: &WidgetTree) -> Option<MountedState<T>> {
        tree.mounted_state_for_global_key(self.key)
    }
}

impl<T> From<UniqueWidget<T>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: UniqueWidget<T>) -> Self {
        value.widget
    }
}
