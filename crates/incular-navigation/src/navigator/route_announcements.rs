//! Neighbor notifications on committed route-history changes.

use std::rc::Rc;

use super::{NavigationEvent, Navigator, NavigatorState, Route, RouteId};

/// Flutter route lifecycle announcements for the adjacent history entries.
#[derive(Clone)]
pub enum RouteAnnouncement {
    PreviousChanged(Option<Route>),
    NextChanged(Option<Route>),
    PoppedNext(Route),
}

pub(crate) type RouteAnnouncementCallback = Rc<dyn Fn(RouteAnnouncement)>;

#[derive(Clone, Copy)]
pub(super) struct AnnouncedRoute {
    revision: u64,
    previous: Option<RouteId>,
    next: Option<RouteId>,
}

struct Notification {
    callback: RouteAnnouncementCallback,
    event: RouteAnnouncement,
}

#[derive(Default)]
pub(super) struct Announcements {
    popped_next: Vec<Notification>,
    neighbors: Vec<Notification>,
}

impl Announcements {
    pub(super) fn dispatch_popped_next(
        &mut self,
        pending: &mut Option<Box<dyn std::any::Any + Send>>,
    ) {
        Self::dispatch(std::mem::take(&mut self.popped_next), pending);
    }

    pub(super) fn dispatch_neighbors(self, pending: &mut Option<Box<dyn std::any::Any + Send>>) {
        Self::dispatch(self.neighbors, pending);
    }

    fn dispatch(
        notifications: Vec<Notification>,
        pending: &mut Option<Box<dyn std::any::Any + Send>>,
    ) {
        for notification in notifications {
            super::deliver_isolated(pending, || (notification.callback)(notification.event));
        }
    }
}

impl Navigator {
    pub(super) fn collect_route_announcements(&self, events: &[NavigationEvent]) -> Announcements {
        let mut state = self.state.borrow_mut();
        let NavigatorState {
            routes,
            revision,
            announced_routes,
            ..
        } = &mut *state;
        let mut changes = Announcements::default();
        for (index, entry) in routes.iter().enumerate().rev() {
            let Some(callback) = &entry.route.announcements else {
                continue;
            };
            let previous = index.checked_sub(1).map(|index| &routes[index].route);
            let next = routes.get(index + 1).map(|entry| &entry.route);
            let next_id = next.map(|route| route.id);
            let previous_id = previous.map(|route| route.id);
            let old = announced_routes.insert(
                entry.route.id,
                AnnouncedRoute {
                    revision: *revision,
                    previous: previous_id,
                    next: next_id,
                },
            );
            let popped_next = if next.is_none() {
                old.and_then(|route| route.next).and_then(|neighbor| {
                    events.iter().find_map(|event| match event {
                        NavigationEvent::Popped { route, .. } if route.id == neighbor => {
                            Some(route)
                        }
                        _ => None,
                    })
                })
            } else {
                None
            };
            if let Some(popped_next) = popped_next {
                // Flutter suppresses didChangeNext(null) when didPopNext
                // already announced removal of that same neighbor.
                changes.popped_next.push(Notification {
                    callback: callback.clone(),
                    event: RouteAnnouncement::PoppedNext(popped_next.clone()),
                });
            } else if old.is_none_or(|old| old.next != next_id) {
                changes.neighbors.push(Notification {
                    callback: callback.clone(),
                    event: RouteAnnouncement::NextChanged(next.cloned()),
                });
            }
            if old.is_none_or(|old| old.previous != previous_id) {
                changes.neighbors.push(Notification {
                    callback: callback.clone(),
                    event: RouteAnnouncement::PreviousChanged(previous.cloned()),
                });
            }
        }
        announced_routes.retain(|_, entry| entry.revision == *revision);
        changes
    }
}
