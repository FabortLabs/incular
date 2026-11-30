use std::{any::Any, cell::Cell, rc::Rc};

use incular_widgets::Widget;

use crate::Route;

/// The explicit lifecycle of an installed route, separate from Navigator
/// observers and from a route widget's own mount/unmount lifecycle.
pub enum RouteLifecycle<'a> {
    /// The route's history entry has been installed.
    Installed,
    /// The route was added as part of the initial history.
    Added,
    /// The route was pushed through imperative navigation.
    Pushed,
    /// The route replaced another live route at its position.
    Replaced(&'a Route),
    /// An accepted pop attempt. Local history may consume the attempt
    /// without removing the actual route or completing its result.
    Popped {
        result: Option<&'a dyn Any>,
        handled_locally: bool,
    },
    /// The route has retired and no mounted presenter still owns its visual.
    Disposed,
}

type Observer = dyn for<'a> Fn(RouteLifecycle<'a>);

#[derive(Clone)]
pub(crate) struct RouteLifecycleBinding(Rc<Binding>);

struct Binding {
    observer: Rc<Observer>,
    mounted: Cell<usize>,
    retired: Cell<bool>,
    disposed: Cell<bool>,
}

impl RouteLifecycleBinding {
    pub(crate) fn new(observer: impl for<'a> Fn(RouteLifecycle<'a>) + 'static) -> Self {
        Self::with_observer(Rc::new(observer))
    }

    fn with_observer(observer: Rc<Observer>) -> Self {
        Self(Rc::new(Binding {
            observer,
            mounted: Cell::new(0),
            retired: Cell::new(false),
            disposed: Cell::new(false),
        }))
    }

    pub(crate) fn new_installation(&self) -> Self {
        Self::with_observer(self.0.observer.clone())
    }

    pub(crate) fn notify(&self, event: RouteLifecycle<'_>) {
        (self.0.observer)(event);
    }

    pub(crate) fn retire(&self) {
        self.0.retired.set(true);
        self.maybe_dispose();
    }

    fn maybe_dispose(&self) {
        if self.0.retired.get() && self.0.mounted.get() == 0 && !self.0.disposed.replace(true) {
            self.notify(RouteLifecycle::Disposed);
        }
    }

    pub(crate) fn observe_widget(&self, content: Widget) -> Widget {
        let binding = self.clone();
        content.observe_retained_mount(move |mounted| {
            let count = binding.0.mounted.get();
            if mounted {
                binding
                    .0
                    .mounted
                    .set(count.checked_add(1).expect("route visual count exhausted"));
            } else {
                binding.0.mounted.set(
                    count
                        .checked_sub(1)
                        .expect("unbalanced route visual unmount"),
                );
                binding.maybe_dispose();
            }
        })
    }
}
