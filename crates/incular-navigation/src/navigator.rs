use std::{
    any::{Any, TypeId},
    cell::RefCell,
    collections::{HashMap, HashSet},
    fmt,
    future::Future,
    hash::{DefaultHasher, Hash, Hasher},
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    rc::Rc,
};

/// Delivers one effect callback in isolation: every callback runs even when
/// an earlier one panics. Only the first panic is kept for resuming; later
/// ones are dropped after their callbacks complete.
pub(super) fn deliver_isolated(pending: &mut Option<Box<dyn Any + Send>>, callback: impl FnOnce()) {
    if let Err(payload) = catch_unwind(AssertUnwindSafe(callback)) {
        pending.get_or_insert(payload);
    }
}

/// Resumes the first isolated panic, if any — unless already unwinding
/// (notably disposal during an unwind), where resuming would abort the
/// process: terminal marks stand and the panic is swallowed by necessity.
pub(super) fn resume_isolated(pending: Option<Box<dyn Any + Send>>) {
    if let Some(payload) = pending
        && !std::thread::panicking()
    {
        resume_unwind(payload);
    }
}

use incular_core::{RestorationKey, RestorationScope};
use incular_widgets::internal::HeroFlights;
use serde_json::Value;

use incular_widgets::{Clip, GlobalKey, TraversalEdgeBehavior, Widget};

use super::{
    LocalHistoryEntry, NAVIGATOR_SNAPSHOT_FORMAT_VERSION, NavigatorPopResultError,
    NavigatorSnapshot, Page, PageKey, RestorableRoute, Route, RouteId, RouteRestorationId,
    RouteResult, RouteScopeKey,
};
use crate::pop_error::{RouteResultType, diagnose_type_mismatch};
use crate::presentation::{PageEnding, PagePopPolicy};
use crate::route_data::{PageRestorationGroup, RebuiltRestorableRoute};
use crate::route_observer::{ModalAspect, ModalAspectValues, ModalAspects};
use crate::transition_delegate::{PageTransition, PageTransitionDecisions, TransitionDelegate};
use crate::{RouteLifecycle, RoutePresentationCompletion, route_lifecycle::RouteLifecycleBinding};

mod observations;
#[cfg(debug_assertions)]
mod route_allocations;
#[cfg(debug_assertions)]
#[doc(hidden)]
pub use route_allocations::RouteAllocation;
mod route_announcements;
pub use route_announcements::RouteAnnouncement;
pub(crate) use route_announcements::RouteAnnouncementCallback;

/// Observable lifecycle emitted by a [`Navigator`].
///
/// Events carry declarative route values, never internal arena handles. An
/// observer is notified after the stack mutation has completed, so it may
/// safely inspect the navigator or schedule application work from its
/// callback. Events are historical nested delivery: each describes its own
/// commit in commit order, so under reentrant navigation a delivered
/// event's current route need not equal the navigator's latest state.
/// Observers needing the latest state read it from the navigator.
#[derive(Clone)]
pub enum NavigationEvent {
    /// A route entered the stack, with its predecessor at push time.
    Pushed {
        route: Route,
        previous: Option<Route>,
    },
    /// A route popped, with the next surviving route below it.
    Popped {
        route: Route,
        previous: Option<Route>,
    },
    /// An imperative removal, not a pop. `previous` was the route
    /// immediately below the removed one that remains in the stack.
    Removed {
        route: Route,
        previous: Option<Route>,
    },
    /// A live route was replaced in place.
    Replaced { previous: Route, route: Route },
    /// The route presented by this navigator changed.
    ActiveRouteChanged {
        previous: Option<Route>,
        current: Option<Route>,
    },
}

/// Navigator observer events for the first start and final stop of an
/// interaction that drives route navigation.
#[derive(Clone)]
#[expect(
    clippy::large_enum_variant,
    reason = "observers receive each event once; boxing would allocate on every gesture start"
)]
pub enum UserGestureEvent {
    Started {
        route: Route,
        previous: Option<Route>,
    },
    Stopped,
}

/// Keeps a user-gesture observer registered with its navigator.
#[must_use = "dropping the observer removes the gesture callback"]
pub struct UserGestureObserver {
    _callback: ObserverLease<dyn Fn(UserGestureEvent)>,
}

// The lease exists only while a public token (or mount) exists. Dispatch
// clones its inner callback, without extending the lease while it runs.
// This lets a callback drop itself before a reentrant navigation.
struct LeasedObserver<T: ?Sized>(Rc<T>);
type ObserverLease<T> = Rc<LeasedObserver<T>>;
type WeakObserverLease<T> = std::rc::Weak<LeasedObserver<T>>;

impl<T: ?Sized> std::ops::Deref for LeasedObserver<T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.0.as_ref()
    }
}

fn active_observer<T: ?Sized>(weak: WeakObserverLease<T>) -> Option<Rc<T>> {
    weak.upgrade().map(|lease| Rc::clone(&lease.0))
}

/// Decision supplied by a route-pop guard.
///
/// A guard can return [`Self::Deny`] while it presents an unsaved-work dialog;
/// the application may perform a later explicit pop after the user confirms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopDecision {
    /// Permit the pending stack mutation.
    Allow,
    /// Keep the route in place.
    Deny,
}

/// Result of an attempted guarded pop.
#[derive(Clone)]
pub enum PopResult {
    /// The top route was removed.
    Popped(Box<Route>),
    /// The route removed one of its local history entries and stays active.
    HandledLocally,
    /// A guard declined the mutation or changed the stack during its callback.
    Blocked,
    /// No route handled the request: the stack was empty or a mounted root bubbled.
    Empty,
}

enum ObserverDispatch {
    Event(Box<dyn Fn(NavigationEvent)>),
    Methods(Box<dyn NavigatorObserverCallbacks>),
}

impl ObserverDispatch {
    fn navigation(&self, event: NavigationEvent) {
        match self {
            Self::Event(callback) => callback(event),
            Self::Methods(observer) => match event {
                NavigationEvent::Pushed { route, previous } => {
                    observer.did_push(&route, previous.as_ref());
                }
                NavigationEvent::Popped { route, previous } => {
                    observer.did_pop(&route, previous.as_ref());
                }
                NavigationEvent::Removed { route, previous } => {
                    observer.did_remove(&route, previous.as_ref());
                }
                NavigationEvent::Replaced { previous, route } => {
                    observer.did_replace(&route, &previous);
                }
                NavigationEvent::ActiveRouteChanged {
                    current: Some(route),
                    previous,
                } => {
                    observer.did_change_top(&route, previous.as_ref());
                }
                NavigationEvent::ActiveRouteChanged { current: None, .. } => {}
            },
        }
    }

    fn user_gesture(&self, event: &UserGestureEvent) {
        let Self::Methods(observer) = self else {
            return;
        };
        match event {
            UserGestureEvent::Started { route, previous } => {
                observer.did_start_user_gesture(route, previous.as_ref());
            }
            UserGestureEvent::Stopped => observer.did_stop_user_gesture(),
        }
    }
}

struct NavigatorObserverEntry {
    dispatch: ObserverDispatch,
    attachment: RefCell<Option<ObserverAttachment>>,
    generation: std::cell::Cell<u64>,
}

struct ObserverAttachment {
    owner: WeakNavigator,
    generation: u64,
}

/// Snapshot of one committed active adjacency, independent of reentrant
/// callbacks between the legacy individual observer events.
#[derive(Clone, Copy)]
pub(crate) enum RoutePairChange {
    Pushed,
    Popped,
}

type RoutePairCallback = dyn Fn(RoutePairChange, &Route, &Route);

pub(crate) struct RoutePairObserver {
    _callback: Rc<RoutePairCallback>,
}

/// Effects owned by one committed stack mutation.
///
/// Collected while the state borrow is held, dispatched after it ends:
/// scope cleanups first, then route-lifetime endings, page removal, and
/// observer events in commit order. Reentrant navigation inside a cleanup, lifetime
/// callback, or observer completes as a nested commit; nested effects
/// dispatch before the outer dispatch continues, so committed transitions
/// are never reordered. Events own route snapshots, so a retired value
/// referenced by an in-flight event drops when the event does — still
/// outside any borrow.
#[derive(Default)]
struct CommitEffects {
    cleanups: Vec<(RouteScopeKey, RouteScopeCleanup)>,
    lifetimes: Vec<RouteRetirement>,
    page_removal: Option<(Page, PageRemovalCallback)>,
    reported_pop_scope: Option<Rc<incular_widgets::NavigationBackButtonDispatcher>>,
    reported_page_pop: Option<PagePopPolicy>,
    events: Vec<NavigationEvent>,
    initial_adds: bool,
    restored_adds: Vec<Route>,
}

fn report_page_pop_failure(
    page: &Option<PagePopPolicy>,
    scope: &Option<Rc<incular_widgets::NavigationBackButtonDispatcher>>,
    blocked: bool,
    result: Option<&dyn Any>,
) {
    let mut pending = None;
    // Flutter ModalRoute invokes its mounted PopScopes before delegating
    // to Route, which reports the same outcome to its Page.
    if let Some(scope) = scope {
        deliver_isolated(&mut pending, || {
            scope.notify_programmatic_pop(false, blocked, result)
        });
    }
    if let Some(page) = page {
        deliver_isolated(&mut pending, || page.report(false, result));
    }
    resume_isolated(pending);
}

/// Mounted-route liveness handle.
///
struct RouteRetirement {
    lifetime: RouteLifetime,
    result: Option<Box<dyn Any>>,
    pop_local_history: bool,
    notify_pop: bool,
}

impl From<RouteLifetime> for RouteRetirement {
    fn from(lifetime: RouteLifetime) -> Self {
        Self {
            lifetime,
            result: None,
            pop_local_history: false,
            notify_pop: false,
        }
    }
}

/// Each stack entry owns exactly one lifetime. Keyed reconciliation moves
/// the entry — and its lifetime — so reorder and retained updates preserve
/// identity; permanent removal ends it exactly once. The handle is
/// deliberately neutral: it carries no task, focus, or widget types, so
/// runtime owners can bind their own scopes to it without the navigation
/// crate depending on them. Event snapshots retain [`Route`] values, never
/// this handle, so observing a removed route cannot keep its mounted
/// lifetime alive.
#[derive(Clone)]
pub struct RouteLifetime {
    state: Rc<RefCell<RouteLifetimeState>>,
}

struct RouteLifetimeState {
    ended: bool,
    callbacks: Vec<std::rc::Weak<dyn Fn()>>,
    result: Option<Box<dyn RouteCompletion>>,
    local_history: Vec<LocalHistoryEntry>,
    route_lifecycle: Option<RouteLifecycleBinding>,
}

trait RouteCompletion {
    fn as_any(&self) -> &dyn Any;
    /// The only type it takes, if there is one.
    fn result_type(&self) -> Option<RouteResultType>;
    /// Called as the route ends, before anybody hears of that.
    fn left(&self) {}
    fn finish(self: Box<Self>, value: Option<Box<dyn Any>>);
}

impl RouteCompletion for Rc<dyn PageEnding> {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn result_type(&self) -> Option<RouteResultType> {
        None
    }

    fn left(&self) {
        (**self).left();
    }

    fn finish(self: Box<Self>, value: Option<Box<dyn Any>>) {
        (**self).finish(value);
    }
}

type DefaultRouteResult<T> = Box<dyn FnOnce() -> Option<T>>;

struct TypedRouteCompletion<T> {
    result: RouteResult<Option<T>>,
    default: Option<DefaultRouteResult<T>>,
}

impl<T: 'static> RouteCompletion for TypedRouteCompletion<T> {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn result_type(&self) -> Option<RouteResultType> {
        Some(RouteResultType::of::<T>())
    }

    fn finish(self: Box<Self>, value: Option<Box<dyn Any>>) {
        let Self { result, default } = *self;
        let mut pending = None;
        let mut value = value.map(|value| {
            *value
                .downcast::<T>()
                .unwrap_or_else(|_| unreachable!("route result type checked before stack mutation"))
        });
        if value.is_none()
            && let Some(default) = default
        {
            // Even a bad user default must not leave a retired route's
            // caller permanently pending.
            deliver_isolated(&mut pending, || value = default());
        }
        deliver_isolated(&mut pending, || {
            let _ = result.complete(value);
        });
        resume_isolated(pending);
    }
}

/// The typed result of one pushed route. Completion follows that route's
/// retirement, even if it was removed instead of popped.
pub struct PendingRoute<T> {
    id: RouteId,
    result: RouteResult<Option<T>>,
}

impl<T> PendingRoute<T> {
    #[must_use]
    pub fn id(&self) -> RouteId {
        self.id
    }

    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.result.is_complete()
    }

    /// Waits for the route to complete. An ordinary removal without a
    /// result yields None. A value can only be taken once.
    pub async fn wait(&self) -> Option<T> {
        self.result.wait().await.flatten()
    }
}

type RouteLifetimeCallback = Rc<dyn Fn()>;

/// Keeps one route-lifetime callback registered.
///
/// Dropping the subscription unregisters its callback; the lifetime itself
/// is unaffected and still ends on removal.
#[must_use]
pub struct RouteLifetimeSubscription {
    _callback: Option<RouteLifetimeCallback>,
}

fn takes(completion: &dyn RouteCompletion, value_type: TypeId) -> bool {
    let only = completion.result_type();
    only.is_none_or(|only| only.id == value_type)
}

impl RouteLifetime {
    /// Of the route that first shows a page.
    fn of_page(ending: Option<Rc<dyn PageEnding>>) -> Self {
        let lifetime = Self::new();
        if let Some(ending) = ending {
            lifetime.state.borrow_mut().result = Some(Box::new(ending));
        }
        lifetime
    }

    fn new() -> Self {
        Self {
            state: Rc::new(RefCell::new(RouteLifetimeState {
                ended: false,
                callbacks: Vec::new(),
                result: None,
                local_history: Vec::new(),
                route_lifecycle: None,
            })),
        }
    }

    fn with_lifecycle(self, route: &Route) -> Self {
        if let Some(lifecycle) = &route.lifecycle {
            self.state.borrow_mut().route_lifecycle = Some(lifecycle.clone());
        }
        self
    }

    fn route_lifecycle(&self) -> Option<RouteLifecycleBinding> {
        self.state.borrow().route_lifecycle.clone()
    }

