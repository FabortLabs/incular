//! Presents the navigators that are widgets of a runtime's tree.
//!
//! Each gets a [`RouteOutlet`] of its own when it is first built. The runtime
//! begins them before each frame and finishes them after it, as
//! [`RouteOutlet::present_frame`] does for an outlet that an embedder drives.
//! A navigator at rest composes nothing, and a tree without navigators does
//! none of this.

use super::{AttemptGuard, FrameAttempt, PendingTransition, RouteOutlet};
use crate::{Runtime, tasks::TaskScope};
use incular_core::time::{Instant, now};
use incular_navigation::{Navigator, NavigatorHost, Route};
use incular_widgets::{
    Widget,
    internal::{ElementId, TreeError},
};
use smallvec::SmallVec;
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

type Outlet = Rc<RefCell<RouteOutlet>>;
type Outlets = SmallVec<[Outlet; 4]>;

/// The outlets of a tree's navigators, outer ones before those they contain.
/// The widget that shows a navigator owns its outlet.
#[derive(Clone, Default)]
pub(crate) struct MountedNavigators(Rc<RefCell<Vec<Weak<RefCell<RouteOutlet>>>>>);

impl MountedNavigators {
    /// What builders find to show a navigator. Tasks of its routes end with
    /// `tasks`.
    pub(crate) fn host(&self, tasks: TaskScope) -> NavigatorHost {
        let mounted = self.clone();
        NavigatorHost::new(move |navigator, is_nested| mounted.show(navigator, is_nested, &tasks))
    }

    fn show(&self, navigator: &Navigator, is_nested: bool, tasks: &TaskScope) -> Widget {
        let shown = self.live().into_iter();
        let shown = shown.into_iter().find(|outlet| {
            let outlet = outlet.try_borrow();
            outlet.is_ok_and(|outlet| outlet.navigator.is_same(navigator))
        });
        let outlet = shown.unwrap_or_else(|| {
            let mut outlet = RouteOutlet::new(navigator, tasks);
            outlet.begin_first_frame(now());
            let outlet = Rc::new(RefCell::new(outlet));
            self.0.borrow_mut().push(Rc::downgrade(&outlet));
            outlet
        });
        outlet.borrow().is_nested.set(is_nested);
        RouteOutlet::nested_widget(&outlet)
    }

    fn live(&self) -> Outlets {
        let mut outlets = self.0.borrow_mut();
        outlets.retain(|outlet| outlet.strong_count() > 0);
        outlets.iter().filter_map(Weak::upgrade).collect()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }

    /// Starts the transitions of a new frame and composes what changed.
    pub(crate) fn begin_frame(&self, runtime: &mut Runtime, now: Instant) -> Result<(), TreeError> {
        let outlets = self.live();
        for outlet in &outlets {
            let is_due = {
                let outlet = outlet.borrow();
                outlet.mount.get().is_some()
                    && outlet.live_parent().is_none()
                    && !outlet.stays_settled()
            };
            if is_due {
                outlet.borrow().claim_tree(runtime);
                outlet.borrow_mut().begin_frame(runtime, now);
            }
        }
        for outlet in &outlets {
            let mount = {
                let outlet = outlet.borrow();
                let composed = outlet.composing.borrow().as_ref().map(|(epoch, _)| *epoch);
                let is_due = composed != Some(outlet.epoch.get());
                outlet.mount.get().filter(|_| is_due)
            };
            if let Some(mount) = mount
                && runtime.tree().element_exists(mount)
            {
                runtime.rebuild_from_builder(mount)?;
            }
        }
        Ok(())
    }

    /// Commits what the frame built, and adopts the navigators that it
    /// mounted.
    pub(crate) fn finish_frame(&self, runtime: &mut Runtime) -> Result<(), TreeError> {
        let outlets = self.live();
        for outlet in &outlets {
            adopt(outlet, &outlets, runtime)?;
        }
        for outlet in &outlets {
            let is_root = {
                let outlet = outlet.borrow();
                outlet.mount.get().is_some() && outlet.live_parent().is_none()
            };
            if !is_root {
                continue;
            }
            outlet.borrow().claim_tree(runtime);
            let mut attempt = AttemptGuard::arm(outlet, runtime.id());
            RouteOutlet::finish_frame(outlet, runtime, &mut attempt);
            // The pages under a transition go once it has come to rest.
            if outlet.borrow().came_to_rest() {
                runtime.request_frame();
            }
        }
        Ok(())
    }
}

/// A frame that presents the navigators of a runtime. Unless it succeeds, by an
/// error or a panic anywhere in it, a later one starts over, as
/// [`AttemptGuard`] has it for a single outlet.
pub(crate) struct NavigatorFrame {
    navigators: MountedNavigators,
    runtime_id: u64,
    succeeded: bool,
}

impl NavigatorFrame {
    pub(crate) const fn new(navigators: MountedNavigators, runtime_id: u64) -> Self {
        Self {
            navigators,
            runtime_id,
            succeeded: false,
        }
    }

