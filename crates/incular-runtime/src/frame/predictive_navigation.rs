//! A platform swipe follows one mounted route branch in the owning view.

use std::{
    collections::{HashMap, HashSet},
    future::{Future, poll_fn},
    pin::Pin,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, Wake, Waker},
};

use incular_navigation::{Navigator, PopResult, RouteId, RoutePresentation};
use incular_widgets::{
    BackGestureEvent, BackGestureNotification as Notification, NavigationBackButtonDispatcher,
    WidgetsAppController,
    internal::{
        ElementId, dispatch_mounted_pop_route, observers_want_pop_route, run_mounted_back_callback,
    },
};

use super::Runtime;

type LocalBackFuture = Pin<Box<dyn Future<Output = bool>>>;

pub(crate) enum BackAttempt {
    Immediate(bool),
    Deferred(LocalBackFuture),
}

#[derive(Default)]
pub(super) struct DeferredBack {
    next_id: u64,
    active: HashMap<u64, DeferredBackTask>,
    unhandled: Option<MountedBackStamp>,
}

struct DeferredBackWake {
    dispatcher: crate::UiDispatcher,
    id: u64,
    queued: AtomicBool,
    retired: AtomicBool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BackEntry {
    Animated(RouteId),
    Named(u64),
}

type MountedBackStamp = Vec<(ElementId, Option<BackEntry>)>;

struct DeferredBackTask {
    future: LocalBackFuture,
    wake: Arc<DeferredBackWake>,
    stamp: MountedBackStamp,
}

impl Drop for DeferredBackTask {
    fn drop(&mut self) {
        self.wake.retired.store(true, Ordering::Release);
    }
}

impl Wake for DeferredBackWake {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        if self.retired.load(Ordering::Acquire) || self.queued.swap(true, Ordering::AcqRel) {
            return;
        }
        let id = self.id;
        self.dispatcher
            .dispatch(move |runtime| runtime.resume_deferred_back(id));
    }
}

#[derive(Clone)]
enum MountedPopRoute {
    Animated(Rc<Navigator>),
    Named(Rc<WidgetsAppController>),
    Guarded(Rc<NavigationBackButtonDispatcher>),
}

impl MountedPopRoute {
    fn can_pop(&self) -> bool {
        match self {
            Self::Animated(navigator) => navigator.can_pop(),
            Self::Named(controller) => controller.can_pop(),
            Self::Guarded(dispatcher) => dispatcher.has_blocking_pop_guard(),
        }
    }

    fn can_handle_host_back(&self) -> bool {
        self.can_pop()
            || self.has_will_pop()
            || match self {
                Self::Animated(navigator) => navigator.current_page_blocks_pop(),
                Self::Named(_) => false,
                // A listener may decline, but it has to be asked.
                Self::Guarded(dispatcher) => dispatcher.has_listener(),
            }
    }

    fn has_will_pop(&self) -> bool {
        match self {
            Self::Animated(navigator) => navigator.has_mounted_will_pop_callbacks(),
            Self::Named(controller) => controller.has_mounted_will_pop_callbacks(),
            Self::Guarded(_) => false,
        }
    }

    fn back_entry(&self) -> Option<BackEntry> {
        match self {
            Self::Animated(navigator) => navigator
                .current()
                .map(|route| BackEntry::Animated(route.id)),
            Self::Named(controller) => controller.mounted_back_entry().map(BackEntry::Named),
            Self::Guarded(_) => None,
        }
    }

    fn owns_scope(&self, scope: &Rc<NavigationBackButtonDispatcher>) -> bool {
        match self {
            Self::Animated(navigator) => navigator.owns_current_mounted_pop_scope(scope),
            Self::Named(controller) => controller.owns_current_mounted_pop_scope(scope),
            Self::Guarded(_) => false,
        }
    }

    fn owner_address(&self) -> *const () {
        match self {
            Self::Animated(navigator) => Rc::as_ptr(navigator).cast(),
            Self::Named(controller) => Rc::as_ptr(controller).cast(),
            Self::Guarded(_) => unreachable!("a route scope is not a navigator owner"),
        }
    }