    fn with_pending_result<T: 'static>(
        default: Option<DefaultRouteResult<T>>,
    ) -> (Self, RouteResult<Option<T>>) {
        let result = RouteResult::new();
        let lifetime = Self::new();
        lifetime.state.borrow_mut().result = Some(Box::new(TypedRouteCompletion {
            result: result.clone(),
            default,
        }));
        (lifetime, result)
    }

    pub(crate) fn claim_result<T: 'static>(&self) -> Option<RouteResult<Option<T>>> {
        let mut state = self.state.borrow_mut();
        if state.ended {
            return None;
        }
        if let Some(completion) = &state.result {
            let completion = completion
                .as_any()
                .downcast_ref::<TypedRouteCompletion<T>>()?;
            return completion
                .result
                .has_no_consumer()
                .then(|| completion.result.clone());
        }
        let result = RouteResult::new();
        state.result = Some(Box::new(TypedRouteCompletion {
            result: result.clone(),
            default: None,
        }));
        Some(result)
    }

    fn accepts_result(&self, value_type: TypeId) -> bool {
        let state = self.state.borrow();
        !state.ended
            && state
                .result
                .as_ref()
                .is_some_and(|result| takes(&**result, value_type))
    }

    fn accepts_pop_result(&self, value_type: TypeId, page_type: Option<TypeId>) -> bool {
        let state = self.state.borrow();
        !state.ended
            && state
                .result
                .as_ref()
                .map_or(page_type == Some(value_type), |result| {
                    takes(&**result, value_type)
                })
    }

    fn expected_pop_type(&self) -> Option<RouteResultType> {
        self.state
            .borrow()
            .result
            .as_ref()
            .and_then(|result| result.result_type())
    }

    fn handles_pop_internally(&self) -> bool {
        !self.state.borrow().local_history.is_empty()
    }

    /// Returns whether the route is still mounted. Once ended, never live again.
    #[must_use]
    pub fn is_live(&self) -> bool {
        !self.state.borrow().ended
    }

    /// Runs `callback` when the route is permanently removed, after the
    /// navigator borrow ends. Callbacks of an already-ended lifetime run
    /// immediately, so a late subscription cannot miss the signal.
    pub fn on_ended(&self, callback: impl Fn() + 'static) -> RouteLifetimeSubscription {
        let callback: RouteLifetimeCallback = Rc::new(callback);
        let ended = {
            let mut state = self.state.borrow_mut();
            if state.ended {
                true
            } else {
                state.callbacks.push(Rc::downgrade(&callback));
                false
            }
        };
        if ended {
            callback();
        }
        RouteLifetimeSubscription {
            _callback: Some(callback),
        }
    }

    /// Ends the lifetime exactly once, invoking removal callbacks outside
    /// any borrow. Terminal commitment precedes delivery: the ended mark is
    /// set before any callback runs, so a panicking callback cannot leave
    /// this lifetime (or a sibling's mandatory cancellation) uncommitted.
    /// Every callback is still attempted in isolation; the first panic
    /// resumes after delivery unless already unwinding. Reentrant removal
    /// completes as a nested commit first; a second `end` is a no-op, so
    /// every removal path shares this call.
    fn end(&self) {
        self.end_with_result(None, false);
    }

    fn end_with_result(&self, result: Option<Box<dyn Any>>, pop_local_history: bool) {
        self.end_reporting_pop(result, pop_local_history, None, None);
    }

    fn end_reporting_pop(
        &self,
        result: Option<Box<dyn Any>>,
        pop_local_history: bool,
        reported_scope: Option<Rc<incular_widgets::NavigationBackButtonDispatcher>>,
        page: Option<PagePopPolicy>,
    ) {
        let (callbacks, completion, history) = {
            let mut state = self.state.borrow_mut();
            if state.ended {
                return;
            }
            state.ended = true;
            let live = state
                .callbacks
                .iter()
                .filter_map(|callback| callback.upgrade())
                .collect::<Vec<_>>();
            state.callbacks.clear();
            (
                live,
                state.result.take(),
                std::mem::take(&mut state.local_history),
            )
        };
        let mut pending = None;
        if let Some(completion) = &completion {
            deliver_isolated(&mut pending, || completion.left());
        }
        for entry in history.into_iter().rev() {
            deliver_isolated(&mut pending, move || {
                if pop_local_history {
                    entry.notify_removed();
                } else {
                    entry.detach();
                }
            });
        }
        if let Some(scope) = reported_scope {
            deliver_isolated(&mut pending, || {
                scope.notify_programmatic_pop(true, false, result.as_deref());
            });
        }
        if let Some(page) = page {
            deliver_isolated(&mut pending, || page.report(true, result.as_deref()));
        }
        if let Some(completion) = completion {
            deliver_isolated(&mut pending, move || completion.finish(result));
        }
        for callback in callbacks {
            deliver_isolated(&mut pending, move || callback());
        }
        resume_isolated(pending);
    }
}

impl fmt::Debug for RouteLifetime {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RouteLifetime")
            .field("live", &self.is_live())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for RouteLifetimeSubscription {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RouteLifetimeSubscription")
            .finish_non_exhaustive()
    }
}

/// Implements selected Flutter-style Navigator observer methods. Other
/// methods are no-ops by default. Use [`NavigatorObserver::from_callbacks`]
/// to mount an implementation on a Navigator.
pub trait NavigatorObserverCallbacks {
    fn did_push(&self, _route: &Route, _previous: Option<&Route>) {}
    fn did_pop(&self, _route: &Route, _previous: Option<&Route>) {}
    fn did_remove(&self, _route: &Route, _previous: Option<&Route>) {}
    fn did_replace(&self, _new: &Route, _old: &Route) {}
    fn did_change_top(&self, _top: &Route, _previous_top: Option<&Route>) {}
    fn did_start_user_gesture(&self, _route: &Route, _previous: Option<&Route>) {}
    fn did_stop_user_gesture(&self) {}
}

/// Lifetime token returned by [`Navigator::observe`].
///
/// Keep the token for as long as events are wanted. Dropping the final token
/// automatically unregisters its callback without exposing implementation
/// identities in the public API.
#[must_use]
#[derive(Clone)]
pub struct NavigatorObserver {
    entry: ObserverLease<NavigatorObserverEntry>,
}

impl NavigatorObserver {
    /// Creates an observer that can be reused across mounted navigators.
    pub fn new(callback: impl Fn(NavigationEvent) + 'static) -> Self {
        Self::with_dispatch(ObserverDispatch::Event(Box::new(callback)))
    }

    /// Creates a reusable observer from independently implemented methods.
    pub fn from_callbacks(callbacks: impl NavigatorObserverCallbacks + 'static) -> Self {
        Self::with_dispatch(ObserverDispatch::Methods(Box::new(callbacks)))
    }

    fn with_dispatch(dispatch: ObserverDispatch) -> Self {
        Self {
            entry: Rc::new(LeasedObserver(Rc::new(NavigatorObserverEntry {
                dispatch,
                attachment: RefCell::new(None),
                generation: std::cell::Cell::new(0),
            }))),
        }
    }

    /// The navigator currently delivering this observer's events.
    #[must_use]
    pub fn navigator(&self) -> Option<Navigator> {
        self.entry.attachment.borrow().as_ref()?.owner.upgrade()
    }

    /// Whether the observer is currently attached to a live navigator.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.navigator().is_some()
    }

    /// Installs this observer for one mounted presenter. A remount takes
    /// ownership even if the old mount's disposal is delivered later in
    /// the same tree update; its stale lease cannot detach the new owner.
    #[doc(hidden)]
    pub fn bind_mounted(&self, navigator: &Navigator) -> NavigatorObserverMount {
        NavigatorObserverMount {
            observer: self.clone(),
            generation: self.attach(navigator),
        }
    }

    fn attach(&self, navigator: &Navigator) -> u64 {
        let generation = self
            .entry
            .generation
            .get()
            .checked_add(1)
            .expect("observer generation exhausted");
        self.entry.generation.set(generation);
        let previous = self.entry.attachment.replace(Some(ObserverAttachment {
            owner: navigator.downgrade(),
            generation,
        }));
        let weak = Rc::downgrade(&self.entry);
        if let Some(previous) = previous {
            if previous.owner.points_to(navigator) {
                // The registration stays in place so attaching the same
                // handle on reinsertion neither duplicates nor reorders it.
                return generation;
            }
            if let Some(previous) = previous.owner.upgrade() {
                previous
                    .state
                    .borrow_mut()
                    .observers
                    .retain(|entry| !entry.ptr_eq(&weak));
            }
        }
        navigator.state.borrow_mut().observers.push(weak);
        generation
    }

    fn detach(&self, generation: u64) {
        let mut attachment = self.entry.attachment.borrow_mut();
        if attachment
            .as_ref()
            .is_none_or(|current| current.generation != generation)
        {
            return;
        }
        let owner = attachment
            .take()
            .and_then(|current| current.owner.upgrade());
        drop(attachment);
        if let Some(owner) = owner {
            let weak = Rc::downgrade(&self.entry);
            owner
                .state
                .borrow_mut()
                .observers
                .retain(|entry| !entry.ptr_eq(&weak));
        }
    }
}

/// Mount ownership of a reusable [NavigatorObserver].
#[doc(hidden)]
pub struct NavigatorObserverMount {
    observer: NavigatorObserver,
    generation: u64,
}

impl Drop for NavigatorObserverMount {
    fn drop(&mut self) {
        self.observer.detach(self.generation);
    }
}
impl PartialEq for NavigatorObserver {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.entry, &other.entry)
    }
}

impl Eq for NavigatorObserver {}

impl fmt::Debug for NavigatorObserver {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NavigatorObserver")
            .finish_non_exhaustive()
    }
}

/// One mounted route with its restoration and lifetime metadata.
///
/// The entry keeps a route and its metadata together so ordinary and
/// restorable routes can interleave without positional zip bookkeeping.
/// `key` records the declarative page key that claimed the entry, if any;
/// entries pushed imperatively carry none unless their page supplied one.
/// `page_based` distinguishes declarative unkeyed pages from unkeyed
/// imperative routes, which cannot be claimed by list position.
/// `lifetime` is the entry's mounted identity: page reuse moves it with
/// the entry, and permanent removal ends it exactly once through `end`.
#[derive(Clone)]
struct RouteEntry {
    route: Route,
    restorable: Option<RestorableRoute>,
    key: Option<PageKey>,
    page_based: bool,
    lifetime: RouteLifetime,
}

type PageRemovalCallback = Rc<dyn Fn(Page)>;

impl RouteEntry {
    fn page_removal(
        &self,
        callback: Option<&PageRemovalCallback>,
    ) -> Option<(Page, PageRemovalCallback)> {
        let callback = callback.filter(|_| self.page_based)?.clone();
        let route = &self.route;
        Some((
            Page {
                name: route.name.clone(),
                child: route.child.clone(),
                key: self.key.clone(),
                restoration_id: route.page_restoration_key.clone(),
                presentation: route.presentation.clone(),
                transition: route.transition.clone(),
                request_focus: route.request_focus,
                directional_traversal_edge_behavior: route.directional_traversal_edge_behavior,
                pop_policy: route.page_pop_policy.clone(),
                ending: None,
            },
            callback,
        ))
    }
}

/// Match compatible edges before matching the remaining pages by key.
/// Incular has one concrete Page type, so compatibility here is equal keys.
/// A keyed imperative push remains claimable, but only the top claimant
/// may match at an edge, just as for a keyed move in the middle.
fn match_unkeyed_page_edges(
    pages: &[Page],
    previous: &[Option<RouteEntry>],
    by_key: &HashMap<PageKey, usize>,
) -> Vec<Option<usize>> {
    let old_pages = previous
        .iter()
        .enumerate()
        .filter_map(|(slot, entry)| {
            let entry = entry.as_ref()?;
            (entry.page_based || entry.key.is_some()).then_some((slot, entry.key.as_ref()))
        })
        .collect::<Vec<_>>();
    let compatible = |&(slot, old_key): &(usize, Option<&PageKey>), page: &Page| {
        page.key.as_ref() == old_key && old_key.is_none_or(|key| by_key.get(key) == Some(&slot))
    };
    let mut claimed = vec![None; pages.len()];
    let mut bottom = 0;
    while bottom < old_pages.len()
        && bottom < pages.len()
        && compatible(&old_pages[bottom], &pages[bottom])
    {
        if pages[bottom].key.is_none() {
            claimed[bottom] = Some(old_pages[bottom].0);
        }
        bottom += 1;
    }
    for ((index, page), old) in pages
        .iter()
        .enumerate()
        .skip(bottom)
        .rev()
        .zip(old_pages[bottom..].iter().rev())
    {
        if !compatible(old, page) {
            break;
        }
        if page.key.is_none() {
            claimed[index] = Some(old.0);
        }
    }
    claimed
}

/// A declarative page list rejected before touching navigator state.
///
/// Carries the first duplicated page key. The stack, revision, and
/// observers are unchanged: validation runs before any mutation.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("duplicate page key in one declarative update: {key}")]
pub struct DuplicatePageKey {
    key: PageKey,
}
impl DuplicatePageKey {
    /// Returns the duplicated page key.
    #[must_use]
    pub fn key(&self) -> &PageKey {
        &self.key
    }
}

/// Validation failure for the explicit Flutter-style pages configuration.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DeclarativePagesError {
    #[error("The Navigator.pages must not be empty to use the Navigator.pages API")]
    Empty,
    #[error(
        "Either onDidRemovePage or onPopPage must be provided to use the Navigator.pages API but not both."
    )]
    RemovalCallback,
    #[error(transparent)]
    DuplicateKey(#[from] DuplicatePageKey),
}

impl DeclarativePagesError {
    /// The same diagnostics visible to the framework's debug error handler.
    #[must_use]
    pub fn to_flutter_error(&self) -> incular_core::FlutterError {
        incular_core::FlutterError::new(self.to_string())
    }
}

#[derive(Default)]
struct NavigatorState {
    next_id: u64,
    revision: u64,
    input_epoch: u64,
    routes: Vec<RouteEntry>,
    #[cfg(debug_assertions)]
    route_allocations: route_allocations::RouteAllocations,
    modal_aspects: HashMap<RouteId, ModalAspects>,
    announced_routes: HashMap<RouteId, route_announcements::AnnouncedRoute>,
    mounted_pop_scopes: std::collections::HashMap<
        RouteId,
        std::rc::Weak<incular_widgets::NavigationBackButtonDispatcher>,
    >,
    route_scope_cleanup: Option<RouteScopeCleanup>,
    restoration_listener: Option<std::rc::Weak<RestorationListener>>,
    active_restoration_ids: Vec<(RouteId, RouteRestorationId)>,
    restoration_root: Option<RestorationScope>,
    pop_guard: Option<PopGuard>,
    request_focus: Option<bool>,
    clip_behavior: Option<Clip>,
    route_directional_traversal_edge_behavior: Option<TraversalEdgeBehavior>,
    observers: Vec<WeakObserverLease<NavigatorObserverEntry>>,
    scoped_hero_flights: Option<HeroFlights>,
    route_pair_observers: Vec<std::rc::Weak<RoutePairCallback>>,
    on_did_remove_page: Option<PageRemovalCallback>,
    legacy_on_pop_page: Option<LegacyPagePopCallback>,
    /// Flutter `Navigator.transitionDelegate`; `None` uses
    /// [`crate::DefaultTransitionDelegate`].
    transition_delegate: Option<Rc<dyn TransitionDelegate>>,
    /// Decisions of declarative updates the presenter has not read yet.
    page_transitions: PageTransitionDecisions,
    /// Routes that leave the logical history immediately but stay mounted
    /// until the actual bulk-push replacement completes its transition.
    bulk_visual_retirements: HashMap<RouteId, RouteId>,
    /// Whether a presenter reads the decisions; until one does, none are
    /// kept, so a navigator without a presenter accumulates nothing.
    records_page_transitions: bool,
    /// The predictive back gesture the current route follows.
    back_gesture: crate::predictive_back::BackGestureState,
    user_gestures: u32,
    gesture_observers: Vec<WeakObserverLease<dyn Fn(UserGestureEvent)>>,
    /// Keeps this navigator registered as a back gesture observer; dropped
    /// with the last clone, which unregisters it.
    back_gesture_registration: Option<incular_widgets::BackGestureObserverRegistration>,
}

/// A navigator held without keeping it alive.
#[derive(Clone)]
pub(crate) struct WeakNavigator(std::rc::Weak<RefCell<NavigatorState>>);

impl PartialEq for WeakNavigator {
    fn eq(&self, other: &Self) -> bool {
        self.0.ptr_eq(&other.0)
    }
}

impl Eq for WeakNavigator {}

impl std::hash::Hash for WeakNavigator {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        // The weak value reserves the allocation even after disposal. Its
        // address is stable and no later navigator can reuse it in this key.
        self.0.as_ptr().hash(state);
    }
}

impl WeakNavigator {
    pub(crate) fn upgrade(&self) -> Option<Navigator> {
        self.0.upgrade().map(|state| Navigator { state })
    }

    pub(crate) fn points_to(&self, navigator: &Navigator) -> bool {
        self.0.as_ptr() == Rc::as_ptr(&navigator.state)
    }

    pub(crate) fn is_live(&self) -> bool {
        self.0.strong_count() != 0
    }
}

fn next_route_id(state: &mut NavigatorState) -> RouteId {
    state.next_id = state
        .next_id
        .checked_add(1)
        .expect("navigation route identity space exhausted");
    RouteId(state.next_id)
}

impl Drop for NavigatorState {
    /// Explicit disposal policy: navigator disposal ends every mounted
    /// lifetime exactly once, invoking removal callbacks. No navigator
    /// clone can be live here — any clone keeps this state alive — so
    /// callbacks observe disposal only through their own side effects,
    /// never through the navigator. Callback panics resume when unwinding
    /// is not already in progress; during an existing unwind they are
    /// swallowed by necessity while the terminal marks stand.
    fn drop(&mut self) {
        let mut pending = None;
        for entry in &self.routes {
            deliver_isolated(&mut pending, || entry.lifetime.end());
        }
        for entry in self.routes.iter().rev() {
            if let Some(lifecycle) = &entry.route.lifecycle {
                deliver_isolated(&mut pending, || lifecycle.retire());
            }
        }
        resume_isolated(pending);
    }
}

pub(crate) type RestorationListener = dyn Fn(&Navigator);
type RouteScopeCleanup = Rc<dyn Fn(&RouteScopeKey)>;
type PopGuard = Rc<dyn Fn(&Route) -> PopDecision>;
type LegacyPagePopCallback = Rc<dyn Fn(&Route, Option<&dyn Any>) -> bool>;

/// Unlike a PopScope denial, legacy onPopPage refusal emits no outcome to
/// the route's PopScope or its Page callback.
pub(crate) struct LegacyPageVeto;

