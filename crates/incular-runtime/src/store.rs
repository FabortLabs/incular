//! Application state shared by a widget subtree, with one signal per field.

use std::{any::type_name, fmt, ops::Deref, rc::Rc};

use incular_widgets::{BuildContext, Widget};

/// A struct whose fields a [`Store`] keeps in signals. Implement it with
/// `#[derive(Store)]` from the `incular` facade.
pub trait StoreState: Sized + 'static {
    /// The same fields, each in a [`Signal`](crate::Signal).
    type Signals: 'static;

    #[doc(hidden)]
    fn into_signals(self) -> Self::Signals;
    /// Copies every field, with tracked reads.
    #[doc(hidden)]
    fn read(signals: &Self::Signals) -> Self;
    /// Sets every field, and returns whether any changed.
    #[doc(hidden)]
    fn write(self, signals: &Self::Signals) -> bool;
    /// `self` with each field that differs between `before` and `after`, from
    /// `after`.
    #[doc(hidden)]
    fn with_changes(self, before: &Self, after: Self) -> Self;
}

/// Application state with a [`Signal`](crate::Signal) for each field of `T`.
///
/// A store dereferences to its signals, so `cart.items.get()` reads one field
/// and subscribes the running build to that field alone. Writing another field
/// does not rebuild it.
///
/// Clones are cheap and share the state. Capture one in a callback, or put it
/// above a subtree with [`Store::provide`] and read it back with [`Store::of`].
/// The state lives until the last clone and the last provider are gone. Like a
/// signal, a store stays on the UI thread.
///
/// Two stores are equal if they share the state, whatever its values are. So a
/// store can be a field of another, such as `rows: Vec<Store<Row>>`, where a
/// change in one row rebuilds only the readers of that row.
pub struct Store<T: StoreState>(Rc<T::Signals>);

impl<T: StoreState> Store<T> {
    /// Creates the state. Do this once, outside the builders that read it.
    #[must_use]
    pub fn new(state: T) -> Self {
        Self(Rc::new(state.into_signals()))
    }

    /// Makes the store available to every builder in `child`, through
    /// [`Store::of`]. The nearest store of a type wins, and stores of
    /// different types nest. Another window needs its own call, with a clone.
    #[must_use]
    pub fn provide(&self, child: impl Into<Widget>) -> Widget {
        incular_widgets::internal::shared_environment_scope(self.0.clone(), child.into())
    }

    /// The nearest store of `T` above this builder. This subscribes to none of
    /// the fields; the build runs again only if another store is provided.
    ///
    /// # Panics
    ///
    /// Panics if no ancestor provides one. Use [`Store::maybe_of`] where the
    /// store is optional.
    #[must_use]
    #[track_caller]
    pub fn of(context: &BuildContext<'_>) -> Self {
        Self::maybe_of(context).unwrap_or_else(|| {
            let state = type_name::<T>();
            panic!(
                "no Store<{state}> above this builder: wrap an ancestor in \
                 `store.provide(child)`, outside the navigator if several routes use it"
            )
        })
    }

    /// [`Store::of`], or `None` if no ancestor provides a store of `T`.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<Self> {
        context.depend_on_shared::<T::Signals>().map(Self)
    }

    /// Copies the whole state. Inside a build, memo or effect this subscribes
    /// to every field, so read single fields where only those matter.
    #[must_use]
    pub fn get(&self) -> T {
        T::read(&self.0)
    }

    /// Replaces the whole state, for example to reset it. Only readers of
    /// fields that differ rebuild. Returns whether any field did.
    pub fn set(&self, state: T) -> bool {
        state.write(&self.0)
    }
}

impl<T: StoreState> Clone for Store<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: StoreState> PartialEq for Store<T> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl<T: StoreState> Eq for Store<T> {}

impl<T: StoreState> Deref for Store<T> {
    type Target = T::Signals;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T: StoreState + Default> Default for Store<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T: StoreState> fmt::Debug for Store<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Printing the fields would subscribe the running build to them.
        write!(formatter, "Store<{}>", type_name::<T>())
    }
}