    async fn resolve_will_pop(&self) -> bool {
        match self {
            Self::Animated(navigator) => {
                !matches!(navigator.maybe_pop_async().await, PopResult::Empty)
            }
            Self::Named(controller) => controller.dispatch_back_async().await,
            Self::Guarded(_) => unreachable!("a route scope is not a navigator owner"),
        }
    }

    fn dispatch(self) -> bool {
        match self {
            Self::Animated(navigator) => navigator.handle_mounted_pop_route(),
            Self::Named(controller) => controller.dispatch_back(),
            Self::Guarded(dispatcher) => dispatcher.dispatch_back().handled,
        }
    }
}

struct Follower {
    mount: ElementId,
    navigator: Rc<Navigator>,
    input_epoch: u64,
}

#[derive(Default)]
pub(super) struct MountedBackGesture {
    follower: Option<Follower>,
}

impl MountedBackGesture {
    pub(super) fn cancel(&mut self) -> bool {
        let Some(follower) = self.follower.take() else {
            return false;
        };
        run_mounted_back_callback(Notification::Cancel, || {
            follower.navigator.handle_cancel_back_gesture();
        });
        true
    }
}

impl Drop for MountedBackGesture {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Runtime {
    fn mounted_pop_routes(&self) -> Vec<(ElementId, MountedPopRoute)> {
        self.tree.active_pop_scopes(|value| {
            if value.is::<Navigator>() {
                value.clone().downcast().ok().map(MountedPopRoute::Animated)
            } else if value.is::<WidgetsAppController>() {
                value.clone().downcast().ok().map(MountedPopRoute::Named)
            } else if value
                .downcast_ref::<NavigationBackButtonDispatcher>()
                .is_some_and(NavigationBackButtonDispatcher::is_current_mounted_route)
            {
                value.clone().downcast().ok().map(MountedPopRoute::Guarded)
            } else {
                None
            }
        })
    }

    fn mounted_back_stamp(&self) -> MountedBackStamp {
        self.mounted_pop_routes()
            .into_iter()
            .map(|(mount, route)| (mount, route.back_entry()))
            .collect()
    }

    /// Whether the mounted view is responsible for the next Back gesture.
    /// A PopScope veto still consumes Back even though it cannot retire a
    /// route. Offstage and foreign-window stacks do not grant ownership.
    #[must_use]
    pub fn framework_handles_back(&self) -> bool {
        self.tree
            .has_dismissible_transient(incular_widgets::TransientDismissReason::Back)
            || observers_want_pop_route()
            || self
                .mounted_pop_routes()
                .into_iter()
                .any(|(_, route)| route.can_handle_host_back())
    }

    pub(super) fn begin_mounted_back_button(&self) -> BackAttempt {
        let routes = self.mounted_pop_routes();
        if !routes.iter().any(|(_, route)| route.has_will_pop()) {
            return BackAttempt::Immediate(dispatch_mounted_pop_route(
                routes
                    .into_iter()
                    .map(|(_, route)| move || route.dispatch()),
            ));
        }
        let owners: Vec<_> = routes
            .iter()
            .filter(|(_, route)| route.has_will_pop())
            .map(|(_, route)| route.clone())
            .collect();
        let routes: Vec<_> = routes
            .into_iter()
            .map(|(_, route)| {
                let owner = match &route {
                    MountedPopRoute::Guarded(scope) if scope.has_will_pop_callbacks() => owners
                        .iter()
                        .find(|navigator| navigator.owns_scope(scope))
                        .cloned(),
                    _ => route.has_will_pop().then(|| route.clone()),
                };
                let snapshot = owner.as_ref().and_then(MountedPopRoute::back_entry);
                (route, owner, snapshot)
            })
            .collect();
        BackAttempt::Deferred(Box::pin(async move {
            let mut considered = HashSet::new();
            for (route, owner, snapshot) in routes {
                if let Some(navigator) = owner {
                    if !considered.insert(navigator.owner_address()) {
                        continue;
                    }
                    if navigator.back_entry() != snapshot {
                        // Another operation superseded the mounted route.
                        return true;
                    }
                    if let MountedPopRoute::Guarded(scope) = route
                        && run_mounted_back_callback(Notification::PopRoute, || {
                            scope.dispatch_before_mounted_will_pop().handled
                        })
                        .unwrap_or(false)
                    {
                        return true;
                    }
                    if navigator.back_entry() != snapshot {
                        return true;
                    }
                    let mut pending = Box::pin(navigator.resolve_will_pop());
                    let result = poll_fn(|cx| {
                        match run_mounted_back_callback(Notification::PopRoute, || {
                            pending.as_mut().poll(cx)
                        }) {
                            Some(poll) => poll,
                            None => Poll::Ready(true),
                        }
                    })
                    .await;
                    if result {
                        return true;
                    }
                    continue;
                }
                if run_mounted_back_callback(Notification::PopRoute, || route.dispatch())
                    .unwrap_or(false)
                {
                    return true;
                }
            }
            dispatch_mounted_pop_route(std::iter::empty::<fn() -> bool>())
        }))
    }