/// The scope cleanup owed when `entry` is permanently removed, as a pop
/// would owe it. Only restorable routes that remove their scope on pop qualify.
fn uncommitted_result<T: 'static>(result: &mut Option<Box<dyn Any>>) -> T {
    *result
        .take()
        .expect("uncommitted route result")
        .downcast::<T>()
        .unwrap_or_else(|_| unreachable!("uncommitted result retains its type"))
}

fn route_index(state: &NavigatorState, id: RouteId) -> Option<usize> {
    state.routes.iter().position(|entry| entry.route.id == id)
}

fn scope_cleanup(
    state: &NavigatorState,
    entry: &RouteEntry,
) -> Option<(RouteScopeKey, RouteScopeCleanup)> {
    entry
        .restorable
        .as_ref()
        .filter(|route| route.removes_scope_on_pop())
        .and_then(|route| route.scope_key.clone())
        .zip(state.route_scope_cleanup.clone())
}

/// Cloneable stack navigator. Applications may drive it imperatively or
/// reconcile it from declarative page state.
///
/// A navigator registers itself as a back gesture observer when it is
/// created (Flutter's `WidgetsApp.didPopRoute` for a navigator), so the
/// system back button and predictive back gestures pop its routes without
/// further wiring. Back goes to the most recently created navigator first;
/// one that cannot pop (`can_pop` is `false`) lets back fall through to the
/// navigators created before it, so an inner navigator's routes pop before
/// the outer ones. Dropping the last clone unregisters it.
#[derive(Clone)]
pub struct Navigator {
    state: Rc<RefCell<NavigatorState>>,
}

impl Default for Navigator {
    fn default() -> Self {
        let navigator = Self {
            state: Rc::default(),
        };
        let registration = crate::predictive_back::register_back_gesture_observer(&navigator);
        navigator.state.borrow_mut().back_gesture_registration = Some(registration);
        navigator
    }
}

impl Navigator {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    pub(crate) fn scoped_hero_flights(&self) -> HeroFlights {
        self.state
            .borrow_mut()
            .scoped_hero_flights
            .get_or_insert_with(HeroFlights::default)
            .clone()
    }

    /// The Navigator owns its overlay entries even when a new controller
    /// takes over observation of the stack.
    #[doc(hidden)]
    #[must_use]
    pub fn scoped_hero_overlay(&self, enabled: bool) -> Option<Widget> {
        let flights = if enabled {
            Some(self.scoped_hero_flights())
        } else {
            self.state.borrow().scoped_hero_flights.clone()
        };
        flights.map(|flights| flights.overlay())
    }

    pub(crate) fn diagnostic_short_id(&self) -> u32 {
        let mut hash = DefaultHasher::new();
        Rc::as_ptr(&self.state).hash(&mut hash);
        (hash.finish() & 0x000f_ffff) as u32
    }

    /// Sets the callback for a declarative page popped or replaced through
    /// the imperative navigator API. It receives the last configuration of
    /// the retired page, before the exit animation finishes. Updating the
    /// page list itself does not call this callback.
    ///
    /// The callback may amend the application's declarative source of
    /// truth. It runs after the stack commit, with no navigator borrow held.
    pub fn set_on_did_remove_page(&self, callback: impl Fn(Page) + 'static) {
        let retired = self
            .state
            .borrow_mut()
            .on_did_remove_page
            .replace(Rc::new(callback));
        drop(retired);
    }

    /// Clears the declarative page removal callback.
    pub fn clear_on_did_remove_page(&self) {
        let retired = self.state.borrow_mut().on_did_remove_page.take();
        drop(retired);
    }

    /// Installs Flutter's legacy onPopPage decision for declarative routes.
    /// Returning false silently refuses the pop: no Page or mounted
    /// PopScope callback fires, and the result remains with the caller.
    /// Returning true lets the navigator perform the actual pop once.
    /// Prefer Page pop policy and onDidRemovePage for new applications.
    pub fn set_on_pop_page(&self, callback: impl Fn(&Route, Option<&dyn Any>) -> bool + 'static) {
        let previous = self
            .state
            .borrow_mut()
            .legacy_on_pop_page
            .replace(Rc::new(callback));
        drop(previous);
    }

    /// Removes the legacy declarative pop decision.
    pub fn clear_on_pop_page(&self) {
        let previous = { self.state.borrow_mut().legacy_on_pop_page.take() };
        drop(previous);
    }

    /// Registers a lifecycle callback for this navigator.
    ///
    /// The returned token owns the subscription. This avoids globally
    /// registered callbacks and allows a child navigator to disappear without
    /// explicit observer bookkeeping.
    pub fn observe(&self, callback: impl Fn(NavigationEvent) + 'static) -> NavigatorObserver {
        let observer = NavigatorObserver::new(callback);
        observer.attach(self);
        observer
    }

    pub(crate) fn observe_route_pairs(
        &self,
        callback: impl Fn(RoutePairChange, &Route, &Route) + 'static,
    ) -> RoutePairObserver {
        let callback: Rc<RoutePairCallback> = Rc::new(callback);
        self.state
            .borrow_mut()
            .route_pair_observers
            .push(Rc::downgrade(&callback));
        RoutePairObserver {
            _callback: callback,
        }
    }

    fn notify_route_pair(
        &self,
        events: &[NavigationEvent],
        pending: &mut Option<Box<dyn Any + Send>>,
    ) {
        let observers = {
            let mut state = self.state.borrow_mut();
            if state.route_pair_observers.is_empty() {
                return;
            }
            state
                .route_pair_observers
                .retain(|entry| entry.strong_count() != 0);
            state
                .route_pair_observers
                .iter()
                .filter_map(std::rc::Weak::upgrade)
                .collect::<Vec<_>>()
        };
        for (index, event) in events.iter().enumerate() {
            let NavigationEvent::ActiveRouteChanged {
                previous: Some(previous),
                current: Some(current),
            } = event
            else {
                continue;
            };
            let change = events[..index].iter().rev().find_map(|event| match event {
                NavigationEvent::Pushed { route, .. } if route.id == current.id => {
                    Some(RoutePairChange::Pushed)
                }
                NavigationEvent::Popped { route, .. } if route.id == previous.id => {
                    Some(RoutePairChange::Popped)
                }
                _ => None,
            });
            if let Some(change) = change {
                for observer in &observers {
                    deliver_isolated(pending, || observer(change, previous, current));
                }
            }
        }
    }

    /// Notifies observers of one committed event. Each observer runs
    /// isolated (a panicking observer cannot veto later ones); panics are
    /// reported through `pending` for the dispatch to resume afterwards.
    fn notify(&self, event: NavigationEvent, pending: &mut Option<Box<dyn Any + Send>>) {
        let observers = {
            let mut state = self.state.borrow_mut();
            state.observers.retain(|entry| entry.strong_count() != 0);
            state.observers.clone()
        };
        for observer in observers.into_iter().filter_map(active_observer) {
            // Another observer may have reattached this handle during
            // delivery. Only its current owner can still notify it.
            let attached_here = observer
                .attachment
                .borrow()
                .as_ref()
                .is_some_and(|attachment| attachment.owner.points_to(self));
            if attached_here {
                let event = event.clone();
                deliver_isolated(pending, move || observer.dispatch.navigation(event));
            }
        }
    }

    pub(crate) fn track_modal_aspect(&self, route: RouteId, aspect: ModalAspect) {
        let mut state = self.state.borrow_mut();
        let NavigatorState {
            routes,
            revision,
            modal_aspects,
            ..
        } = &mut *state;
        let Some(index) = routes.iter().position(|entry| entry.route.id == route) else {
            return;
        };
        let entry = &routes[index];
        let observed = modal_aspects.entry(route).or_default();
        observed.revision = *revision;
        observed.read(
            aspect,
            ModalAspectValues {
                current: index + 1 == routes.len(),
                can_pop: index != 0 || entry.lifetime.handles_pop_internally(),
                first: index == 0,
                opaque: entry.route.presentation.is_opaque(),
                settings: &entry.route.settings,
            },
        );
    }

    /// Whether the still-mounted route has consumers of isCurrent.
    #[doc(hidden)]
    #[must_use]
    pub fn observes_modal_currency(&self, route: RouteId) -> bool {
        self.state
            .borrow()
            .modal_aspects
            .get(&route)
            .is_some_and(ModalAspects::observes_current)
    }

    fn publish_modal_changes(&self, pending: &mut Option<Box<dyn Any + Send>>) {
        let mut changed = Vec::new();
        {
            let mut state = self.state.borrow_mut();
            let NavigatorState {
                routes,
                revision,
                modal_aspects,
                ..
            } = &mut *state;
            if modal_aspects.is_empty() {
                return;
            }
            for (index, entry) in routes.iter().enumerate() {
                if let Some(observed) = modal_aspects.get_mut(&entry.route.id) {
                    observed.revision = *revision;
                    observed.changes(
                        ModalAspectValues {
                            current: index + 1 == routes.len(),
                            can_pop: index != 0 || entry.lifetime.handles_pop_internally(),
                            first: index == 0,
                            opaque: entry.route.presentation.is_opaque(),
                            settings: &entry.route.settings,
                        },
                        &mut changed,
                    );
                }
            }
            modal_aspects.retain(|_, observed| {
                let live = observed.revision == *revision;
                if !live {
                    observed.retired(&mut changed);
                }
                live
            });
        }
        for source in changed {
            deliver_isolated(pending, || source.notify());
        }
    }

    /// Dispatches one commit's effects after its borrow ends: scope
    /// cleanups, then lifetime endings, page removal, and observer events.
    /// All callbacks run isolated, so every removed route ends and every mandatory
    /// cancellation fires even when an earlier callback panics; the first
    /// panic resumes after delivery (swallowed only while unwinding).
    /// Reentrant navigation inside any callback completes as a nested
    /// commit first.
    fn dispatch_effects(&self, effects: CommitEffects) {
        // Record actual top-route changes before any observer or cleanup
        // may reenter. A push followed by a pop makes the mounted pointer
        // route stale even when the same route is current in the end.
        if effects
            .events
            .iter()
            .any(|event| matches!(event, NavigationEvent::ActiveRouteChanged { .. }))
        {
            let mut state = self.state.borrow_mut();
            state.input_epoch = state
                .input_epoch
                .checked_add(1)
                .expect("navigation input epoch exhausted");
        }
        #[cfg(debug_assertions)]
        self.report_route_allocation_changes();
        let mut pending = None;
        // Capture neighbor identities before any observer can reenter.
        let mut announcements = self.collect_route_announcements(&effects.events);
        self.publish_restoration(&mut pending);
        self.publish_restoration_ids(&mut pending);
        self.publish_modal_changes(&mut pending);
        for route in &effects.restored_adds {
            if let Some(lifecycle) = &route.lifecycle {
                deliver_isolated(&mut pending, || lifecycle.notify(RouteLifecycle::Installed));
                deliver_isolated(&mut pending, || lifecycle.notify(RouteLifecycle::Added));
            }
        }
        for event in &effects.events {
            let (route, action) = match event {
                NavigationEvent::Pushed { route, .. } => (
                    route,
                    if effects.initial_adds {
                        RouteLifecycle::Added
                    } else {
                        RouteLifecycle::Pushed
                    },
                ),
                NavigationEvent::Replaced { route, previous } => {
                    (route, RouteLifecycle::Replaced(previous))
                }
                _ => continue,
            };
            if let Some(lifecycle) = &route.lifecycle {
                deliver_isolated(&mut pending, || lifecycle.notify(RouteLifecycle::Installed));
                deliver_isolated(&mut pending, || lifecycle.notify(action));
            }
        }
        for (scope_key, cleanup) in effects.cleanups {
            deliver_isolated(&mut pending, move || cleanup(&scope_key));
        }
        let mut reported_scope = effects.reported_pop_scope;
        let mut reported_page = effects.reported_page_pop;
        let mut retired_lifecycles = Vec::new();
        for retired in effects.lifetimes {
            if let Some(lifecycle) = retired.lifetime.route_lifecycle() {
                if retired.notify_pop {
                    deliver_isolated(&mut pending, || {
                        lifecycle.notify(RouteLifecycle::Popped {
                            result: retired.result.as_deref(),
                            handled_locally: false,
                        })
                    });
                }
                retired_lifecycles.push(lifecycle);
            }
            // The ended mark is visible before both result observers and
            // other application callbacks. The waiter still receives its
            // original owned value even if an observer panics.
            let reported_scope = reported_scope.take();
            let reported_page = reported_page.take();
            deliver_isolated(&mut pending, move || {
                retired.lifetime.end_reporting_pop(
                    retired.result,
                    retired.pop_local_history,
                    reported_scope,
                    reported_page,
                );
            });
        }
        if let Some((page, callback)) = effects.page_removal {
            deliver_isolated(&mut pending, move || callback(page));
        }
        announcements.dispatch_popped_next(&mut pending);
        self.notify_route_pair(&effects.events, &mut pending);
        for event in effects.events {
            self.notify(event, &mut pending);
        }
        announcements.dispatch_neighbors(&mut pending);
        for lifecycle in retired_lifecycles {
            deliver_isolated(&mut pending, || lifecycle.retire());
        }
        resume_isolated(pending);
    }

    /// The active-route event for a committed top transition, if the top
    /// route identity changed. Each event describes its own commit, so a
    /// reentrant commit's events follow the outer commit's events without
    /// restating them.
    fn active_transition(
        previous: Option<Route>,
        current: Option<Route>,
    ) -> Option<NavigationEvent> {
        (previous.as_ref().map(|route| route.id) != current.as_ref().map(|route| route.id))
            .then(|| NavigationEvent::ActiveRouteChanged { previous, current })
    }

    /// Finds the nearest mounted navigator without subscribing to it.
    #[must_use]
    pub fn maybe_of(context: &incular_widgets::BuildContext<'_>) -> Option<Self> {
        context.find::<Self>()
    }

    /// Finds the nearest mounted navigator.
    ///
    /// # Panics
    /// Panics with a diagnostic when the context has no navigator.
    #[must_use]
    pub fn of(context: &incular_widgets::BuildContext<'_>) -> Self {
        Self::maybe_of(context).expect(
            "Navigator operation requested with a context that does not include a Navigator.",
        )
    }

    /// Finds the outermost mounted navigator, as with Flutter's
    /// `Navigator.of(context, rootNavigator: true)`.
    ///
    /// # Panics
    /// Panics with a diagnostic when the context has no navigator.
    #[must_use]
    pub fn root_of(context: &incular_widgets::BuildContext<'_>) -> Self {
        Self::maybe_root_of(context).expect(
            "Navigator operation requested with a context that does not include a Navigator.",
        )
    }

    /// Finds the outermost mounted navigator, or returns `None` when the
    /// context contains none (`Navigator.maybeOf(rootNavigator: true)`).
    #[must_use]
    pub fn maybe_root_of(context: &incular_widgets::BuildContext<'_>) -> Option<Self> {
        context.find_outermost::<Self>()
    }

    /// How the navigator's overlay clips overflowing children.
    /// Flutter's default is a hard-edge clip.
    #[must_use]
    pub fn clip_behavior(&self) -> Clip {
        self.state.borrow().clip_behavior.unwrap_or(Clip::HardEdge)
    }

    /// Updates the retained outlet clip without changing route identity.
    pub fn set_clip_behavior(&self, clip: Clip) {
        let mut state = self.state.borrow_mut();
        if state.clip_behavior.unwrap_or(Clip::HardEdge) != clip {
            state.clip_behavior = Some(clip);
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
        }
    }

    /// The directional focus policy inherited by routes without an override.
    /// Flutter's default is to stop at the edge of the current route.
    #[must_use]
    pub fn route_directional_traversal_edge_behavior(&self) -> TraversalEdgeBehavior {
        self.state
            .borrow()
            .route_directional_traversal_edge_behavior
            .unwrap_or(TraversalEdgeBehavior::Stop)
    }

    /// Sets the inherited arrow-key policy without changing Tab traversal.
    /// Mounted route scopes receive the change when the outlet reconciles.
    pub fn set_route_directional_traversal_edge_behavior(&self, behavior: TraversalEdgeBehavior) {
        let mut state = self.state.borrow_mut();
        let old = state
            .route_directional_traversal_edge_behavior
            .unwrap_or(TraversalEdgeBehavior::Stop);
        if old != behavior {
            state.route_directional_traversal_edge_behavior = Some(behavior);
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
        }
    }

    /// Whether new routes normally take focus. Route-level settings win.
    #[must_use]
    pub fn request_focus(&self) -> bool {
        self.state.borrow().request_focus.unwrap_or(true)
    }