    pub(crate) fn succeed(mut self) {
        self.succeeded = true;
    }
}

impl Drop for NavigatorFrame {
    fn drop(&mut self) {
        if self.succeeded {
            return;
        }
        for outlet in self.navigators.live() {
            // A panic may have left it borrowed for good.
            if let Ok(outlet) = outlet.try_borrow()
                && outlet.live_parent().is_none()
            {
                outlet.forget_attempt(self.runtime_id);
            }
        }
    }
}

/// Finds where an outlet is mounted, and the navigator around it.
fn adopt(outlet: &Outlet, others: &[Outlet], runtime: &mut Runtime) -> Result<(), TreeError> {
    let mount = {
        let outlet = outlet.borrow();
        let known = outlet.mount.get();
        if known.is_some_and(|mount| runtime.tree().element_exists(mount)) {
            return Ok(());
        }
        runtime.tree().element_with_key(&outlet.root_key)
    };
    outlet.borrow().mount.set(mount);
    outlet.borrow().settled.set(false);
    let around = mount.and_then(|mount| outlet_around(mount, others, runtime));
    let former = outlet.borrow().live_parent();
    if let Some(former) = former
        && around
            .as_ref()
            .is_none_or(|around| !Rc::ptr_eq(around, &former))
    {
        RouteOutlet::detach_nested(&former, outlet);
    }
    let Some(mount) = mount else {
        return Ok(());
    };
    let composed = outlet.clone();
    runtime
        .register_builder_without_rebuild(mount, move || composed.borrow().compose_and_record())?;
    match around {
        // An outlet is above another or not, so this can't be a cycle.
        Some(around) => drop(RouteOutlet::attach_nested(&around, outlet)),
        None => runtime.track_route_frames(outlet),
    }
    Ok(())
}

fn outlet_around(mount: ElementId, others: &[Outlet], runtime: &Runtime) -> Option<Outlet> {
    let driven = runtime.route_outlets();
    let roots: Vec<_> = others
        .iter()
        .cloned()
        .chain(driven)
        .filter_map(|outlet| {
            let root = runtime.tree().element_with_key(&outlet.borrow().root_key)?;
            Some((root, outlet))
        })
        .collect();
    let mut above = runtime.tree().parent(mount);
    while let Some(element) = above {
        if let Some((_, outlet)) = roots.iter().find(|(root, _)| *root == element) {
            return Some(outlet.clone());
        }
        above = runtime.tree().parent(element);
    }
    None
}

impl RouteOutlet {
    /// Begins the frame that mounts the outlet, in which its routes appear
    /// without a transition.
    fn begin_first_frame(&mut self, now: Instant) {
        #[cfg(debug_assertions)]
        self.route_allocation_claims
            .extend(self.navigator.route_allocation_claims());
        self.advance_attempt();
        self.drive_route_animations(&|_| false, now, (false, false));
        let attempt = FrameAttempt::capture(&self.navigator);
        self.pending = attempt.active.is_some().then_some(PendingTransition {
            previous: None,
            incoming: attempt.active,
            saved: None,
            external_focus: None,
            attempt,
        });
    }

    /// Whether no route moves, enters or leaves.
    pub(super) fn is_at_rest(&self) -> bool {
        let animated = self.animated.borrow();
        animated.exiting.is_empty()
            && animated.deferred_batch.is_empty()
            && self
                .navigator
                .with_routes(|mut routes| Iterator::all(&mut routes, rests))
    }

    fn came_to_rest(&self) -> bool {
        (!self.composed_at_rest.get() && self.is_at_rest())
            || self
                .live_nested()
                .iter()
                .any(|nested| nested.borrow().came_to_rest())
    }

    /// Notes whether the frame that ends here left the outlet settled.
    pub(super) fn note_settled(&self) {
        let settled = self.composed_at_rest.get()
            && self.pending.is_none()
            && self.presents(self.navigator.revision())
            && self.is_at_rest();
        self.settled.set(settled);
    }

    /// Whether the outlet has settled, and no navigation or gesture since gives
    /// a frame something to compose, to commit or to remove. Looks only at the
    /// pages that show, however many are below.
    pub(super) fn is_settled(&self) -> bool {
        self.settled.get()
            && self.presents(self.navigator.revision())
            && self.navigator.with_routes(|routes| {
                while let Some(route) = routes.next_back() {
                    if !rests(route) {
                        return false;
                    }
                    if route.obscures_routes_below() {
                        break;
                    }
                }
                true
            })
    }

    /// [`Self::is_settled`], for the outlet and those in it.
    fn stays_settled(&self) -> bool {
        self.is_settled()
            && self
                .live_nested()
                .iter()
                .all(|nested| nested.borrow().stays_settled())
    }

    fn presents(&self, revision: u64) -> bool {
        let consumed = self.consumed.as_ref();
        consumed.is_some_and(|attempt| attempt.revision == revision)
    }
}

fn rests(route: &Route) -> bool {
    route.transition.is_settled() && !route.heroes().preparing_flight()
}