    pub(super) fn start_deferred_back(&mut self, future: LocalBackFuture) -> bool {
        let id = self.deferred_back.next_id;
        self.deferred_back.next_id = id.checked_add(1).expect("Back task IDs exhausted");
        let mut task = DeferredBackTask {
            future,
            wake: Arc::new(DeferredBackWake {
                id,
                dispatcher: self.dispatcher(),
                queued: AtomicBool::new(false),
                retired: AtomicBool::new(false),
            }),
            stamp: self.mounted_back_stamp(),
        };
        match Self::poll_deferred_back(&mut task) {
            Poll::Ready(handled) => handled,
            Poll::Pending => {
                self.deferred_back.active.insert(id, task);
                // The host must wait; it cannot exit on this initial event.
                true
            }
        }
    }

    fn poll_deferred_back(task: &mut DeferredBackTask) -> Poll<bool> {
        task.wake.queued.store(false, Ordering::Release);
        let waker = Waker::from(task.wake.clone());
        task.future.as_mut().poll(&mut Context::from_waker(&waker))
    }

    fn resume_deferred_back(&mut self, id: u64) {
        let Some(mut task) = self.deferred_back.active.remove(&id) else {
            return;
        };
        // An intervening navigation invalidates the whole host Back,
        // including a possible root fallback or ancestor continuation.
        if task.stamp != self.mounted_back_stamp() {
            return;
        }
        match Self::poll_deferred_back(&mut task) {
            Poll::Pending => {
                self.deferred_back.active.insert(id, task);
            }
            Poll::Ready(handled) => {
                if !handled {
                    self.deferred_back.unhandled = Some(std::mem::take(&mut task.stamp));
                }
                self.request_frame();
            }
        }
    }

    /// A previously deferred Back completed without a mounted handler.
    #[doc(hidden)]
    pub fn take_deferred_host_back(&mut self) -> bool {
        self.deferred_back
            .unhandled
            .take()
            .is_some_and(|stamp| stamp == self.mounted_back_stamp())
    }

    pub(super) fn prune_stale_deferred_back(&mut self) {
        if self.deferred_back.active.is_empty() && self.deferred_back.unhandled.is_none() {
            return;
        }
        let live = self.mounted_back_stamp();
        self.deferred_back
            .active
            .retain(|_, task| task.stamp == live);
        if self
            .deferred_back
            .unhandled
            .as_ref()
            .is_some_and(|stamp| *stamp != live)
        {
            self.deferred_back.unhandled = None;
        }
    }

    pub(crate) fn dismiss_async_outlet_barrier(&mut self, namespace: u64, route: RouteId) {
        let Some(root) = self
            .tree
            .element_with_key(&crate::RouteOutlet::root_key_for(namespace))
        else {
            return;
        };
        // Route IDs are local to a Navigator. Identify the owner by the
        // mounted outlet first, not by matching another outlet's route ID.
        let navigator =
            self.mounted_pop_routes()
                .into_iter()
                .rev()
                .find_map(|(mount, candidate)| {
                    let MountedPopRoute::Animated(navigator) = candidate else {
                        return None;
                    };
                    let mut ancestor = Some(mount);
                    while let Some(id) = ancestor {
                        if id == root {
                            return Some(navigator);
                        }
                        ancestor = self.tree.parent(id);
                    }
                    None
                });
        if let Some(navigator) = navigator
            && navigator
                .current()
                .is_some_and(|current| current.id == route)
            && navigator.has_mounted_will_pop_callbacks()
        {
            self.defer_modal_dismissal(navigator);
        }
    }