    /// Applies a navigator-wide focus preference to subsequent activations.
    /// Updating it does not by itself move focus within the current route.
    pub fn set_request_focus(&self, request: bool) {
        let mut state = self.state.borrow_mut();
        if state.request_focus != Some(request) {
            state.request_focus = Some(request);
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
        }
    }

    #[doc(hidden)]
    #[must_use]
    pub fn route_focus_preference(&self, route: &Route) -> Option<bool> {
        route.request_focus.or(self.state.borrow().request_focus)
    }

    #[doc(hidden)]
    #[must_use]
    pub fn route_requests_focus(&self, route: &Route) -> bool {
        self.route_focus_preference(route)
            .unwrap_or_else(|| route.requests_focus())
    }

    /// Installs a guard consulted before an explicit [`Self::pop`] or
    /// [`Self::replace`]. It is useful for unsaved-work confirmation flows.
    /// A replaced guard drops after the borrow ends: guard closures may
    /// own application values whose destructors reenter the navigator.
    pub fn set_pop_guard(&self, guard: impl Fn(&Route) -> PopDecision + 'static) {
        let retired = {
            let mut state = self.state.borrow_mut();
            state.pop_guard.replace(Rc::new(guard))
        };
        drop(retired);
    }

    /// Removes the current pop guard.
    pub fn clear_pop_guard(&self) {
        let retired = { self.state.borrow_mut().pop_guard.take() };
        drop(retired);
    }
    /// Flutter `Navigator.transitionDelegate`: decides how the routes of each
    /// [`Self::set_pages`] update enter and leave. Without one, the navigator
    /// uses [`crate::DefaultTransitionDelegate`]. Imperative operations
    /// (`push`, `pop`, `replace`) keep their own transitions, as in Flutter.
    pub fn set_transition_delegate(&self, delegate: impl TransitionDelegate + 'static) {
        let retired = self
            .state
            .borrow_mut()
            .transition_delegate
            .replace(Rc::new(delegate));
        drop(retired);
    }
    /// Restores [`crate::DefaultTransitionDelegate`].
    pub fn clear_transition_delegate(&self) {
        let retired = { self.state.borrow_mut().transition_delegate.take() };
        drop(retired);
    }
    /// Takes the transition decisions of the [`Self::set_pages`] updates
    /// since the last call, for the presenter that animates the stack. The
    /// first call also starts recording them: a navigator nothing presents
    /// keeps none.
    #[must_use]
    pub fn take_page_transitions(&self) -> PageTransitionDecisions {
        let mut state = self.state.borrow_mut();
        state.records_page_transitions = true;
        std::mem::take(&mut state.page_transitions)
    }
    /// The committed bulk-push batches waiting for the route presenter.
    /// This concerns mounted content only; results complete at removal.
    #[doc(hidden)]
    pub fn take_bulk_visual_retirements(&self) -> HashMap<RouteId, RouteId> {
        std::mem::take(&mut self.state.borrow_mut().bulk_visual_retirements)
    }

    pub(crate) fn install_initial_routes(
        &self,
        routes: impl IntoIterator<Item = (Route, Option<PageKey>, Option<RestorableRoute>)>,
    ) -> Option<Vec<RouteId>> {
        let mut effects = CommitEffects {
            initial_adds: true,
            ..Default::default()
        };
        let mut ids = Vec::new();
        {
            let mut state = self.state.borrow_mut();
            if !state.routes.is_empty() {
                return None;
            }
            let mut previous: Option<Route> = None;
            for (mut route, key, restorable) in routes {
                route.assign_identity(next_route_id(&mut state));
                route.restoration_id = restorable.as_ref().map(|_| RouteRestorationId::default());
                ids.push(route.id);
                effects.events.push(NavigationEvent::Pushed {
                    route: route.clone(),
                    previous: previous.replace(route.clone()),
                });
                let lifetime = RouteLifetime::new().with_lifecycle(&route);
                state.routes.push(RouteEntry {
                    route,
                    restorable,
                    key,
                    page_based: false,
                    lifetime,
                });
            }
            effects.events.extend(Self::active_transition(
                None,
                state.routes.last().map(|entry| entry.route.clone()),
            ));
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
        }
        self.dispatch_effects(effects);
        Some(ids)
    }

