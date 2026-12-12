//! Live observer configuration for a retained route outlet.

use std::{cell::RefCell, rc::Rc};

use incular_navigation::{Navigator, NavigatorObserver, NavigatorObserverMount};

/// A list of reusable Navigator observers owned by a mounted route outlet.
///
/// Configure it before mounting, then use [Self::set] to change which
/// observers hear future navigation without replacing the Navigator or
/// replaying its existing history.
#[derive(Clone, Default)]
pub struct RouteOutletObservers(Rc<RefCell<State>>);

#[derive(Default)]
struct State {
    observers: Vec<NavigatorObserver>,
    last_mount: u64,
    active: Option<Mounted>,
}

struct Mounted {
    generation: u64,
    navigator: Navigator,
    leases: Vec<NavigatorObserverMount>,
}

impl RouteOutletObservers {
    #[must_use]
    pub fn new(observers: impl IntoIterator<Item = NavigatorObserver>) -> Self {
        Self(Rc::new(RefCell::new(State {
            observers: observers.into_iter().collect(),
            ..State::default()
        })))
    }

    /// Replaces the ordered list. Removed observers stop receiving events
    /// before this returns. No initial pushes are replayed for new observers.
    pub fn set(&self, observers: impl IntoIterator<Item = NavigatorObserver>) {
        let observers: Vec<_> = observers.into_iter().collect();
        let previous = {
            let mut state = self.0.borrow_mut();
            let State {
                active,
                observers: configured,
                ..
            } = &mut *state;
            if *configured == observers {
                return;
            }
            let previous = std::mem::replace(configured, observers);
            if let Some(mounted) = active {
                // Observing a new list, including a reorder, must give its
                // callbacks the new order. Binding itself calls no observers.
                mounted.leases.clear();
                mounted.leases = bind(configured, &mounted.navigator);
            }
            previous
        };
        // Observer closures may own values with application destructors.
        drop(previous);
    }

    pub(crate) fn mount(&self, navigator: &Navigator) -> u64 {
        let (generation, previous) = {
            let mut state = self.0.borrow_mut();
            let generation = state
                .last_mount
                .checked_add(1)
                .expect("outlet observer generation exhausted");
            state.last_mount = generation;
            let leases = bind(&state.observers, navigator);
            let previous = state.active.replace(Mounted {
                generation,
                navigator: navigator.clone(),
                leases,
            });
            (generation, previous)
        };
        drop(previous);
        generation
    }

    pub(crate) fn unmount(&self, generation: u64) {
        let previous = {
            let mut state = self.0.borrow_mut();
            if state
                .active
                .as_ref()
                .is_some_and(|active| active.generation == generation)
            {
                state.active.take()
            } else {
                None
            }
        };
        drop(previous);
    }
}

fn bind(observers: &[NavigatorObserver], navigator: &Navigator) -> Vec<NavigatorObserverMount> {
    observers
        .iter()
        .map(|observer| observer.bind_mounted(navigator))
        .collect()
}
