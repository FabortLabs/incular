//! Immutable property descriptors and per-render dependency reads.

use incular_core::reactivity::{DependencySource, ReactiveCell};
use std::{fmt, rc::Rc};

/// A fixed value or a signal sampled directly by a retained render object.
///
/// Pass a signal by value or by reference to a bound constructor. Neither
/// conversion reads the value into a widget builder. Each mount tracks its
/// own render dependency, so sharing a descriptor never shares dirty state.
/// Use a normal tracked signal read instead to change the widget hierarchy.
#[derive(Clone)]
pub struct Property<T>(Input<T>);

#[derive(Clone)]
enum Input<T> {
    Fixed(T),
    Cell(Rc<dyn AsRef<ReactiveCell<T>>>),
    Projected(Rc<Projection<T>>),
}

struct Projection<T> {
    source: DependencySource,
    read: Box<dyn Fn() -> T>,
}

impl<T> From<T> for Property<T> {
    fn from(value: T) -> Self {
        Self::fixed(value)
    }
}

impl<T> Property<T> {
    pub(crate) const fn fixed(value: T) -> Self {
        Self(Input::Fixed(value))
    }

    /// Adapts a shared owner that always returns the same cell and notifies
    /// its source after releasing a write borrow.
    #[must_use]
    pub fn live(owner: Rc<dyn AsRef<ReactiveCell<T>>>) -> Self {
        Self(Input::Cell(owner))
    }

    pub(crate) fn source(&self) -> Option<&DependencySource> {
        match &self.0 {
            Input::Fixed(_) => None,
            Input::Cell(owner) => Some(owner.as_ref().as_ref().source()),
            Input::Projected(projection) => Some(&projection.source),
        }
    }
}

impl<T: Copy> Property<T> {
    /// Reads the latest value without subscribing a surrounding builder.
    #[must_use]
    pub fn current(&self) -> T {
        match &self.0 {
            Input::Fixed(value) => *value,
            Input::Cell(owner) => *owner.as_ref().as_ref().borrow(),
            Input::Projected(projection) => (projection.read)(),
        }
    }

    // Only call inside the element's render context, not during descriptor
    // creation, validation, inspection, or semantic traversal.
    pub(crate) fn resolve(&self) -> T {
        if let Some(source) = self.source() {
            source.track();
        }
        self.current()
    }

    // Internal pure unit conversions. A projection owns no subscription:
    // its original source is tracked directly by each mounted consumer.
    pub(crate) fn project<U: 'static>(self, convert: fn(T) -> U) -> Property<U>
    where
        T: 'static,
    {
        match self.source().cloned() {
            None => convert(self.current()).into(),
            Some(source) => Property(Input::Projected(Rc::new(Projection {
                source,
                read: Box::new(move || convert(self.current())),
            }))),
        }
    }
}

impl<T: PartialEq> PartialEq for Property<T> {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Input::Fixed(a), Input::Fixed(b)) => a == b,
            (Input::Cell(a), Input::Cell(b)) => Rc::ptr_eq(a, b),
            (Input::Projected(a), Input::Projected(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl<T: Copy + fmt::Debug> fmt::Debug for Property<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.current().fmt(f)
    }
}