    pub fn push(&self, route: Route) -> RouteId {
        self.push_entry(route, None, None)
    }
    /// Pushes a route and gives its caller a typed asynchronous result.
    /// The result is attached before observers can reenter and retire it.
    pub fn push_with_result<T: 'static>(&self, route: Route) -> PendingRoute<T> {
        self.push_with_completion(route, None, None)
    }

    /// Pushes a route with a typed pop result and a distinct wait for visual
    /// disposal. The presentation wait is registered before any observer
    /// can reenter navigation and belongs only to this installation.
    pub fn push_with_result_and_completion<T: 'static>(
        &self,
        route: Route,
    ) -> (PendingRoute<T>, RoutePresentationCompletion) {
        let (lifetime, result) = RouteLifetime::with_pending_result(None);
        let completion = RoutePresentationCompletion::new();
        let id = self.push_entry_with_presentation_completion(
            route,
            None,
            None,
            lifetime,
            Some(completion.clone()),
        );
        (PendingRoute { id, result }, completion)
    }

    /// Pushes a route whose result-less retirement reads a route-owned
    /// fallback. As with Flutter's `Route.currentResult`, the value is
    /// resolved when the route actually retires, not when it is pushed.
    /// An explicit result wins and a local-history-only Back does not
    /// evaluate the fallback or complete the caller.
    pub fn push_with_result_or_else<T: 'static>(
        &self,
        route: Route,
        default: impl FnOnce() -> Option<T> + 'static,
    ) -> PendingRoute<T> {
        self.push_with_completion(route, None, Some(Box::new(default)))
    }

    pub(crate) fn push_with_completion<T: 'static>(
        &self,
        route: Route,
        key: Option<PageKey>,
        default: Option<DefaultRouteResult<T>>,
    ) -> PendingRoute<T> {
        let (lifetime, result) = RouteLifetime::with_pending_result(default);
        let id = self.push_entry_with_lifetime(route, None, key, lifetime);
        PendingRoute { id, result }
    }

    /// Pushes a declarative page as a new route lifetime.
    ///
    /// Imperative pushes perform no identity validation: pushing the same
    /// key twice creates two live entries claiming it. A later keyed
    /// reconciliation keeps the topmost claim and drops the rest.
    pub fn push_page(&self, page: Page) -> RouteId {
        let key = page.key.clone();
        self.push_entry(page.into(), None, key)
    }

    /// Pushes a keyed page and gives its caller a typed route result.
    pub fn push_page_with_result<T: 'static>(&self, page: Page) -> PendingRoute<T> {
        let key = page.key.clone();
        self.push_with_completion(page.into(), key, None)
    }

    /// Pops the active route, then pushes a prepared page and returns
    /// its own result. A rejected pop never pushes the prepared page.
    pub fn pop_and_push_page_with_result<T: 'static>(&self, page: Page) -> Option<PendingRoute<T>> {
        let key = page.key.clone();
        self.pop_and_push_keyed_with_result(page.into(), key)
    }

    pub(crate) fn pop_and_push_keyed_with_result<T: 'static>(
        &self,
        route: Route,
        key: Option<PageKey>,
    ) -> Option<PendingRoute<T>> {
        match self.pop_reporting_mounted_scope(false, &mut None) {
            PopResult::Popped(_) | PopResult::HandledLocally => {
                Some(self.push_with_completion(route, key, None))
            }
            PopResult::Blocked | PopResult::Empty => None,
        }
    }

    pub(crate) fn push_entry(
        &self,
        route: Route,
        restorable: Option<RestorableRoute>,
        key: Option<PageKey>,
    ) -> RouteId {
        self.push_entry_with_lifetime(route, restorable, key, RouteLifetime::new())
    }

    fn push_entry_with_lifetime(
        &self,
        route: Route,
        restorable: Option<RestorableRoute>,
        key: Option<PageKey>,
        lifetime: RouteLifetime,
    ) -> RouteId {
        self.push_entry_with_presentation_completion(route, restorable, key, lifetime, None)
    }

    fn push_entry_with_presentation_completion(
        &self,
        mut route: Route,
        restorable: Option<RestorableRoute>,
        key: Option<PageKey>,
        lifetime: RouteLifetime,
        completion: Option<RoutePresentationCompletion>,
    ) -> RouteId {
        let (id, previous, route) = {
            let mut state = self.state.borrow_mut();
            let previous = state.routes.last().map(|entry| entry.route.clone());
            route.assign_identity(next_route_id(&mut state));
            if let Some(completion) = completion {
                route.lifecycle = Some(RouteLifecycleBinding::with_completion(
                    route.lifecycle.as_ref(),
                    completion,
                ));
            }
            route.restoration_id = restorable.as_ref().map(|_| RouteRestorationId::default());
            let id = route.id;
            let lifetime = lifetime.with_lifecycle(&route);
            state.routes.push(RouteEntry {
                route: route.clone(),
                restorable,
                key,
                page_based: false,
                lifetime,
            });
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
            (id, previous, route)
        };
        let mut effects = CommitEffects::default();
        effects.events.push(NavigationEvent::Pushed {
            route: route.clone(),
            previous: previous.clone(),
        });
        effects
            .events
            .extend(Self::active_transition(previous, Some(route)));
        self.dispatch_effects(effects);
        id
    }

    pub(crate) fn push_registered_restorable(
        &self,
        route: Route,
        recipe: RestorableRoute,
        key: Option<PageKey>,
    ) -> RouteId {
        self.push_entry(route, Some(recipe), key)
    }

    pub(crate) fn push_replacement_registered_restorable(
        &self,
        route: Route,
        recipe: RestorableRoute,
        key: Option<PageKey>,
    ) -> Option<RouteId> {
        self.replace_at(
            route,
            |state| state.routes.len().checked_sub(1),
            false,
            (key, Some(recipe)),
        )
        .map(|(_, id)| id)
    }

    pub(crate) fn pop_and_push_registered_restorable(
        &self,
        route: Route,
        recipe: RestorableRoute,
        key: Option<PageKey>,
    ) -> Option<RouteId> {
        match self.pop_reporting_mounted_scope(false, &mut None) {
            PopResult::Popped(_) | PopResult::HandledLocally => {
                Some(self.push_registered_restorable(route, recipe, key))
            }
            PopResult::Blocked | PopResult::Empty => None,
        }
    }

    pub(crate) fn replace_registered_restorable(
        &self,
        old: RouteId,
        route: Route,
        recipe: RestorableRoute,
        key: Option<PageKey>,
    ) -> Option<RouteId> {
        self.replace_at(
            route,
            |state| route_index(state, old),
            true,
            (key, Some(recipe)),
        )
        .map(|(_, id)| id)
    }

    pub(crate) fn route_below(&self, anchor: RouteId) -> Option<RouteId> {
        let state = self.state.borrow();
        let below = route_index(&state, anchor)?.checked_sub(1)?;
        Some(state.routes[below].route.id)
    }

    pub(crate) fn replace_registered_restorable_below(
        &self,
        anchor: RouteId,
        old: RouteId,
        route: Route,
        recipe: RestorableRoute,
        key: Option<PageKey>,
    ) -> Option<RouteId> {
        self.replace_at(
            route,
            |state| {
                let below = route_index(state, anchor)?.checked_sub(1)?;
                (state.routes[below].route.id == old).then_some(below)
            },
            true,
            (key, Some(recipe)),
        )
        .map(|(_, id)| id)
    }

    pub(crate) fn replace_with_restored_routes(&self, routes: Vec<(Route, RestorableRoute)>) {
        debug_assert!(!routes.is_empty());
        // Retired entries drop after the borrow ends: route children may
        // own application values whose destructors reenter the navigator.
        let (previous, current, retired, restored_adds) = {
            let mut state = self.state.borrow_mut();
            let previous = state.routes.last().map(|entry| entry.route.clone());
            let mut next = Vec::with_capacity(routes.len());
            let mut restored_adds = Vec::new();
            for (mut route, recipe) in routes {
                route.assign_identity(next_route_id(&mut state));
                route.restoration_id = Some(RouteRestorationId::default());
                let lifetime = RouteLifetime::new().with_lifecycle(&route);
                if route.lifecycle.is_some() {
                    restored_adds.push(route.clone());
                }
                next.push(RouteEntry {
                    route,
                    restorable: Some(recipe),
                    key: None,
                    page_based: false,
                    lifetime,
                });
            }
            let retired = std::mem::replace(&mut state.routes, next);
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
            let current = state.routes.last().map(|entry| entry.route.clone());
            (previous, current, retired, restored_adds)
        };
        let mut effects = CommitEffects {
            restored_adds,
            ..Default::default()
        };
        effects.lifetimes.extend(
            retired
                .iter()
                .map(|entry| RouteRetirement::from(entry.lifetime.clone())),
        );
        drop(retired);
        effects
            .events
            .extend(Self::active_transition(previous, current));
        self.dispatch_effects(effects);
    }

    pub(crate) fn replace_with_fallback(&self, page: Page) {
        let (previous, current, retired) = {
            let mut state = self.state.borrow_mut();
            let previous = state.routes.last().map(|entry| entry.route.clone());
            let id = next_route_id(&mut state);
            let retired = std::mem::replace(
                &mut state.routes,
                vec![RouteEntry {
                    route: Route {
                        id,
                        request_focus: page.request_focus,
                        directional_traversal_edge_behavior: page
                            .directional_traversal_edge_behavior,
                        diagnostic_kind: "Page",
                        transition_content_key: Some(GlobalKey::new()),
                        ..Route::new(page.name, page.child)
                    },
                    restorable: None,
                    key: None,
                    page_based: false,
                    lifetime: RouteLifetime::new(),
                }],
            );
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
            let current = state.routes.last().map(|entry| entry.route.clone());
            (previous, current, retired)
        };
        let mut effects = CommitEffects::default();
        effects.lifetimes.extend(
            retired
                .iter()
                .map(|entry| RouteRetirement::from(entry.lifetime.clone())),
        );
        drop(retired);
        effects
            .events
            .extend(Self::active_transition(previous, current));
        self.dispatch_effects(effects);
    }

    /// Installs a bridge that removes a route-specific restoration scope after
    /// a registered route is explicitly and permanently popped.
    ///
    /// The navigation crate does not own persistence storage, so applications
    /// or the runtime can wire this small callback to their restoration manager
    /// without creating a dependency cycle. The callback receives only a
    /// stable [`RouteScopeKey`], never a [`RouteId`] or live widget. A
    /// replaced bridge drops after the borrow ends, like pop guards.
    pub fn set_route_scope_cleanup(&self, cleanup: impl Fn(&RouteScopeKey) + 'static) {
        let retired = {
            let mut state = self.state.borrow_mut();
            state.route_scope_cleanup.replace(Rc::new(cleanup))
        };
        drop(retired);
    }

    /// Removes the optional route-scope cleanup bridge.
    pub fn clear_route_scope_cleanup(&self) {
        let retired = { self.state.borrow_mut().route_scope_cleanup.take() };
        drop(retired);
    }

    pub(crate) fn set_restoration_listener(
        &self,
        listener: &Rc<RestorationListener>,
        root: RestorationScope,
    ) {
        let mut state = self.state.borrow_mut();
        state.restoration_listener = Some(Rc::downgrade(listener));
        state.restoration_root = Some(root);
        state.revision = state.revision.checked_add(1).expect("revision exhausted");
    }

    pub(crate) fn detach_restoration_listener(&self, listener: &Rc<RestorationListener>) {
        let root = {
            let mut state = self.state.borrow_mut();
            let is_current = state
                .restoration_listener
                .as_ref()
                .is_some_and(|current| current.ptr_eq(&Rc::downgrade(listener)));
            if !is_current {
                return;
            }
            state.restoration_listener = None;
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
            state.restoration_root.take()
        };
        drop(root);
        self.refresh_restoration_ids();
    }

    /// Runtime boundary for a mounted route. The outer None means preserve
    /// ambient lookup; Some(None) deliberately disables descendant writes.
    #[doc(hidden)]
    pub fn route_restoration_context(&self, route: &Route) -> Option<Option<RestorationScope>> {
        let root = {
            let state = self.state.borrow();
            state
                .restoration_listener
                .as_ref()
                .filter(|listener| listener.strong_count() != 0)
                .and(state.restoration_root.as_ref())
                .cloned()
        };
        let status = route.restoration_scope_id();
        if root.is_none() && status.is_none() {
            return None;
        }
        Some(root.and_then(|root| {
            let eligible = status?.get()?;
            let (namespace, id) = match &route.page_restoration_key {
                Some(page) => ("pages", page.as_str()),
                None => ("routes", eligible.as_str()),
            };
            let key = RestorationKey::new(id).ok()?;
            let namespace = RestorationKey::new(namespace).expect("valid route scope prefix");
            Some(root.child(namespace).child(key))
        }))
    }

    fn publish_restoration(&self, pending: &mut Option<Box<dyn Any + Send>>) {
        let listener = self
            .state
            .borrow()
            .restoration_listener
            .as_ref()
            .and_then(std::rc::Weak::upgrade);
        if let Some(listener) = listener {
            deliver_isolated(pending, || listener(self));
        }
    }

    pub(crate) fn assign_automatic_restoration_ids(&self, next: &mut u64) -> bool {
        let mut state = self.state.borrow_mut();
        if !state.routes.iter().any(|entry| {
            entry
                .restorable
                .as_ref()
                .is_some_and(|recipe| recipe.scope_key.is_none())
        }) {
            return false;
        }
        let mut used: HashSet<_> = state
            .routes
            .iter()
            .filter_map(|entry| entry.restorable.as_ref()?.scope_key.clone())
            .collect();
        for entry in &mut state.routes {
            let Some(recipe) = &mut entry.restorable else {
                continue;
            };
            if recipe.scope_key.is_some() {
                continue;
            }
            loop {
                let key =
                    RouteScopeKey::new(format!("r+{next}")).expect("valid automatic scope key");
                *next = next
                    .checked_add(1)
                    .expect("navigator restoration IDs exhausted");
                if used.insert(key.clone()) {
                    recipe.scope_key = Some(key);
                    break;
                }
            }
        }
        true
    }

    pub(crate) fn refresh_restoration_ids(&self) {
        let mut pending = None;
        self.publish_restoration_ids(&mut pending);
        resume_isolated(pending);
    }

    fn publish_restoration_ids(&self, pending: &mut Option<Box<dyn Any + Send>>) {
        let notifications = {
            let mut state = self.state.borrow_mut();
            if state
                .restoration_listener
                .as_ref()
                .is_none_or(|listener| listener.strong_count() == 0)
                && state.active_restoration_ids.is_empty()
            {
                return;
            }
            let retired = std::mem::take(&mut state.active_restoration_ids);
            let mut active = Vec::new();
            let mut notifications = Vec::new();
            if state
                .restoration_listener
                .as_ref()
                .is_some_and(|listener| listener.strong_count() != 0)
            {
                let mut eligible = true;
                for entry in &state.routes {
                    let key = if entry.page_based {
                        let key = entry.route.page_restoration_key.as_ref().map(|key| {
                            RouteScopeKey::new(format!("p+{}", key.as_str()))
                                .expect("valid page scope")
                        });
                        eligible = key.is_some();
                        key
                    } else {
                        eligible &= entry.restorable.is_some();
                        eligible
                            .then(|| entry.restorable.as_ref()?.scope_key.clone())
                            .flatten()
                    };
                    if let Some((key, id)) = key.zip(entry.route.restoration_id.as_ref()) {
                        notifications.extend(id.set_without_notifying(Some(key)));
                        active.push((entry.route.id, id.clone()));
                    }
                }
            }
            let still_active = active.iter().map(|(id, _)| *id).collect::<HashSet<_>>();
            for (id, status) in retired {
                if !still_active.contains(&id) {
                    notifications.extend(status.set_without_notifying(None));
                }
            }
            state.active_restoration_ids = active;
            notifications
        };
        for source in notifications {
            deliver_isolated(pending, || source.notify());
        }
    }

    pub(crate) fn page_restoration_groups(&self) -> Vec<PageRestorationGroup> {
        let state = self.state.borrow();
        let mut groups = Vec::<PageRestorationGroup>::new();
        let mut collect = false;
        for entry in &state.routes {
            if entry.page_based {
                collect = false;
                if let Some(page) = entry.route.page_restoration_key.clone() {
                    groups.push(PageRestorationGroup {
                        page,
                        routes: Vec::new(),
                    });
                    collect = true;
                }
            } else if collect {
                if let Some(recipe) = &entry.restorable {
                    groups
                        .last_mut()
                        .expect("eligible page")
                        .routes
                        .push(recipe.clone());
                } else {
                    collect = false;
                }
            }
        }
        groups
    }

    pub(crate) fn has_declarative_pages(&self) -> bool {
        self.state
            .borrow()
            .routes
            .iter()
            .any(|entry| entry.page_based)
    }

    pub(crate) fn restore_page_attachments(
        &self,
        leading: Vec<RebuiltRestorableRoute>,
        mut groups: HashMap<RouteScopeKey, Vec<RebuiltRestorableRoute>>,
    ) -> usize {
        let (previous, current, retired, restored, restored_adds) = {
            let mut state = self.state.borrow_mut();
            // The caller has a real checkpoint. Its attached-route list is
            // authoritative even when each listed page has zero attachments.
            let previous = state.routes.last().map(|entry| entry.route.clone());
            let before = std::mem::take(&mut state.routes);
            let mut next = Vec::with_capacity(before.len() + leading.len());
            let mut retired = Vec::new();
            let mut restored_adds = Vec::new();
            let mut append = |state: &mut NavigatorState,
                              routes: Vec<RebuiltRestorableRoute>,
                              next: &mut Vec<RouteEntry>| {
                let count = routes.len();
                next.extend(routes.into_iter().map(|(mut route, recipe, key)| {
                    route.assign_identity(next_route_id(state));
                    route.restoration_id = Some(RouteRestorationId::default());
                    let lifetime = RouteLifetime::new().with_lifecycle(&route);
                    if route.lifecycle.is_some() {
                        restored_adds.push(route.clone());
                    }
                    RouteEntry {
                        route,
                        restorable: Some(recipe),
                        key,
                        page_based: false,
                        lifetime,
                    }
                }));
                count
            };
            let mut restored = append(&mut state, leading, &mut next);
            for previous in before {
                if previous.page_based {
                    let children = previous
                        .route
                        .page_restoration_key
                        .as_ref()
                        .and_then(|key| groups.remove(key));
                    next.push(previous);
                    if let Some(children) = children {
                        restored += append(&mut state, children, &mut next);
                    }
                } else {
                    retired.push(previous);
                }
            }
            state.routes = next;
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
            let current = state.routes.last().map(|entry| entry.route.clone());
            (previous, current, retired, restored, restored_adds)
        };
        let mut effects = CommitEffects {
            restored_adds,
            ..Default::default()
        };
        effects.lifetimes.extend(
            retired
                .iter()
                .map(|entry| RouteRetirement::from(entry.lifetime.clone())),
        );
        drop(retired);
        effects
            .events
            .extend(Self::active_transition(previous, current));
        self.dispatch_effects(effects);
        restored
    }

    pub(crate) fn route_for_restoration_id(&self, scope_key: &RouteScopeKey) -> Option<RouteId> {
        let state = self.state.borrow();
        state.active_restoration_ids.iter().find_map(|(id, scope)| {
            if scope.get().as_ref() != Some(scope_key) {
                return None;
            }
            let index = route_index(&state, *id)?;
            (!state.routes[index].page_based).then_some(*id)
        })
    }

    pub(crate) fn route_for_id(&self, id: RouteId) -> Option<Route> {
        let state = self.state.borrow();
        route_index(&state, id).map(|index| state.routes[index].route.clone())
    }

    pub(crate) fn contains_route(&self, id: RouteId) -> bool {
        route_index(&self.state.borrow(), id).is_some()
    }

    /// Returns the versioned persistence payload for the longest fully
    /// restorable stack prefix.
    ///
    /// Ordinary routes and all entries above the first ordinary route are
    /// intentionally omitted. This prevents a transient dialog, overlay, or
    /// unregistered page from being resurrected as an invalid partial stack at
    /// the next launch.
    #[must_use]
    pub fn restoration_snapshot(&self) -> NavigatorSnapshot {
        let state = self.state.borrow();
        let routes = state
            .routes
            .iter()
            .map(|entry| &entry.restorable)
            .take_while(|route| route.is_some())
            .flatten()
            .cloned()
            .collect::<Vec<_>>();
        NavigatorSnapshot {
            format_version: NAVIGATOR_SNAPSHOT_FORMAT_VERSION,
            active_route: routes.len().checked_sub(1),
            routes,
        }
    }

    /// Returns the restorable metadata for the current live route, if it was
    /// pushed through the route registry's restorable navigation API.
    #[must_use]
    pub fn current_restorable_route(&self) -> Option<RestorableRoute> {
        self.state
            .borrow()
            .routes
            .last()
            .and_then(|entry| entry.restorable.clone())
    }

    /// Replaces the serializable application state of the current registered
    /// route. A live restoration binding persists the updated recipe.
    ///
    /// This does not affect the live widget directly. Applications rebuild or
    /// update their page state normally, while only the declarative JSON value
    /// becomes available to the next process session.
    pub fn set_current_restorable_state(&self, value: Value) -> bool {
        let mut state = self.state.borrow_mut();
        let Some(entry) = state.routes.last_mut() else {
            return false;
        };
        let Some(route) = entry.restorable.as_mut() else {
            return false;
        };
        if route.state == value {
            return false;
        }
        route.state = value;
        state.revision = state.revision.checked_add(1).expect("revision exhausted");
        drop(state);
        let mut pending = None;
        self.publish_restoration(&mut pending);
        resume_isolated(pending);
        true
    }

    /// Applies an explicit Flutter-style pages configuration. The list
    /// must have at least one page and exactly one removal contract:
    /// either the legacy onPopPage or the current onDidRemovePage.
    /// Invalid input is reported in debug builds without changing the
    /// mounted history. Low-level [Self::set_pages] remains compatible
    /// with applications that intentionally manage an empty stack.
    pub fn set_declarative_pages(
        &self,
        pages: impl IntoIterator<Item = Page>,
    ) -> Result<(), DeclarativePagesError> {
        let pages: Vec<Page> = pages.into_iter().collect();
        let validation = if pages.is_empty() {
            Err(DeclarativePagesError::Empty)
        } else {
            let state = self.state.borrow();
            if state.on_did_remove_page.is_some() == state.legacy_on_pop_page.is_some() {
                Err(DeclarativePagesError::RemovalCallback)
            } else {
                Ok(())
            }
        };
        if let Err(error) = validation {
            if cfg!(debug_assertions) {
                let details =
                    incular_core::FlutterErrorDetails::from_error(&error.to_flutter_error())
                        .library("widget library");
                incular_core::FlutterError::report_error(&details);
            }
            return Err(error);
        }
        self.set_pages(pages)?;
        Ok(())
    }

    /// Reconciles the stack to declarative pages.
    ///
    /// Keyed pages claim their existing routes. Compatible unkeyed
    /// declarative pages can also reuse routes along the matching bottom
    /// and top edges, but unkeyed pages in the unmatched middle mount anew.
    /// A reused route retains its ID, restoration metadata, and scope data
    /// while its child, transition and presentation follow the latest page.
    /// Names are routing metadata, never identity.
    /// Unkeyed imperative routes pushed above a declarative page remain
    /// attached to that page if it survives, even when it changes order.
    /// They retire with their owning page when it is removed.
    ///
    /// The caller's iterator drains fully before any state is borrowed,
    /// so an iterator may inspect or mutate the navigator; those changes
    /// complete first and reconciliation then matches against the mutated
    /// stack. Identity validation runs before any mutation: a duplicated
    /// key rejects the whole update, leaving the stack, revision, and
    /// observers untouched.
    ///
    /// Claim lookup is indexed, not a repeated linear search: each live
    /// entry is visited once to build the table, then each page resolves
    /// in constant time. When several live entries claim one key (only
    /// possible through imperative pushes, which perform no identity
    /// validation), the topmost claim wins as the presented route; the
    /// others are dropped as unclaimed.
    pub fn set_pages(&self, pages: impl IntoIterator<Item = Page>) -> Result<(), DuplicatePageKey> {
        let pages: Vec<Page> = pages.into_iter().collect();
        let mut seen = HashSet::new();
        for page in &pages {
            if let Some(key) = &page.key
                && !seen.insert(key.clone())
            {
                return Err(DuplicatePageKey { key: key.clone() });
            }
        }
        let (
            previous_top,
            current_top,
            retired,
            retired_children,
            retired_owned,
            transition,
            observations,
        ) = {
            let mut state = self.state.borrow_mut();
            let previous_top = state.routes.last().map(|entry| entry.route.clone());
            let mut previous: Vec<Option<RouteEntry>> = std::mem::take(&mut state.routes)
                .into_iter()
                .map(Some)
                .collect();
            let previous_identity: Vec<_> = previous
                .iter()
                .flatten()
                .map(|entry| (entry.route.id, entry.page_based))
                .collect();
            let mut added = Vec::with_capacity(pages.len());
            let mut by_key: HashMap<PageKey, usize> = HashMap::new();
            for (index, entry) in previous.iter().enumerate() {
                if let Some(key) = entry.as_ref().and_then(|entry| entry.key.clone()) {
                    // Slots ascend, so the last claimant is topmost.
                    by_key.insert(key, index);
                }
            }
            let unkeyed = pages
                .iter()
                .any(|page| page.key.is_none())
                .then(|| match_unkeyed_page_edges(&pages, &previous, &by_key));
            let mut next = Vec::with_capacity(pages.len());
            // Replaced children retire outside the borrow below: assignment
            // would drop the old child here, where its destructor could
            // reenter the navigator. Top-route snapshots do not protect
            // non-top children. Transitions and presentations retire the
            // same way: overlay entries own widgets with the same hazard.
            let mut retired_children: Vec<Widget> = Vec::new();
            let mut retired_owned = Vec::new();
            for (page_index, page) in pages.into_iter().enumerate() {
                let claimed = match &page.key {
                    Some(key) => by_key.get(key).copied(),
                    None => unkeyed.as_ref().and_then(|slots| slots[page_index]),
                };
                if let Some(index) = claimed {
                    let mut entry = previous[index]
                        .take()
                        .expect("a claimed slot holds its entry exactly once");
                    // Matching keeps the lifetime; configuration follows
                    // the new page. A keyed imperative match is now part
                    // of the declarative history.
                    entry.page_based = true;
                    entry.route.name = page.name.clone();
                    entry.route.settings.rename(page.name.clone());
                    entry.route.page_restoration_key = page.restoration_id;
                    if entry.route.page_restoration_key.is_some() {
                        entry
                            .route
                            .restoration_id
                            .get_or_insert_with(RouteRestorationId::default);
                    }
                    entry.route.request_focus = page.request_focus;
                    entry.route.general_dialog = false;
                    // Delay drops of custom closures until the navigator's
                    // exclusive borrow ends.
                    let old_curve = entry.route.barrier_curve.take();
                    let old_barrier_builder = entry.route.barrier_builder.take();
                    entry.route.directional_traversal_edge_behavior =
                        page.directional_traversal_edge_behavior;
                    retired_children.push(std::mem::replace(&mut entry.route.child, page.child));
                    let old_transition =
                        std::mem::replace(&mut entry.route.transition, page.transition);
                    let old_presentation =
                        std::mem::replace(&mut entry.route.presentation, page.presentation);
                    let old_pop_policy =
                        std::mem::replace(&mut entry.route.page_pop_policy, page.pop_policy);
                    retired_owned.push((
                        old_transition,
                        old_presentation,
                        old_curve,
                        old_barrier_builder,
                        old_pop_policy,
                    ));
                    next.push(entry);
                    added.push(false);
                } else {
                    added.push(true);
                    let id = next_route_id(&mut state);
                    let restoration_id = page
                        .restoration_id
                        .as_ref()
                        .map(|_| RouteRestorationId::default());
                    next.push(RouteEntry {
                        route: Route {
                            id,
                            transition: page.transition,
                            presentation: page.presentation,
                            request_focus: page.request_focus,
                            directional_traversal_edge_behavior: page
                                .directional_traversal_edge_behavior,
                            diagnostic_kind: "Page",
                            transition_content_key: Some(GlobalKey::new()),
                            page_pop_policy: page.pop_policy,
                            restoration_id,
                            page_restoration_key: page.restoration_id,
                            ..Route::new(page.name, page.child)
                        },
                        restorable: None,
                        key: page.key,
                        page_based: true,
                        lifetime: RouteLifetime::of_page(page.ending),
                    });
                }
            }
            // In the original stack, each pageless route belongs to the
            // preceding declarative page, not the same numeric slot.
            // Incular's keyed imperative pages retain their existing
            // explicit-key claim rules and are not pageless attachments.
            let mut owner = None;
            let mut attachments: HashMap<RouteId, Vec<RouteEntry>> = HashMap::new();
            for (&(id, page_based), slot) in previous_identity.iter().zip(&mut previous) {
                if page_based {
                    owner = slot.is_none().then_some(id);
                } else if let Some(owner) = owner
                    && slot.as_ref().is_some_and(|entry| entry.key.is_none())
                    && let Some(entry) = slot.take()
                {
                    attachments.entry(owner).or_default().push(entry);
                }
            }
            if !attachments.is_empty() {
                let attachment_count: usize = attachments.values().map(Vec::len).sum();
                let mut stacked = Vec::with_capacity(next.len() + attachment_count);
                let mut stacked_added = Vec::with_capacity(stacked.capacity());
                for (entry, added) in next.into_iter().zip(added) {
                    let attached = attachments.remove(&entry.route.id);
                    stacked.push(entry);
                    stacked_added.push(added);
                    if let Some(attached) = attached {
                        stacked_added.resize(stacked_added.len() + attached.len(), false);
                        stacked.extend(attached);
                    }
                }
                next = stacked;
                added = stacked_added;
            }
            // Unmatched entries retire outside the borrow below, without
            // the pop-only scope bridge: declarative reconciliation retains
            // persisted scope data by design.
            // Flutter `locationToExitingPageRoute`: each removed route sits
            // above the nearest kept route below it in the old stack.
            let mut location = None;
            let mut exiting = Vec::new();
            let mut retires_local_history = false;
            for ((id, _), slot) in previous_identity.iter().zip(&previous) {
                match slot {
                    None => location = Some(*id),
                    Some(entry) => {
                        retires_local_history |= entry.lifetime.handles_pop_internally();
                        exiting.push((
                            entry.route.id,
                            entry.route.name.clone(),
                            entry.key.clone(),
                            location,
                        ));
                    }
                }
            }
            let changed_entries = !exiting.is_empty() || added.iter().any(|added| *added);
            let needs_observations = changed_entries
                && (state
                    .observers
                    .iter()
                    .any(|observer| observer.strong_count() != 0)
                    || state
                        .route_pair_observers
                        .iter()
                        .any(|observer| observer.strong_count() != 0));
            let observations = needs_observations.then(|| {
                observations::PageObservations::capture(
                    &previous_identity,
                    &previous,
                    &next,
                    &added,
                )
            });
            let transition =
                (state.records_page_transitions || retires_local_history || needs_observations)
                    .then(|| {
                        PageTransition::new(
                            next.iter().zip(&added).map(|(entry, added)| {
                                (
                                    entry.route.id,
                                    entry.route.name.clone(),
                                    entry.key.clone(),
                                    *added,
                                )
                            }),
                            exiting,
                        )
                    });
            let retired: Vec<RouteEntry> = previous.into_iter().flatten().collect();
            state.routes = next;
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
            let current_top = state.routes.last().map(|entry| entry.route.clone());
            (
                previous_top,
                current_top,
                retired,
                retired_children,
                retired_owned,
                transition,
                observations,
            )
        };
        let decisions = transition.map(|mut transition| {
            // The delegate is application code: it runs without a borrow,
            // after the stack has changed and before observers hear of it.
            let delegate = self.state.borrow().transition_delegate.clone();
            if let Some(delegate) = delegate {
                delegate.resolve(&mut transition);
            }
            transition.decisions()
        });
        let mut effects = CommitEffects::default();
        if let Some(observations) = observations {
            effects.events = observations.into_events(decisions.as_ref());
        }
        // Flutter's markForPop drains local back entries before popping
        // the page. A mark-for-complete detaches them without those pops.
        for entry in &retired {
            let pop_local_history = decisions
                .as_ref()
                .and_then(|decisions| decisions.exiting(entry.route.id))
                .is_some_and(|(action, _)| action.animates());
            effects.lifetimes.push(RouteRetirement {
                lifetime: entry.lifetime.clone(),
                result: None,
                pop_local_history,
                notify_pop: false,
            });
        }
        if let Some(decisions) = decisions {
            let mut state = self.state.borrow_mut();
            if state.records_page_transitions {
                let live: HashSet<RouteId> =
                    state.routes.iter().map(|entry| entry.route.id).collect();
                state.page_transitions.merge(decisions, &live);
            }
        }
        drop(retired);
        drop(retired_children);
        drop(retired_owned);
        effects
            .events
            .extend(Self::active_transition(previous_top, current_top));
        self.dispatch_effects(effects);
        Ok(())
    }
    /// Binds the retained widget dispatcher for one route without letting
    /// the route keep a mounted outlet or its widget registrations alive.
    #[doc(hidden)]
    pub fn bind_mounted_pop_scope(
        &self,
        route: RouteId,
        dispatcher: &Rc<incular_widgets::NavigationBackButtonDispatcher>,
    ) {
        let mut state = self.state.borrow_mut();
        state
            .mounted_pop_scopes
            .retain(|_, scope| scope.strong_count() != 0);
        state
            .mounted_pop_scopes
            .insert(route, Rc::downgrade(dispatcher));
    }

    pub(crate) fn mounted_pop_scope(
        &self,
        route: RouteId,
    ) -> Option<Rc<incular_widgets::NavigationBackButtonDispatcher>> {
        self.state
            .borrow()
            .mounted_pop_scopes
            .get(&route)?
            .upgrade()
    }

    #[doc(hidden)]
    #[must_use]
    pub fn has_mounted_will_pop_callbacks(&self) -> bool {
        let scope = {
            let state = self.state.borrow();
            state
                .routes
                .last()
                .and_then(|route| state.mounted_pop_scopes.get(&route.route.id))
                .and_then(std::rc::Weak::upgrade)
        };
        scope.is_some_and(|scope| scope.has_will_pop_callbacks())
    }

    #[doc(hidden)]
    pub fn owns_current_mounted_pop_scope(
        &self,
        scope: &Rc<incular_widgets::NavigationBackButtonDispatcher>,
    ) -> bool {
        let state = self.state.borrow();
        state
            .routes
            .last()
            .and_then(|route| state.mounted_pop_scopes.get(&route.route.id))
            .is_some_and(|bound| bound.ptr_eq(&Rc::downgrade(scope)))
    }

    fn begin_will_pop_decision(
        &self,
    ) -> Option<impl Future<Output = Option<Navigator>> + 'static + use<>> {
        let route = self.current()?.id;
        let scope = self.mounted_pop_scope(route)?;
        let scope_identity = Rc::downgrade(&scope);
        let callbacks = scope.snapshot_will_pop()?;
        let navigator = self.downgrade();
        Some(async move {
            if !callbacks.await {
                return None;
            }
            let navigator = navigator.upgrade()?;
            if navigator.current()?.id != route {
                return None;
            }
            let current_scope = navigator.mounted_pop_scope(route)?;
            Rc::ptr_eq(&current_scope, &scope_identity.upgrade()?).then_some(navigator)
        })
    }

    /// Like `maybe_pop`, also awaiting a mounted WillPopScope when present.
    pub async fn maybe_pop_async(&self) -> PopResult {
        if let Some(decision) = self.begin_will_pop_decision() {
            match decision.await {
                Some(navigator) => navigator.pop_reporting_mounted_scope(true, &mut None),
                None => PopResult::Blocked,
            }
        } else {
            self.maybe_pop()
        }
    }

    /// Awaits legacy vetoes while retaining the caller's typed result.
    pub async fn maybe_pop_async_with_result<T: 'static>(&self, value: T) -> Result<Route, T> {
        let type_mismatch = self.state.borrow().routes.last().is_some_and(|top| {
            top.lifetime
                .expected_pop_type()
                .or_else(|| {
                    top.page_based
                        .then(|| top.route.page_pop_policy.result_type_info())
                        .flatten()
                })
                .is_some_and(|expected| expected.id != TypeId::of::<T>())
        });
        if type_mismatch {
            return Err(value);
        }
        if let Some(decision) = self.begin_will_pop_decision() {
            return match decision.await {
                Some(navigator) => navigator.pop_reporting_typed_result(true, value),
                None => Err(value),
            };
        }
        self.maybe_pop_with_result(value)
    }

    /// Attempts a guarded pop. A mounted PopScope may reject it even
    /// when routes remain. A sole mounted route without a veto or local
    /// history bubbles rather than consuming Back.
    pub fn maybe_pop(&self) -> PopResult {
        if self.has_mounted_will_pop_callbacks() {
            return PopResult::Blocked;
        }
        self.pop_reporting_mounted_scope(true, &mut None)
    }

    /// Attempts a guarded pop with a typed result. A veto, type mismatch
    /// or bubbling root returns the unchanged object to its caller.
    pub fn maybe_pop_with_result<T: 'static>(&self, value: T) -> Result<Route, T> {
        if self.has_mounted_will_pop_callbacks() {
            return Err(value);
        }
        self.pop_reporting_typed_result(true, value)
    }

    /// Pops the current route with a result. A registered navigator guard,
    /// an empty stack or a type mismatch leaves the result with the caller.
    pub fn pop_with_result<T: 'static>(&self, value: T) -> Result<Route, T> {
        self.pop_reporting_typed_result(false, value)
    }

    /// Attempts a guarded typed pop and diagnoses a type mismatch before
    /// evaluating guards, notifying a mounted PopScope, or touching history.
    pub fn try_maybe_pop_with_result<T: fmt::Debug + 'static>(
        &self,
        value: T,
    ) -> Result<Route, NavigatorPopResultError<T>> {
        self.try_pop_reporting_typed_result(true, value)
    }

    /// Attempts a direct typed pop with a structured framework diagnostic
    /// on mismatch. The error still owns the original result.
    pub fn try_pop_with_result<T: fmt::Debug + 'static>(
        &self,
        value: T,
    ) -> Result<Route, NavigatorPopResultError<T>> {
        self.try_pop_reporting_typed_result(false, value)
    }

    fn try_pop_reporting_typed_result<T: fmt::Debug + 'static>(
        &self,
        respect_widget_veto: bool,
        value: T,
    ) -> Result<Route, NavigatorPopResultError<T>> {
        let mismatch = {
            let state = self.state.borrow();
            state.routes.last().and_then(|top| {
                let expected = top.lifetime.expected_pop_type().or_else(|| {
                    top.page_based
                        .then(|| top.route.page_pop_policy.result_type_info())
                        .flatten()
                })?;
                (expected.id != TypeId::of::<T>()).then(|| (top.route.clone(), expected))
            })
        };
        if let Some((route, expected)) = mismatch {
            let method = if respect_widget_veto {
                "maybePop"
            } else {
                "pop"
            };
            let diagnostic = diagnose_type_mismatch(method, &route, expected, &value);
            return Err(NavigatorPopResultError::TypeMismatch { value, diagnostic });
        }
        if respect_widget_veto && self.has_mounted_will_pop_callbacks() {
            return Err(NavigatorPopResultError::NotPopped(value));
        }
        self.pop_reporting_typed_result(respect_widget_veto, value)
            .map_err(NavigatorPopResultError::NotPopped)
    }

    fn pop_reporting_typed_result<T: 'static>(
        &self,
        respect_widget_veto: bool,
        value: T,
    ) -> Result<Route, T> {
        let mut result: Option<Box<dyn Any>> = Some(Box::new(value));
        match self.pop_reporting_mounted_scope(respect_widget_veto, &mut result) {
            PopResult::Popped(route) => Ok(*route),
            PopResult::HandledLocally | PopResult::Blocked | PopResult::Empty => {
                Err(uncommitted_result(&mut result))
            }
        }
    }

    /// [`Self::pop`], with what came of it, and with a value for the route, if
    /// that is a type it takes.
    pub(crate) fn pop_with_any_result(&self, mut value: Option<Box<dyn Any>>) -> PopResult {
        self.pop_reporting_mounted_scope(false, &mut value)
    }

    /// Whether the page with this key is the top route.
    pub(crate) fn has_on_top(&self, page: &PageKey) -> bool {
        let state = self.state.borrow();
        let top = state.routes.last();
        top.is_some_and(|top| top.key.as_ref() == Some(page))
    }

    fn pop_reporting_mounted_scope(
        &self,
        respect_widget_veto: bool,
        result: &mut Option<Box<dyn Any>>,
    ) -> PopResult {
        let observed = {
            let state = self.state.borrow();
            state.routes.last().map(|top| {
                let scope = state
                    .mounted_pop_scopes
                    .get(&top.route.id)
                    .and_then(std::rc::Weak::upgrade);
                let page = top.page_based.then(|| top.route.page_pop_policy.clone());
                ((top.route.id, state.revision), scope, page)
            })
        };
        let Some((expected, scope, page)) = observed else {
            return PopResult::Empty;
        };
        // Check the page first, including a root that would otherwise
        // bubble. The permission callback runs without borrowing the stack.
        if respect_widget_veto {
            if page.as_ref().is_some_and(|page| !page.permits())
                || scope
                    .as_ref()
                    .is_some_and(|scope| scope.has_blocking_pop_guard())
            {
                report_page_pop_failure(&page, &scope, true, result.as_deref());
                return PopResult::Blocked;
            }
            if (scope.is_some() || page.is_some()) && !self.can_pop() {
                return PopResult::Empty;
            }
        }
        let Ok(attempt) = self.pop_current_with_scope(Some(expected), result, scope.clone()) else {
            return PopResult::Blocked;
        };
        if matches!(attempt, PopResult::Blocked | PopResult::HandledLocally) {
            report_page_pop_failure(
                &page,
                &scope,
                matches!(attempt, PopResult::Blocked),
                result.as_deref(),
            );
        }
        attempt
    }

    pub(crate) fn pop_without_mounted_observers(&self) -> Result<PopResult, LegacyPageVeto> {
        let (expected, can_pop, policy) = {
            let state = self.state.borrow();
            let Some(top) = state.routes.last() else {
                return Ok(PopResult::Empty);
            };
            (
                (top.route.id, state.revision),
                state.routes.len() > 1 || top.lifetime.handles_pop_internally(),
                top.page_based.then(|| top.route.page_pop_policy.clone()),
            )
        };
        if let Some(policy) = policy
            && !policy.permits()
        {
            policy.report(false, None);
            return Ok(PopResult::Blocked);
        }
        if !can_pop {
            return Ok(PopResult::Empty);
        }
        self.pop_current_with_scope(Some(expected), &mut None, None)
    }

    fn current_page_pop_policy(&self) -> Option<PagePopPolicy> {
        let state = self.state.borrow();
        let top = state.routes.last().filter(|top| top.page_based)?;
        Some(top.route.page_pop_policy.clone())
    }

    /// Whether the current declarative page explicitly prevents a guarded pop.
    #[doc(hidden)]
    pub fn current_page_blocks_pop(&self) -> bool {
        self.current_page_pop_policy()
            .is_some_and(|page| !page.permits())
    }

    fn pop_current(
        &self,
        expected: Option<(RouteId, u64)>,
        result: &mut Option<Box<dyn Any>>,
    ) -> PopResult {
        self.pop_current_with_scope(expected, result, None)
            .unwrap_or(PopResult::Blocked)
    }

    fn pop_current_with_scope(
        &self,
        expected: Option<(RouteId, u64)>,
        result: &mut Option<Box<dyn Any>>,
        pop_scope: Option<Rc<incular_widgets::NavigationBackButtonDispatcher>>,
    ) -> Result<PopResult, LegacyPageVeto> {
        let (candidate, guard, legacy, revision) = {
            let state = self.state.borrow();
            let Some(top) = state.routes.last() else {
                return Ok(PopResult::Empty);
            };
            if expected.is_some_and(|expected| expected != (top.route.id, state.revision))
                || (!top.lifetime.handles_pop_internally()
                    && result.as_deref().is_some_and(|value| {
                        !top.lifetime.accepts_pop_result(
                            value.type_id(),
                            top.page_based
                                .then(|| top.route.page_pop_policy.result_type())
                                .flatten(),
                        )
                    }))
            {
                return Ok(PopResult::Blocked);
            }
            (
                top.route.clone(),
                state.pop_guard.clone(),
                top.page_based
                    .then(|| state.legacy_on_pop_page.clone())
                    .flatten(),
                state.revision,
            )
        };
        if guard.is_some_and(|guard| guard(&candidate) == PopDecision::Deny) {
            return Ok(PopResult::Blocked);
        }
        if let Some(callback) = &legacy
            && (self.revision() != revision || !callback(&candidate, result.as_deref()))
        {
            return Err(LegacyPageVeto);
        }
        let (route, lifetime, cleanup, page_removal, page_pop) = {
            let mut state = self.state.borrow_mut();
            if state.revision != revision
                || state.routes.last().map(|entry| entry.route.id) != Some(candidate.id)
            {
                return if legacy.is_some() {
                    Err(LegacyPageVeto)
                } else {
                    Ok(PopResult::Blocked)
                };
            }
            let local = state
                .routes
                .last()
                .and_then(|entry| entry.lifetime.state.borrow_mut().local_history.pop());
            if let Some(local) = local {
                state.revision = state.revision.checked_add(1).expect("revision exhausted");
                drop(state);
                let mut pending = None;
                self.publish_modal_changes(&mut pending);
                if let Some(lifecycle) = &candidate.lifecycle {
                    deliver_isolated(&mut pending, || {
                        lifecycle.notify(RouteLifecycle::Popped {
                            result: result.as_deref(),
                            handled_locally: true,
                        })
                    });
                }
                deliver_isolated(&mut pending, move || local.notify_removed());
                resume_isolated(pending);
                return Ok(PopResult::HandledLocally);
            }
            let entry = state
                .routes
                .pop()
                .expect("a non-empty guarded navigator must remain non-empty");
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
            let cleanup = entry
                .restorable
                .as_ref()
                .filter(|route| route.removes_scope_on_pop())
                .and_then(|route| route.scope_key.clone())
                .zip(state.route_scope_cleanup.clone());
            let page_removal = entry.page_removal(state.on_did_remove_page.as_ref());
            let page_pop = entry
                .page_based
                .then(|| entry.route.page_pop_policy.clone());
            (entry.route, entry.lifetime, cleanup, page_removal, page_pop)
        };
        let current = self.current();
        let mut effects = CommitEffects {
            page_removal,
            reported_pop_scope: pop_scope,
            reported_page_pop: page_pop,
            ..CommitEffects::default()
        };
        effects.cleanups.extend(cleanup);
        effects.lifetimes.push(RouteRetirement {
            lifetime,
            result: result.take(),
            pop_local_history: false,
            notify_pop: true,
        });
        effects.events.push(NavigationEvent::Popped {
            route: route.clone(),
            previous: current.clone(),
        });
        effects
            .events
            .extend(Self::active_transition(Some(route.clone()), current));
        self.dispatch_effects(effects);
        Ok(PopResult::Popped(Box::new(route)))
    }
    pub fn pop(&self) -> Option<Route> {
        match self.pop_reporting_mounted_scope(false, &mut None) {
            PopResult::Popped(route) => Some(*route),
            PopResult::HandledLocally | PopResult::Blocked | PopResult::Empty => None,
        }
    }
    /// Replaces the guarded top route. Returns `None` without replacing when
    /// a guard denies the operation or mutates the stack during its callback.
    pub fn replace(&self, route: Route) -> Option<Route> {
        let (candidate, guard, revision) = {
            let state = self.state.borrow();
            (
                state.routes.last().map(|entry| entry.route.clone()),
                state.pop_guard.clone(),
                state.revision,
            )
        };
        let Some(candidate) = candidate else {
            self.push(route);
            return None;
        };
        if guard.is_some_and(|guard| guard(&candidate) == PopDecision::Deny) {
            return None;
        }
        self.replace_at(
            route,
            |state| {
                (state.revision == revision
                    && state.routes.last().map(|entry| entry.route.id) == Some(candidate.id))
                .then(|| state.routes.len() - 1)
            },
            false,
            (None, None),
        )
        .map(|(previous, _)| previous)
    }

    /// Replaces a live route in place without consulting the pop guard or
    /// running a push/reverse transition. Its pending result completes with
    /// no value. Returns None if the target is no longer in this navigator.
    pub fn replace_route(&self, old: RouteId, route: Route) -> Option<Route> {
        self.replace_at(route, |state| route_index(state, old), true, (None, None))
            .map(|(previous, _)| previous)
    }

    /// Replaces a live route in place and exposes the incoming route's
    /// independently typed result, without an entrance animation.
    pub fn replace_route_with_pending_result<T: 'static>(
        &self,
        old: RouteId,
        route: Route,
    ) -> Option<PendingRoute<T>> {
        let (lifetime, result) = RouteLifetime::with_pending_result(None);
        let (_, id) = self.replace_at_with_results(
            route,
            |state| route_index(state, old),
            true,
            (None, None),
            lifetime,
            &mut None,
        )?;
        Some(PendingRoute { id, result })
    }

    /// Replaces the route immediately below the live anchor, leaving the
    /// anchor and the active route unchanged.
    pub fn replace_route_below(&self, anchor: RouteId, route: Route) -> Option<Route> {
        self.replace_at(
            route,
            |state| route_index(state, anchor)?.checked_sub(1),
            true,
            (None, None),
        )
        .map(|(previous, _)| previous)
    }

    /// Pushes the prepared page as the top replacement and returns its
    /// result. The displaced route completes without a supplied value.
    pub fn push_replacement_page_with_result<T: 'static>(
        &self,
        page: Page,
    ) -> Option<PendingRoute<T>> {
        let key = page.key.clone();
        self.replace_keyed_with_pending(page.into(), key, &mut None)
    }

    /// Gives the displaced route its typed result while preparing an
    /// independent waiter for the replacement. A missing or mismatched
    /// predecessor leaves the stack and caller's value untouched.
    pub fn push_replacement_page_with_results<T: 'static, U: 'static>(
        &self,
        page: Page,
        outgoing: U,
    ) -> Result<PendingRoute<T>, U> {
        let key = page.key.clone();
        self.replace_keyed_with_results(page.into(), key, outgoing)
    }

    pub(crate) fn replace_keyed_with_results<T: 'static, U: 'static>(
        &self,
        route: Route,
        key: Option<PageKey>,
        outgoing: U,
    ) -> Result<PendingRoute<T>, U> {
        let mut outgoing: Option<Box<dyn Any>> = Some(Box::new(outgoing));
        self.replace_keyed_with_pending(route, key, &mut outgoing)
            .ok_or_else(|| uncommitted_result(&mut outgoing))
    }

    pub(crate) fn replace_keyed_with_pending<T: 'static>(
        &self,
        route: Route,
        key: Option<PageKey>,
        outgoing: &mut Option<Box<dyn Any>>,
    ) -> Option<PendingRoute<T>> {
        let (lifetime, result) = RouteLifetime::with_pending_result(None);
        let (_, id) = self.replace_at_with_results(
            route,
            |state| state.routes.len().checked_sub(1),
            false,
            (key, None),
            lifetime,
            outgoing,
        )?;
        Some(PendingRoute { id, result })
    }

    fn replace_at(
        &self,
        route: Route,
        select: impl FnOnce(&NavigatorState) -> Option<usize>,
        immediate: bool,
        metadata: (Option<PageKey>, Option<RestorableRoute>),
    ) -> Option<(Route, RouteId)> {
        self.replace_at_with_results(
            route,
            select,
            immediate,
            metadata,
            RouteLifetime::new(),
            &mut None,
        )
    }

    fn replace_at_with_results(
        &self,
        mut route: Route,
        select: impl FnOnce(&NavigatorState) -> Option<usize>,
        immediate: bool,
        (key, restorable): (Option<PageKey>, Option<RestorableRoute>),
        lifetime: RouteLifetime,
        outgoing: &mut Option<Box<dyn Any>>,
    ) -> Option<(Route, RouteId)> {
        let (previous, previous_lifetime, previous_top, current_top, cleanup, page_removal) = {
            let mut state = self.state.borrow_mut();
            let index = select(&state)?;
            let previous = &state.routes[index];
            if let Some(value) = outgoing.as_deref()
                && !previous.lifetime.accepts_pop_result(
                    value.type_id(),
                    previous
                        .page_based
                        .then(|| previous.route.page_pop_policy.result_type())
                        .flatten(),
                )
            {
                return None;
            }
            let previous_top = state.routes.last().map(|entry| entry.route.clone());
            let cleanup = scope_cleanup(&state, &state.routes[index]);
            route.assign_identity(next_route_id(&mut state));
            route.restoration_id = restorable.as_ref().map(|_| RouteRestorationId::default());
            let lifetime = lifetime.with_lifecycle(&route);
            let previous = std::mem::replace(
                &mut state.routes[index],
                RouteEntry {
                    route: route.clone(),
                    restorable,
                    key,
                    page_based: false,
                    lifetime,
                },
            );
            if immediate && state.records_page_transitions {
                let below = index
                    .checked_sub(1)
                    .map(|index| state.routes[index].route.id);
                state.page_transitions.record_immediate_replacement(
                    previous.route.id,
                    route.id,
                    below,
                );
            }
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
            let current_top = state.routes.last().map(|entry| entry.route.clone());
            let page_removal = previous.page_removal(state.on_did_remove_page.as_ref());
            (
                previous.route,
                previous.lifetime,
                previous_top,
                current_top,
                cleanup,
                page_removal,
            )
        };
        let mut effects = CommitEffects {
            page_removal,
            ..CommitEffects::default()
        };
        effects.cleanups.extend(cleanup);
        effects.lifetimes.push(RouteRetirement {
            lifetime: previous_lifetime,
            result: outgoing.take(),
            pop_local_history: false,
            notify_pop: false,
        });
        let new = route.id;
        effects.events.push(NavigationEvent::Replaced {
            previous: previous.clone(),
            route,
        });
        effects
            .events
            .extend(Self::active_transition(previous_top, current_top));
        self.dispatch_effects(effects);
        Some((previous, new))
    }
    /// Removes the route with `id` from anywhere in the stack, as Flutter's
    /// `removeRoute` does: immediately, without the pop guard. Removing the
    /// top route changes the active route. Returns the removed route, or
    /// `None` when no live route has `id`.
    pub fn remove_route(&self, id: RouteId) -> Option<Route> {
        self.remove_at(|state| route_index(state, id), &mut None)
    }

    /// Removes a route and completes its caller with a typed value. On an
    /// absent route or result-type mismatch, leaves the stack untouched and
    /// returns the value to the caller.
    pub fn remove_route_with_result<T: 'static>(&self, id: RouteId, value: T) -> Result<Route, T> {
        self.remove_at_with_result(|state| route_index(state, id), value)
    }

    /// Flutter `removeRouteBelow`: removes the route directly below the route
    /// `anchor`. Returns the removed route, or `None` when `anchor` is absent
    /// or is the bottom route.
    pub fn remove_route_below(&self, anchor: RouteId) -> Option<Route> {
        self.remove_at(
            |state| route_index(state, anchor)?.checked_sub(1),
            &mut None,
        )
    }

    /// Removes the route below the anchor and completes that route's result.
    /// The anchor itself stays on the stack. A missing target or wrong
    /// result type leaves both routes unchanged.
    pub fn remove_route_below_with_result<T: 'static>(
        &self,
        anchor: RouteId,
        value: T,
    ) -> Result<Route, T> {
        self.remove_at_with_result(|state| route_index(state, anchor)?.checked_sub(1), value)
    }

    fn remove_at_with_result<T: 'static>(
        &self,
        select: impl FnOnce(&NavigatorState) -> Option<usize>,
        value: T,
    ) -> Result<Route, T> {
        let mut result: Option<Box<dyn Any>> = Some(Box::new(value));
        self.remove_at(select, &mut result)
            .ok_or_else(|| uncommitted_result(&mut result))
    }

    /// Removes the entry in one commit, without a pop or reverse transition.
    fn remove_at(
        &self,
        select: impl FnOnce(&NavigatorState) -> Option<usize>,
        result: &mut Option<Box<dyn Any>>,
    ) -> Option<Route> {
        let (route, lifetime, cleanup, previous, previous_top, current_top) = {
            let mut state = self.state.borrow_mut();
            let index = select(&state)?;
            if let Some(value) = result.as_deref()
                && !state.routes[index].lifetime.accepts_result(value.type_id())
            {
                return None;
            }
            let previous_top = state.routes.last().map(|entry| entry.route.clone());
            let previous = index
                .checked_sub(1)
                .map(|index| state.routes[index].route.clone());
            let cleanup = scope_cleanup(&state, &state.routes[index]);
            let entry = state.routes.remove(index);
            if state.records_page_transitions {
                state.page_transitions.record_immediate_removal(
                    entry.route.id,
                    previous.as_ref().map(|route| route.id),
                );
            }
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
            let current_top = state.routes.last().map(|entry| entry.route.clone());
            (
                entry.route,
                entry.lifetime,
                cleanup,
                previous,
                previous_top,
                current_top,
            )
        };
        let mut effects = CommitEffects::default();
        effects.cleanups.extend(cleanup);
        effects.lifetimes.push(RouteRetirement {
            lifetime,
            result: result.take(),
            pop_local_history: false,
            notify_pop: false,
        });
        effects.events.push(NavigationEvent::Removed {
            route: route.clone(),
            previous,
        });
        effects
            .events
            .extend(Self::active_transition(previous_top, current_top));
        self.dispatch_effects(effects);
        Some(route)
    }

    /// Flutter `popUntil`: pops the top route while `predicate` rejects it.
    /// Each pop goes through the pop guard, so a guard can stop the walk.
    /// Returns `true` when the top route satisfies `predicate` at the end.
    pub fn pop_until(&self, predicate: impl Fn(&Route) -> bool) -> bool {
        loop {
            let Some(top) = self.current() else {
                return false;
            };
            if predicate(&top) {
                return true;
            }
            if !matches!(
                self.pop_reporting_mounted_scope(false, &mut None),
                PopResult::Popped(_) | PopResult::HandledLocally
            ) {
                return false;
            }
        }
    }

    /// Pops until the predicate accepts the current route. Only the route
    /// immediately preceding that destination gets the result. Earlier
    /// pops complete without a value.
    ///
    /// Returns the unused result when no route receives it (including when
    /// the destination was already current, navigation was blocked or the
    /// recipient expected another type). Already committed pops are retained.
    pub fn pop_until_with_result<T: 'static>(
        &self,
        predicate: impl Fn(&Route) -> bool,
        value: T,
    ) -> Option<T> {
        loop {
            let (current, next, revision, handles_locally) = {
                let state = self.state.borrow();
                let Some(current) = state.routes.last() else {
                    return Some(value);
                };
                let next = state
                    .routes
                    .len()
                    .checked_sub(2)
                    .map(|index| state.routes[index].route.clone());
                (
                    current.route.clone(),
                    next,
                    state.revision,
                    current.lifetime.handles_pop_internally(),
                )
            };
            if predicate(&current) {
                return Some(value);
            }
            let expected = Some((current.id, revision));
            if !handles_locally && next.as_ref().is_some_and(&predicate) {
                let mut result: Option<Box<dyn Any>> = Some(Box::new(value));
                return match self.pop_current(expected, &mut result) {
                    PopResult::Popped(_) => {
                        // An observer may have navigated during delivery.
                        // Continue checking the live stack, but never
                        // deliver the consumed result to a second route.
                        self.pop_until(predicate);
                        None
                    }
                    PopResult::HandledLocally | PopResult::Blocked | PopResult::Empty => {
                        Some(uncommitted_result(&mut result))
                    }
                };
            }
            if !matches!(
                self.pop_current(expected, &mut None),
                PopResult::Popped(_) | PopResult::HandledLocally
            ) {
                return Some(value);
            }
        }
    }

    /// Flutter `pushAndRemoveUntil`: pushes `route`, then removes the routes
    /// below it, top-down, until `predicate` accepts one. Logical removal
    /// and result completion are immediate; a presenter can retain the
    /// outgoing widgets until the new route's animation ends.
    pub fn push_and_remove_until(
        &self,
        route: Route,
        predicate: impl Fn(&Route) -> bool,
    ) -> RouteId {
        self.push_and_remove_until_with_recipe(route, None, None, predicate)
    }

    /// Pushes a route with a typed result, then retires the histories
    /// above the matching predecessor.
    pub fn push_and_remove_until_with_result<T: 'static>(
        &self,
        route: Route,
        predicate: impl Fn(&Route) -> bool,
    ) -> PendingRoute<T> {
        self.push_keyed_and_remove_until_with_result(route, None, predicate)
    }

    pub(crate) fn push_keyed_and_remove_until_with_result<T: 'static>(
        &self,
        route: Route,
        key: Option<PageKey>,
        predicate: impl Fn(&Route) -> bool,
    ) -> PendingRoute<T> {
        let (lifetime, result) = RouteLifetime::with_pending_result(None);
        let id = self.push_and_remove_until_with_lifetime(route, None, key, lifetime, predicate);
        PendingRoute { id, result }
    }

    pub(crate) fn push_and_remove_until_with_recipe(
        &self,
        route: Route,
        restorable: Option<RestorableRoute>,
        key: Option<PageKey>,
        predicate: impl Fn(&Route) -> bool,
    ) -> RouteId {
        self.push_and_remove_until_with_lifetime(
            route,
            restorable,
            key,
            RouteLifetime::new(),
            predicate,
        )
    }

    fn push_and_remove_until_with_lifetime(
        &self,
        mut route: Route,
        restorable: Option<RestorableRoute>,
        key: Option<PageKey>,
        lifetime: RouteLifetime,
        predicate: impl Fn(&Route) -> bool,
    ) -> RouteId {
        // Predicates run outside the borrow, so they may inspect the navigator.
        let below = self.routes();
        let start = below
            .iter()
            .rposition(predicate)
            .map_or(0, |index| index + 1);
        let doomed: HashSet<RouteId> = below[start..]
            .iter()
            .map(|candidate| candidate.id)
            .collect();
        let (id, previous_top, current_top, removed) = {
            let mut state = self.state.borrow_mut();
            let previous_top = state.routes.last().map(|entry| entry.route.clone());
            let mut removed = Vec::new();
            let mut kept: Vec<RouteEntry> = Vec::with_capacity(state.routes.len());
            for entry in std::mem::take(&mut state.routes) {
                if doomed.contains(&entry.route.id) {
                    let previous = kept.last().map(|kept| kept.route.clone());
                    removed.push((entry, previous));
                } else {
                    kept.push(entry);
                }
            }
            state.routes = kept;
            route.assign_identity(next_route_id(&mut state));
            route.restoration_id = restorable.as_ref().map(|_| RouteRestorationId::default());
            let id = route.id;
            if state.records_page_transitions {
                let animates = route.transition.animation().is_some();
                if !state.bulk_visual_retirements.is_empty() {
                    let surviving: HashSet<_> =
                        state.routes.iter().map(|entry| entry.route.id).collect();
                    let retiring: HashSet<_> =
                        removed.iter().map(|(entry, _)| entry.route.id).collect();
                    state.bulk_visual_retirements.retain(|_, replacement| {
                        if animates && retiring.contains(replacement) {
                            // Two commits can arrive before the outlet's
                            // next frame. Keep the original mounted batch
                            // tied to the newest replacement in that chain.
                            *replacement = id;
                            true
                        } else {
                            surviving.contains(replacement)
                        }
                    });
                }
                if animates {
                    state
                        .bulk_visual_retirements
                        .extend(removed.iter().map(|(entry, _)| (entry.route.id, id)));
                }
            }
            let lifetime = lifetime.with_lifecycle(&route);
            state.routes.push(RouteEntry {
                route: route.clone(),
                restorable,
                key,
                page_based: false,
                lifetime,
            });
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
            let current_top = state.routes.last().map(|entry| entry.route.clone());
            (id, previous_top, current_top, removed)
        };
        let mut effects = CommitEffects::default();
        effects.events.push(NavigationEvent::Pushed {
            route: route.clone(),
            previous: previous_top.clone(),
        });
        // Flutter flushes the route addition, then its removals from top
        // to bottom, and finally announces the collective top change.
        for (entry, previous) in removed.into_iter().rev() {
            effects.lifetimes.push(entry.lifetime.into());
            effects.events.push(NavigationEvent::Removed {
                route: entry.route,
                previous,
            });
        }
        effects
            .events
            .extend(Self::active_transition(previous_top, current_top));
        self.dispatch_effects(effects);
        id
    }

    /// Returns the mounted lifetime for a live route id, if present.
    ///
    /// The handle tracks the entry, not the snapshot: keyed reuse keeps it
    /// alive across reorder and retained updates, and permanent removal ends
    /// it. Unknown or removed ids yield `None`.
    #[must_use]
    pub fn lifetime_of(&self, id: RouteId) -> Option<RouteLifetime> {
        self.state
            .borrow()
            .routes
            .iter()
            .find(|entry| entry.route.id == id)
            .map(|entry| entry.lifetime.clone())
    }
    /// Monotonic boundary for pointer input owned by a mounted route host.
    /// Unrelated stack edits and configuration revisions do not move it.
    #[doc(hidden)]
    #[must_use]
    pub fn input_epoch(&self) -> u64 {
        self.state.borrow().input_epoch
    }

    #[must_use]
    pub fn current(&self) -> Option<Route> {
        self.state
            .borrow()
            .routes
            .last()
            .map(|entry| entry.route.clone())
    }
    #[must_use]
    pub fn routes(&self) -> Vec<Route> {
        self.state
            .borrow()
            .routes
            .iter()
            .map(|entry| entry.route.clone())
            .collect()
    }

    /// Reads the routes, the active one last, where copies of them would cost
    /// too much. `read` can't navigate.
    #[doc(hidden)]
    pub fn with_routes<R>(
        &self,
        read: impl FnOnce(&mut dyn DoubleEndedIterator<Item = &Route>) -> R,
    ) -> R {
        read(&mut self.state.borrow().routes.iter().map(|entry| &entry.route))
    }

    /// Monotonic stack revision. Applications that bridge navigator state to
    /// a `Signal` can compare this value without exposing retained internals.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.state.borrow().revision
    }
    /// Adds one local back action to a live route. Back first removes the
    /// most recent entry without changing the active route. Returns false
    /// for a retired route or an entry already attached somewhere.
    pub fn add_local_history_entry(&self, route: RouteId, entry: LocalHistoryEntry) -> bool {
        let mut state = self.state.borrow_mut();
        let Some(owner) = state.routes.iter().find(|entry| entry.route.id == route) else {
            return false;
        };
        if !entry.attach(self, route) {
            return false;
        }
        owner.lifetime.state.borrow_mut().local_history.push(entry);
        state.revision = state.revision.checked_add(1).expect("revision exhausted");
        drop(state);
        let mut pending = None;
        self.publish_modal_changes(&mut pending);
        resume_isolated(pending);
        true
    }

    pub(super) fn remove_local_history_entry(
        &self,
        route: RouteId,
        entry: &LocalHistoryEntry,
    ) -> bool {
        let removed = {
            let mut state = self.state.borrow_mut();
            let Some(owner) = state
                .routes
                .iter()
                .find(|current| current.route.id == route)
            else {
                return false;
            };
            let removed = {
                let mut lifetime = owner.lifetime.state.borrow_mut();
                let Some(index) = lifetime
                    .local_history
                    .iter()
                    .position(|current| current.same(entry))
                else {
                    return false;
                };
                lifetime.local_history.remove(index)
            };
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
            removed
        };
        let mut pending = None;
        self.publish_modal_changes(&mut pending);
        deliver_isolated(&mut pending, move || removed.notify_removed());
        resume_isolated(pending);
        true
    }

    #[must_use]
    pub fn will_handle_pop_internally(&self, route: RouteId) -> bool {
        self.lifetime_of(route)
            .is_some_and(|lifetime| lifetime.handles_pop_internally())
    }

    #[must_use]
    pub fn can_pop(&self) -> bool {
        let state = self.state.borrow();
        state.routes.len() > 1
            || state
                .routes
                .last()
                .is_some_and(|entry| entry.lifetime.handles_pop_internally())
    }

    /// Whether both are handles to one navigator.
    #[must_use]
    pub fn is_same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.state, &other.state)
    }

    pub(crate) fn downgrade(&self) -> WeakNavigator {
        WeakNavigator(Rc::downgrade(&self.state))
    }

    pub(crate) fn pop_guard(&self) -> Option<PopGuard> {
        self.state.borrow().pop_guard.clone()
    }

    /// Observes Flutter-style first-start and final-stop notifications.
    pub fn observe_user_gesture(
        &self,
        callback: impl Fn(UserGestureEvent) + 'static,
    ) -> UserGestureObserver {
        let callback: ObserverLease<dyn Fn(UserGestureEvent)> =
            Rc::new(LeasedObserver(Rc::new(callback)));
        self.state
            .borrow_mut()
            .gesture_observers
            .push(Rc::downgrade(&callback));
        UserGestureObserver {
            _callback: callback,
        }
    }

    /// Starts a user-controlled navigation gesture. Nested starts share
    /// one observer notification until the last gesture ends.
    pub fn did_start_user_gesture(&self) {
        let event = {
            let mut state = self.state.borrow_mut();
            if state.routes.is_empty() {
                return;
            }
            state.user_gestures = state
                .user_gestures
                .checked_add(1)
                .expect("gesture count exhausted");
            if state.user_gestures != 1 {
                return;
            }
            let len = state.routes.len();
            let route = &state.routes[len - 1];
            let previous = if len > 1 && !route.lifetime.handles_pop_internally() {
                Some(state.routes[len - 2].route.clone())
            } else {
                None
            };
            UserGestureEvent::Started {
                route: route.route.clone(),
                previous,
            }
        };
        self.notify_user_gesture(event);
    }

    /// Ends one active user gesture. An unmatched stop is ignored.
    pub fn did_stop_user_gesture(&self) {
        let dispatch = {
            let mut state = self.state.borrow_mut();
            let Some(remaining) = state.user_gestures.checked_sub(1) else {
                return;
            };
            state.user_gestures = remaining;
            remaining == 0
        };
        if dispatch {
            self.notify_user_gesture(UserGestureEvent::Stopped);
        }
    }

    pub(crate) fn has_user_gesture(&self) -> bool {
        self.state.borrow().user_gestures != 0
    }

    fn notify_user_gesture(&self, event: UserGestureEvent) {
        let (mounted, observers) = {
            let mut state = self.state.borrow_mut();
            state
                .observers
                .retain(|observer| observer.strong_count() != 0);
            state
                .gesture_observers
                .retain(|observer| observer.strong_count() != 0);
            (state.observers.clone(), state.gesture_observers.clone())
        };
        let mut pending = None;
        for observer in mounted.into_iter().filter_map(active_observer) {
            if !matches!(&observer.dispatch, ObserverDispatch::Methods(_)) {
                continue;
            }
            let attached_here = observer
                .attachment
                .borrow()
                .as_ref()
                .is_some_and(|attachment| attachment.owner.points_to(self));
            if attached_here {
                deliver_isolated(&mut pending, || observer.dispatch.user_gesture(&event));
            }
        }
        for observer in observers.into_iter().filter_map(active_observer) {
            let event = event.clone();
            deliver_isolated(&mut pending, move || observer(event));
        }
        resume_isolated(pending);
    }

    pub(crate) fn back_gesture(&self) -> crate::predictive_back::BackGestureState {
        self.state.borrow().back_gesture
    }

    pub(crate) fn set_back_gesture(&self, gesture: crate::predictive_back::BackGestureState) {
        self.state.borrow_mut().back_gesture = gesture;
    }
}

