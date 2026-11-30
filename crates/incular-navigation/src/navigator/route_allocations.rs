//! Debug instrumentation for route instances, independent of their snapshots.

use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

use incular_core::memory::allocations::{MemoryAllocations, ObjectAllocation};

use super::{Navigator, RouteId};

/// A debug event deferred until a route leaves the mounted route overlay.
#[doc(hidden)]
pub struct RouteAllocation(ObjectAllocation);

impl Drop for RouteAllocation {
    fn drop(&mut self) {
        self.0.debug_maybe_dispatch_disposed();
    }
}

#[derive(Default)]
pub(super) struct RouteAllocations {
    last_route: u64,
    active: HashMap<RouteId, Rc<RouteAllocation>>,
}

impl Navigator {
    pub(super) fn report_route_allocation_changes(&self) {
        let listens = MemoryAllocations::current().has_listeners();
        let (created, dispose) = {
            let mut state = self.state.borrow_mut();
            let super::NavigatorState {
                next_id,
                routes,
                route_allocations,
                ..
            } = &mut *state;
            let last = std::mem::replace(&mut route_allocations.last_route, *next_id);
            if !listens && route_allocations.active.is_empty() {
                return;
            }
            let present = routes
                .iter()
                .map(|entry| entry.route.id)
                .collect::<HashSet<_>>();
            let mut dispose = Vec::new();
            route_allocations.active.retain(|route, allocation| {
                if present.contains(route) {
                    true
                } else {
                    dispose.push(allocation.clone());
                    false
                }
            });
            let mut created = Vec::new();
            if listens {
                for entry in routes {
                    if entry.route.id.0 <= last {
                        continue;
                    }
                    let object = Rc::new(RouteAllocation(ObjectAllocation::new(
                        "widgets", "Route<T>",
                    )));
                    route_allocations
                        .active
                        .insert(entry.route.id, object.clone());
                    created.push(object);
                }
            }
            (created, dispose)
        };
        for allocation in created {
            allocation.0.debug_maybe_dispatch_created();
        }
        drop(dispose);
    }

    /// Clones the debug lifetime claims for an outlet's committed routes.
    /// Applications' ordinary Route snapshots do not retain these claims.
    #[doc(hidden)]
    pub fn route_allocation_claims(&self) -> Vec<(RouteId, Rc<RouteAllocation>)> {
        self.state
            .borrow()
            .route_allocations
            .active
            .iter()
            .map(|(route, allocation)| (*route, allocation.clone()))
            .collect()
    }
}
