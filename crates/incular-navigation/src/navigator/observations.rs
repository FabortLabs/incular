//! Observer snapshots for declarative changes, in transition history order.

use std::collections::HashMap;

use super::{NavigationEvent, Route, RouteEntry, RouteId};
use crate::PageTransitionDecisions;

struct ExitingObservation {
    route: Route,
    surviving_previous: Option<Route>,
}

pub(super) struct PageObservations {
    arrivals: Vec<NavigationEvent>,
    departures: Vec<ExitingObservation>,
}

impl PageObservations {
    pub(super) fn capture(
        old_identity: &[(RouteId, bool)],
        old: &[Option<RouteEntry>],
        next: &[RouteEntry],
        added: &[bool],
    ) -> Self {
        let mut after = None;
        let mut exiting = HashMap::<Option<RouteId>, Vec<&Route>>::new();
        for (&(old_id, _), slot) in old_identity.iter().zip(old) {
            if let Some(entry) = slot {
                exiting.entry(after).or_default().push(&entry.route);
            } else {
                after = Some(old_id);
            }
        }

        let mut arrivals = Vec::new();
        let mut departures = Vec::new();
        let mut previous_present: Option<&Route> = None;
        let mut previous_surviving: Option<&Route> = None;
        let history = std::iter::once(None).chain(next.iter().zip(added).map(Some));
        for entry in history {
            if let Some((entry, added)) = entry {
                if *added {
                    arrivals.push(NavigationEvent::Pushed {
                        route: entry.route.clone(),
                        previous: previous_present.cloned(),
                    });
                }
                previous_surviving = Some(&entry.route);
                previous_present = previous_surviving;
            }
            // The transitioned history includes exiting neighbors before
            // the following live entry. They are present for a push
            // observation but do not count as a surviving predecessor.
            if let Some(group) = exiting.remove(&previous_surviving.map(|route| route.id)) {
                for route in group {
                    departures.push(ExitingObservation {
                        route: route.clone(),
                        surviving_previous: previous_surviving.cloned(),
                    });
                    previous_present = Some(route);
                }
            }
        }
        Self {
            arrivals,
            departures,
        }
    }

    pub(super) fn into_events(
        self,
        decisions: Option<&PageTransitionDecisions>,
    ) -> Vec<NavigationEvent> {
        let mut events = self.arrivals;
        events.extend(self.departures.into_iter().rev().map(|departure| {
            let ExitingObservation {
                route,
                surviving_previous: previous,
            } = departure;
            if decisions
                .and_then(|decisions| decisions.exiting(route.id))
                .is_some_and(|(decision, _)| decision.animates())
            {
                NavigationEvent::Popped { route, previous }
            } else {
                NavigationEvent::Removed { route, previous }
            }
        }));
        events
    }
}