struct BackDispatcherState {
    navigator: Navigator,
    children: Vec<std::rc::Weak<RefCell<BackDispatcherState>>>,
    active_child: Option<std::rc::Weak<RefCell<BackDispatcherState>>>,
}

/// Result of routing one platform back action through nested navigators.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackDispatchReport {
    /// `true` when exactly one navigator accepted the action.
    pub handled: bool,
    /// Depth of the navigator that handled or blocked the action. Root is 0.
    pub depth: usize,
    /// `true` when a pop guard blocked the outer operation (including when
    /// the guard itself changed the stack).
    pub blocked: bool,
}
impl BackDispatchReport {
    const fn unhandled(depth: usize) -> Self {
        Self {
            handled: false,
            depth,
            blocked: false,
        }
    }
}

/// Why a child attachment was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BackAttachError {
    /// A dispatcher cannot parent itself.
    #[error("a back dispatcher cannot attach to itself")]
    SelfAttachment,
    /// The child already reaches the parent, so the edge would close a
    /// directed cycle and back dispatch could recurse through it forever.
    #[error("attaching this child would cycle back dispatch: it already reaches its parent")]
    Cycle,
}

/// Coordinates one navigator and its nested navigator descendants for a
/// platform back action.
///
/// The attachment topology is an acyclic graph by design: a child may be
/// shared because dispatch follows a single active chain, but no
/// directed cycle may exist. Each dispatcher owns no routes itself: a
/// child navigator remains entirely independent. Applications attach
/// children where their route hierarchy creates them, then mark the
/// focused child active. Back travels through that active branch first
/// and only reaches an ancestor when the child cannot pop. Because every
/// active edge follows an attachment edge, an acyclic graph makes
/// dispatch descend strictly and always terminate.
#[derive(Clone)]
pub struct BackDispatcher {
    state: Rc<RefCell<BackDispatcherState>>,
}
impl BackDispatcher {
    /// Creates a dispatcher for one independent navigator stack.
    #[must_use]
    pub fn new(navigator: Navigator) -> Self {
        Self {
            state: Rc::new(RefCell::new(BackDispatcherState {
                navigator,
                children: Vec::new(),
                active_child: None,
            })),
        }
    }

