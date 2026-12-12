use std::{any::Any, cell::Cell, rc::Rc};

use incular_widgets::Widget;

use crate::{
    Route, RouteResult,
    navigator::{deliver_isolated, resume_isolated},
};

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

/// A notification that a retired route no longer owns any presented widget.
/// Unlike the pop result, this waits for the exit transition and unmount.
/// Every waiter, including one attached after disposal, can complete.
#[derive(Clone)]
pub struct RoutePresentationCompletion(RouteResult<()>);

impl RoutePresentationCompletion {
    pub(crate) fn new() -> Self {
        Self(RouteResult::new())
    }

    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.0.is_complete()
    }

    pub async fn wait(&self) {
        self.0.wait().await;
    }

    fn complete(&self) {
        let _ = self.0.complete(());
    }
}

type Observer = dyn for<'a> Fn(RouteLifecycle<'a>);

#[derive(Clone)]
pub(crate) struct RouteLifecycleBinding(Rc<Binding>);

struct Binding {
    observer: Option<Rc<Observer>>,
    completed: Option<RoutePresentationCompletion>,
    mounted: Cell<usize>,
    retired: Cell<bool>,
    disposed: Cell<bool>,
}

impl RouteLifecycleBinding {
    pub(crate) fn new(observer: impl for<'a> Fn(RouteLifecycle<'a>) + 'static) -> Self {
        Self::new_binding(Some(Rc::new(observer)), None)
    }

    fn new_binding(
        observer: Option<Rc<Observer>>,
        completed: Option<RoutePresentationCompletion>,
    ) -> Self {
        Self(Rc::new(Binding {
            observer,
            completed,
            mounted: Cell::new(0),
            retired: Cell::new(false),
            disposed: Cell::new(false),
        }))
    }

    pub(crate) fn new_installation(&self) -> Self {
        Self::new_binding(self.0.observer.clone(), None)
    }

    pub(crate) fn with_completion(
        template: Option<&Self>,
        completed: RoutePresentationCompletion,
    ) -> Self {
        Self::new_binding(
            template.and_then(|binding| binding.0.observer.clone()),
            Some(completed),
        )
    }

    pub(crate) fn notify(&self, event: RouteLifecycle<'_>) {
        if let Some(completed) = &self.0.completed
            && matches!(&event, RouteLifecycle::Disposed)
        {
            // Neither a panicking callback nor a foreign waker can prevent
            // the other from seeing the already committed disposal.
            let mut pending = None;
            deliver_isolated(&mut pending, || completed.complete());
            if let Some(observer) = &self.0.observer {
                deliver_isolated(&mut pending, || observer(event));
            }
            resume_isolated(pending);
        } else if let Some(observer) = &self.0.observer {
            observer(event);
        }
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
