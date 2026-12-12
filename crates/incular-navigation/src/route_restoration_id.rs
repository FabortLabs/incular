use std::{cell::RefCell, rc::Rc};

use incular_core::reactivity::{DependencySource, Subscription};

use crate::RouteScopeKey;

/// The observable restoration scope ID of one installed route.
///
/// A persistent route under a bound Navigator exposes its registered route
/// scope key while it is eligible for restoration. The ID becomes absent
/// when the route is removed from persistent history, even while its widget
/// is still mounted to finish an exit transition.
#[derive(Clone, Default)]
pub struct RouteRestorationId(Rc<IdState>);

#[derive(Default)]
struct IdState {
    value: RefCell<Option<RouteScopeKey>>,
    source: DependencySource,
}

impl RouteRestorationId {
    /// Reads the current ID and tracks it when called from a reactive build.
    #[must_use]
    pub fn get(&self) -> Option<RouteScopeKey> {
        let _ = self.0.source.track();
        self.0.value.borrow().clone()
    }

    /// Observes changes to the ID until the returned subscription is dropped.
    pub fn subscribe(&self, callback: impl Fn() + 'static) -> Subscription {
        self.0.source.subscribe((), callback)
    }

    pub(crate) fn set_without_notifying(
        &self,
        value: Option<RouteScopeKey>,
    ) -> Option<DependencySource> {
        let mut current = self.0.value.borrow_mut();
        if *current == value {
            return None;
        }
        *current = value;
        Some(self.0.source.clone())
    }
}