    /// Returns the independently owned navigator served by this dispatcher.
    #[must_use]
    pub fn navigator(&self) -> Navigator {
        self.state.borrow().navigator.clone()
    }

    /// Attaches a nested navigator dispatcher.
    ///
    /// Reattaching the same child is an idempotent no-op. Attachments
    /// that would cycle back dispatch — self-attachment, or a child that
    /// already reaches this dispatcher — are rejected before any
    /// mutation, leaving children and the active selection unchanged.
    pub fn attach_child(&self, child: &BackDispatcher) -> Result<(), BackAttachError> {
        if Rc::ptr_eq(&self.state, &child.state) {
            return Err(BackAttachError::SelfAttachment);
        }
        if child.reaches(self) {
            return Err(BackAttachError::Cycle);
        }
        let mut state = self.state.borrow_mut();
        state
            .children
            .retain(|candidate| candidate.strong_count() != 0);
        if !state
            .children
            .iter()
            .any(|candidate| candidate.ptr_eq(&Rc::downgrade(&child.state)))
        {
            state.children.push(Rc::downgrade(&child.state));
        }
        Ok(())
    }

    /// Whether `target` is reachable from this dispatcher by following
    /// attachment edges. Dead entries are skipped, never traversed.
    fn reaches(&self, target: &BackDispatcher) -> bool {
        let mut visited: HashSet<*const RefCell<BackDispatcherState>> = HashSet::new();
        let mut stack = vec![self.state.clone()];
        while let Some(node) = stack.pop() {
            if Rc::ptr_eq(&node, &target.state) {
                return true;
            }
            if !visited.insert(Rc::as_ptr(&node)) {
                continue;
            }
            stack.extend(
                node.borrow()
                    .children
                    .iter()
                    .filter_map(std::rc::Weak::upgrade),
            );
        }
        false
    }

