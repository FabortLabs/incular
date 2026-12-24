//! Screen-reader focus belongs to a route, independently of input focus.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::{Rc, Weak},
    time::Duration,
};

use incular_config::TargetPlatform;
use incular_core::{ValueNotifier, reactivity::Subscription};
use incular_navigation::{NavigationEvent, Navigator, NavigatorObserver, RouteId};
use incular_platform::SemanticsEvent;
use incular_semantics::SemanticNodeId;

use crate::Runtime;

/// Android waits for its system refocus to finish before requesting the
/// previous target. Flutter starts this delay after the route disposes.
const ANDROID_REFOCUS_DELAY: Duration = Duration::from_millis(300);

pub(crate) struct FocusDelivery {
    owner: Weak<RefCell<State>>,
    generation: u64,
    route: RouteId,
    node: SemanticNodeId,
}

impl FocusDelivery {
    /// Only phones move their reader back, as in Flutter.
    pub(crate) fn deliver(self, runtime: &mut Runtime) {
        match runtime.text_target_platform() {
            TargetPlatform::Ios => self.send_if_current(runtime),
            TargetPlatform::Android => {
                runtime.spawner().spawn_into_in(
                    &runtime.window_task_scope(),
                    crate::executor::sleep(ANDROID_REFOCUS_DELAY),
                    move |result, runtime| {
                        if result.is_ok() {
                            self.send_if_current(runtime);
                        }
                    },
                );
            }
            _ => {}
        }
    }

    fn send_if_current(self, runtime: &Runtime) {
        let eligible = self.owner.upgrade().is_some_and(|owner| {
            let state = owner.borrow();
            state.delivery_generation == self.generation
                && state.by_route.get(&self.route) == Some(&self.node)
        });
        if eligible && !runtime.browser_text_input {
            runtime
                .tree()
                .emit_semantics_event(Some(self.node), SemanticsEvent::Focus);
        }
    }
}

#[derive(Default)]
struct State {
    by_route: HashMap<RouteId, SemanticNodeId>,
    popped: HashSet<RouteId>,
    pending: Option<(RouteId, RouteId)>,
    pruned_revision: Option<u64>,
    delivery_generation: u64,
}

pub(crate) struct RouteAccessibility {
    state: Rc<RefCell<State>>,
    _focus: Subscription,
    _navigation: NavigatorObserver,
}

impl RouteAccessibility {
    pub(crate) fn new(
        navigator: &Navigator,
        focus: &ValueNotifier<Option<SemanticNodeId>>,
    ) -> Self {
        let state = Rc::new(RefCell::new(State::default()));
        let navigation = navigator.observe({
            let state = state.clone();
            let navigator = navigator.clone();
            move |event| match event {
                NavigationEvent::Popped { route, .. } => {
                    let mut state = state.borrow_mut();
                    state.by_route.remove(&route.id);
                    state.popped.insert(route.id);
                }
                NavigationEvent::Removed { route, .. }
                | NavigationEvent::Replaced {
                    previous: route, ..
                } => {
                    state.borrow_mut().by_route.remove(&route.id);
                }
                NavigationEvent::ActiveRouteChanged { previous, current } => {
                    let mut state = state.borrow_mut();
                    let popped = previous
                        .map(|route| route.id)
                        .filter(|id| state.popped.remove(id));
                    let current = current.map(|route| route.id);
                    if navigator.current().map(|route| route.id) == current {
                        state.delivery_generation = state
                            .delivery_generation
                            .checked_add(1)
                            .expect("accessibility focus generation exhausted");
                        state.pending =
                            popped.zip(current.filter(|route| state.by_route.contains_key(route)));
                    }
                }
                _ => {}
            }
        });
        let listener = focus.add_listener({
            let state = state.clone();
            let navigator = navigator.clone();
            let focus = focus.clone();
            move || {
                if let Some(route) = navigator.current()
                    && let Some(node) = focus.value()
                {
                    state.borrow_mut().by_route.insert(route.id, node);
                }
            }
        });
        Self {
            state,
            _focus: listener,
            _navigation: navigation,
        }
    }

    /// Drains the return only when a successful frame stopped presenting the
    /// exiting route. The caller delivers it after releasing outlet borrows.
    pub(crate) fn ready(
        &self,
        navigator: &Navigator,
        composed_active: Option<RouteId>,
        exiting: impl FnOnce(RouteId) -> bool,
    ) -> Option<FocusDelivery> {
        let mut state = self.state.borrow_mut();
        let revision = navigator.revision();
        if state.pruned_revision != Some(revision) {
            state
                .by_route
                .retain(|route, _| navigator.lifetime_of(*route).is_some());
            state.pruned_revision = Some(revision);
        }
        let (outgoing, incoming) = state.pending?;
        if navigator.current().is_none_or(|route| route.id != incoming) {
            state.pending = None;
            return None;
        }
        if composed_active != Some(incoming) || exiting(outgoing) {
            return None;
        }
        state.pending = None;
        Some(FocusDelivery {
            owner: Rc::downgrade(&self.state),
            generation: state.delivery_generation,
            route: incoming,
            node: *state.by_route.get(&incoming)?,
        })
    }
}