    fn defer_modal_dismissal(&mut self, navigator: Rc<Navigator>) {
        self.start_deferred_back(Box::pin(async move {
            let mut pending = Box::pin(navigator.maybe_pop_async());
            poll_fn(|cx| {
                run_mounted_back_callback(Notification::PopRoute, || pending.as_mut().poll(cx))
                    .unwrap_or(Poll::Ready(PopResult::Blocked))
            })
            .await;
            // A modal tap or Escape may dismiss its route, never exit the app.
            true
        }));
        self.request_frame();
    }

    pub(super) fn dismiss_mounted_modal_on_escape(&mut self) -> bool {
        let nearest = self
            .mounted_pop_routes()
            .into_iter()
            .find_map(|(_, scope)| {
                let MountedPopRoute::Animated(navigator) = scope else {
                    return None;
                };
                let route = navigator.current()?;
                let dismissible = match &route.presentation {
                    RoutePresentation::Modal { barrier }
                    | RoutePresentation::Popup {
                        barrier: Some(barrier),
                        ..
                    } => barrier.dismissible,
                    RoutePresentation::Overlay { entries } => {
                        entries
                            .iter()
                            .rev()
                            .find_map(|entry| entry.barrier.as_ref())?
                            .dismissible
                    }
                    _ => return None,
                };
                Some((navigator, dismissible))
            });
        let Some((navigator, true)) = nearest else {
            return false;
        };
        if navigator.has_mounted_will_pop_callbacks() {
            self.defer_modal_dismissal(navigator);
            return true;
        }
        matches!(
            navigator.maybe_pop(),
            PopResult::Popped(_) | PopResult::HandledLocally | PopResult::Blocked
        )
    }

    pub(super) fn handle_mounted_predictive_back(&mut self, event: BackGestureEvent) -> bool {
        if let BackGestureEvent::Start(start) = event {
            self.frame_requested |= self.predictive_navigation.cancel();
            if start.is_button_event() {
                return false;
            }
            let Some((mount, MountedPopRoute::Animated(navigator))) = self
                .mounted_pop_routes()
                .into_iter()
                .find(|(_, route)| route.can_pop())
            else {
                return false;
            };
            // A child that can consume Back owns it even if it has no
            // interactive transition or a pop guard vetoes its gesture.
            let input_epoch = navigator.input_epoch();
            let followed = run_mounted_back_callback(Notification::Start, || {
                navigator.pop_gesture_enabled()
                    && navigator.handle_start_back_gesture(1. - start.progress)
            });
            let Some(followed) = followed else {
                run_mounted_back_callback(Notification::Cancel, || {
                    navigator.handle_cancel_back_gesture();
                });
                return false;
            };
            if followed {
                self.predictive_navigation.follower = Some(Follower {
                    mount,
                    navigator,
                    input_epoch,
                });
            }
            return followed;
        }

        let Some(follower) = &self.predictive_navigation.follower else {
            return false;
        };
        if follower.navigator.input_epoch() != follower.input_epoch
            || !self
                .tree
                .is_active_pop_scope(follower.mount, &*follower.navigator)
        {
            self.frame_requested |= self.predictive_navigation.cancel();
            return false;
        }
        match event {
            BackGestureEvent::Update(event) => {
                run_mounted_back_callback(Notification::Update, || {
                    follower
                        .navigator
                        .handle_update_back_gesture_progress(1. - event.progress);
                });
            }
            BackGestureEvent::Commit => {
                let follower = self.predictive_navigation.follower.take().unwrap();
                run_mounted_back_callback(Notification::Commit, || {
                    follower.navigator.handle_commit_back_gesture();
                });
            }
            BackGestureEvent::Cancel => {
                self.predictive_navigation.cancel();
            }
            BackGestureEvent::Start(_) => unreachable!(),
        }
        true
    }
}