    /// Marks an attached child as the focused branch for subsequent back
    /// actions. A detached child is ignored rather than causing a panic.
    pub fn set_active_child(&self, child: Option<&BackDispatcher>) {
        let mut state = self.state.borrow_mut();
        state
            .children
            .retain(|candidate| candidate.strong_count() != 0);
        state.active_child = child.and_then(|child| {
            state
                .children
                .iter()
                .find(|candidate| candidate.ptr_eq(&Rc::downgrade(&child.state)))
                .cloned()
        });
    }

    /// Removes a child from this dispatcher. The child's navigator remains
    /// valid; it simply no longer participates in this ancestor's back route.
    pub fn detach_child(&self, child: &BackDispatcher) {
        let target = Rc::downgrade(&child.state);
        let mut state = self.state.borrow_mut();
        state
            .children
            .retain(|candidate| !candidate.ptr_eq(&target));
        if state
            .active_child
            .as_ref()
            .is_some_and(|candidate| candidate.ptr_eq(&target))
        {
            state.active_child = None;
        }
    }

    /// Dispatches a single back action from the focused deepest navigator
    /// outward. A successful result always mutates at most one stack.
    #[must_use]
    pub fn dispatch_back(&self) -> BackDispatchReport {
        self.dispatch_back_at_depth(0)
    }

    fn dispatch_back_at_depth(&self, depth: usize) -> BackDispatchReport {
        let active_child = {
            let mut state = self.state.borrow_mut();
            state
                .children
                .retain(|candidate| candidate.strong_count() != 0);
            state.active_child.as_ref().and_then(std::rc::Weak::upgrade)
        };
        if let Some(child_state) = active_child {
            let child = Self { state: child_state };
            let report = child.dispatch_back_at_depth(depth + 1);
            if report.handled || report.blocked {
                return report;
            }
        }

        let navigator = self.navigator();
        if !navigator.can_pop() && navigator.current_page_pop_policy().is_none() {
            return BackDispatchReport::unhandled(depth);
        }
        match navigator.maybe_pop() {
            PopResult::Popped(_) | PopResult::HandledLocally => BackDispatchReport {
                handled: true,
                depth,
                blocked: false,
            },
            PopResult::Blocked => BackDispatchReport {
                handled: true,
                depth,
                blocked: true,
            },
            PopResult::Empty => BackDispatchReport::unhandled(depth),
        }
    }
}
