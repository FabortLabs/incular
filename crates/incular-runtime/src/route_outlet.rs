//! Hosts one navigator's routes as mounted, identity-tagged content.
//!
//! [`RouteOutlet`] is the production seam between a navigation stack and a
//! window tree: it composes every mounted route's content per an explicit
//! [`OutletPlacement`] policy, drives focus save/restore/forget and route
//! task bindings from live navigator state, and derives element ownership
//! from the mounted tags — applications never maintain element-id oracles.
//!
//! Drive contract: mount [`RouteOutlet::widget`] in the window tree,
//! attach once with [`RouteOutlet::attach`], then drive every cycle with
//! the single [`RouteOutlet::present_frame`] operation — rebuild, frame,
//! and reconcile in enforced order, with tree-wide validation before and
//! after the frame. Covered routes without retention unmount (disposal);
//! retained ones stay mounted inert while invisible; only permanent
//! removal ends lifetimes.
//!
//! Frame contract: a frame runs build, layout, composite, semantics, then
//! paint, so restoration — which reconciles after the frame returns —
//! cannot make that same frame's paint or semantics. The restore applies
//! to the focus slot synchronously and flags follow-up work through the
//! existing scheduler (`set_focus` marks another frame); the next frame
//! then finalizes styling, semantics, and keyboard dispatch from restored
//! focus. A navigation revision newer than any attempt also requests a
//! frame from the attached driver, even when no animation is active yet.
//! No unconditional extra frame runs: follow-up is flagged when
//! reconciliation changed focus, or when the presented output is older
//! than live navigation (mid-build navigation flags exactly once per
//! revision, nested staleness wakes the root driver, and quiet frames
//! flag nothing). Errors schedule no follow-up at all, so rejected
//! stacks cannot spin a retry loop. Deferred content converges through
//! its own invalidation afterwards.
//!
//! Driving states (derived from the retained fields, not tracked
//! separately — `pending`, `consumed` vs live revision, `needs_frame`,
//! and the per-revision schedule memo):
//!
//! | Situation | pending | consumed | needs_frame | scheduled | exit |
//! | Unattached, empty | none | none | false | — | navigate → stale |
//! | Unattached, routes live | per capture | older/none | true | on success | attach → attached |
//! | Attached, idle | none | current | false | on navigation | navigate → pending |
//! | Attempt pending | some | just composed | false, true after mid-frame nav | — | commit → consumed; stale → follow-up |
//! | Failed (error/panic) | kept | older | true | reset, re-evaluates | retry → pending/consumed |
//! | Successful-but-stale | recaptured/none | older | true | once per rev | follow-up → consumed |
//! | Detached | kept (own) | frozen | own tree only | own claims | reattach or drive standalone |

use incular_core::compact_sort::CompactSort as _;
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::{Rc, Weak},
    sync::{
        Arc, Weak as SyncWeak,
        atomic::{AtomicBool, Ordering},
    },
};

mod mounted;
pub(crate) use mounted::{MountedNavigators, NavigatorFrame};

use incular_animation::{AnimationController, Tween};
use incular_config::Constraints;
use incular_core::IdGenerator;
use incular_navigation::{
    HeroControllerScope, ModalBarrier, ModalRoute, Navigator, NavigatorObserver, PageEntering,
    PopResult, Route, RouteAnimation, RouteBarrierBuilder, RouteBarrierDetails, RouteId,
    RoutePresentation, RouteTransition,
};
use incular_rendering::DisplayList;
use incular_widgets::{
    AnimatedModalBarrier, ExcludeFocus, ExcludeFocusTraversal, FocusScope, FocusScopeNode,
    FocusTraversalGroup, GlobalKey, IgnorePointer, LayoutBuilder,
    ModalBarrier as ModalBarrierWidget, NavigationNotification, NavigationNotificationKind,
    NotificationDispatcher, OptionalColorAnimation, SizedBox, Stack, UnmanagedRestorationScope,
    Visibility, Widget,
    internal::{
        ElementId, Key, ModalBarrierDismissScope, TapRegionRouteCurrent, TreeError, WidgetTree,
    },
};

use super::{
    frame::{FrameStats, Runtime},
    tasks::TaskScope,
};
use crate::{
    RouteOutletObservers, RouteTaskBinding, UiDispatcher,
    route_accessibility::{FocusDelivery, RouteAccessibility},
    route_focus::RouteFocusState,
};

/// Sequence numbering outlet key namespaces so sibling outlets sharing one
/// tree never tag two routes alike.
static OUTLET_SEQUENCE: IdGenerator = IdGenerator::new();

type BarrierDriver = Rc<RefCell<Option<(SyncWeak<AtomicBool>, UiDispatcher)>>>;

struct BarrierOwner(Arc<AtomicBool>);

impl Drop for BarrierOwner {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn dismiss_outlet_barrier(
    navigator: &Navigator,
    namespace: u64,
    route: RouteId,
    driver: &BarrierDriver,
    expected_driver: Option<&SyncWeak<AtomicBool>>,
) -> bool {
    if !navigator
        .current()
        .is_some_and(|current| current.id == route)
    {
        return false;
    }
    if navigator.has_mounted_will_pop_callbacks() {
        let expected = expected_driver.and_then(SyncWeak::upgrade);
        let dispatcher = driver.borrow().as_ref().and_then(|(owner, dispatcher)| {
            let owner = owner.upgrade()?;
            expected
                .as_ref()
                .filter(|expected| Arc::ptr_eq(&owner, expected))
                .filter(|expected| expected.load(Ordering::Acquire))
                .map(|_| (owner, dispatcher.clone()))
        });
        let Some((owner, dispatcher)) = dispatcher else {
            return false;
        };
        dispatcher.dispatch(move |runtime| {
            if owner.load(Ordering::Acquire) {
                runtime.dismiss_async_outlet_barrier(namespace, route);
            }
        });
        return true;
    }
    !matches!(navigator.maybe_pop(), PopResult::Empty)
}

fn outlet_barrier_scope(
    navigator: Navigator,
    namespace: u64,
    driver: BarrierDriver,
    expected_driver: Option<SyncWeak<AtomicBool>>,
) -> Rc<ModalBarrierDismissScope> {
    ModalBarrierDismissScope::new(move || {
        if (navigator.can_pop() || navigator.has_mounted_will_pop_callbacks())
            && let Some(route) = navigator.current()
        {
            dismiss_outlet_barrier(
                &navigator,
                namespace,
                route.id,
                &driver,
                expected_driver.as_ref(),
            );
        }
    })
}

/// How the outlet presents one route, derived from its [`RoutePresentation`].
///
/// Overlay entries classify separately: the outlet hosts them by default
/// ([`RouteOutlet::set_host_overlay_routes`]) and otherwise rejects their
/// stacks typed, never omitting them silently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutletPlacement {
    /// Mounted stack content. `visible` paints, hits, and exposes
    /// semantics; invisible content stays mounted inert while the route
    /// retains state. `barrier` veils content below while mounted.
    Stacked {
        visible: bool,
        barrier: Option<ModalBarrier>,
    },
    /// Overlay entries: mounted by an outlet that hosts overlay routes (the
    /// default), otherwise left for an application `OverlayPortal`.
    ExternalOverlay,
}

impl OutletPlacement {
    fn of_route(route: &Route, visible: bool) -> Self {
        if route.presentation.is_overlay() {
            return Self::ExternalOverlay;
        }
        Self::Stacked {
            visible,
            barrier: route.modal_barrier().cloned(),
        }
    }

    /// Classifies `presentation` given whether any opaque route above
    /// covers it. Only opaque pages occlude, so translucent veils dim
    /// painted content rather than blackness.
    pub fn of(presentation: &RoutePresentation, visible: bool) -> Self {
        if presentation.is_overlay() {
            return Self::ExternalOverlay;
        }
        Self::Stacked {
            visible,
            barrier: presentation.barrier().cloned(),
        }
    }
}

/// The navigation state one frame attempt builds content from: the
/// authoritative stack revision plus the ordered route identities the
/// frame composes. Immutable once captured; refreshed (never re-read for
/// focus) at every build boundary so retries describe the content they
/// actually present. Presentation is deliberately not snapshotted: it is
/// fixed for a route identity, so revision plus identities is
/// authoritative — no boolean approximation.
#[derive(Clone, Debug, PartialEq, Eq)]
struct FrameAttempt {
    revision: u64,
    active: Option<RouteId>,
    members: Vec<RouteId>,
}

impl FrameAttempt {
    fn capture(navigator: &Navigator) -> Self {
        Self::of(navigator.revision(), &navigator.routes())
    }

    /// Snapshots exactly these routes at this revision: [`RouteOutlet::widget`]
    /// builds the attempt from the same route list it composes children
    /// from, so acquisition and composition stay together.
    fn of(revision: u64, routes: &[Route]) -> Self {
        Self {
            revision,
            active: routes.last().map(|route| route.id),
            members: routes.iter().map(|route| route.id).collect(),
        }
    }

    /// Whether the live navigator still matches this attempt closely
    /// enough to commit. Same revision means nothing moved. Otherwise the
    /// member set must match under the same active route: order-only
    /// churn (a lower-route reorder beneath an unchanged top) and
    /// same-identity child replacement keep the per-route bookkeeping
    /// valid, while membership changes — pushes, pops, removals —
    /// abandon. Push-then-pop back to the original top with no pending
    /// transition never reaches the commit; with one in flight the ids
    /// differ and the capture abandons cleanly.
    fn covers(&self, navigator: &Navigator) -> bool {
        if navigator.revision() == self.revision {
            return true;
        }
        let current = Self::capture(navigator);
        current.active == self.active
            && current.members.len() == self.members.len()
            && self.members.iter().all(|id| current.members.contains(id))
    }
}

/// One uncommitted frame transition, tracking four independent concerns:
/// - the outgoing focus save (`previous`/`saved`), which survives retries
///   and a changed destination while the outgoing route is the same;
/// - the navigation snapshot for this attempt (`attempt`), adopted from
///   what composition actually consumed (see `consumed`);
/// - newer-work detection, via the consumed revision versus live state
///   (see [`RouteOutlet::needs_frame`]);
/// - lifetime eligibility, checked at commit (incoming) and at restore
///   (records never restore for removed routes).
///
/// The save lives here — not in the records — until the frame presenting
/// it commits, so failed attempts and navigation mid-frame can never
/// disturb committed state.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingTransition {
    previous: Option<RouteId>,
    incoming: Option<RouteId>,
    saved: Option<RouteFocusCapture>,
    external_focus: Option<ElementId>,
    attempt: FrameAttempt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RouteFocusCapture {
    owner: RouteId,
    target: ElementId,
}

/// Identity of one [`RouteOutlet`], for actionable error data and host
/// bookkeeping. Assigned once per outlet; sibling outlets sharing one
/// tree never collide.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OutletId(u64);

impl std::fmt::Display for OutletId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "route-outlet-{}", self.0)
    }
}

/// A route outlet refusing to present.
///
/// Timing differs per variant, and the docs say which: pre-frame
/// rejections change nothing mounted or committed, while the post-frame
/// validation can fire after the tree mounted the frame's content — in
/// that case integration state (records, bindings, tags, saves) is still
/// untouched, but the tree holds the last frame's stack output. Hosts fix
/// the stack (portal-mount the listed routes, or keep them out of
/// outlet-driven navigators) instead of debugging silently omitted
/// content.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OutletError {
    /// One or more routes use overlay presentations while the outlet does
    /// not host overlay routes ([`RouteOutlet::set_host_overlay_routes`]). Carries the offending outlet alongside
    /// the route ids, so nested rejections point at the responsible
    /// navigator instead of the driving root.
    #[error(
        "{outlet} cannot present portal-managed overlay routes: {routes:?} \
         (host overlay entries in an OverlayPortal separately)"
    )]
    UnsupportedPresentation {
        outlet: OutletId,
        routes: Vec<RouteId>,
    },
    /// Another live runtime already drives this outlet: the outlet is
    /// attached to (or last presented by) `owner`, so presenting through
    /// `attempted` would split one lifecycle across two frame loops.
    /// Detach or drop the first runtime to release the claim — teardown
    /// releases it automatically — then drive here.
    #[error(
        "{outlet} is already driven by runtime-{owner}: refusing runtime-{attempted} \
         (one lifecycle per runtime; release the first claim before driving here)"
    )]
    DriverConflict {
        outlet: OutletId,
        owner: u64,
        attempted: u64,
    },
    /// This outlet nests under a live parent: drive the root instead.
    /// Separate presents would drive the child twice per frame (once
    /// directly, once through the cascade) and corrupt the pending
    /// capture. Detach first to drive it standalone.
    #[error(
        "{outlet} nests under {parent}: drive the root instead of presenting \
         the child separately (detach first to drive it standalone)"
    )]
    SeparateDrive { outlet: OutletId, parent: OutletId },
    /// The underlying rebuild or frame failed.
    #[error("route outlet frame failed: {0}")]
    Frame(#[from] TreeError),
}

/// Owns cleanup for one driven attempt. Armed before the fallible
/// section; success disarms after flagging, while every early return —
/// and panic unwind — drops it armed and resets the schedule memos.
/// What survives a failed attempt, by design: the outgoing save and the
/// pending capture (untouched — retry needs them), the published
/// snapshot (no promotion ran), the driver claim (predates the attempt),
/// and live navigation itself. Only the schedule memo resets, so the
/// next success re-evaluates outstanding work. Panics resume unwinding
/// immediately after the reset: integration invariants are restored,
/// never repaired, and application panics never become successful
/// frames.
struct AttemptGuard<'a> {
    outlet: &'a Rc<RefCell<RouteOutlet>>,
    runtime_id: u64,
    armed: bool,
}

impl<'a> AttemptGuard<'a> {
    fn arm(outlet: &'a Rc<RefCell<RouteOutlet>>, runtime_id: u64) -> Self {
        Self {
            outlet,
            runtime_id,
            armed: true,
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for AttemptGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.outlet.borrow().forget_attempt(self.runtime_id);
        }
    }
}

/// Why a nested outlet attachment was rejected.
///
/// Rejection happens before any mutation, so a failed attach leaves both
/// outlets exactly as they were. The topology is a forest by design —
/// like back dispatch it must terminate, but unlike back dispatch (which
/// follows a single active chain and can share children) cascade driving
/// visits every registered child, so one child under two parents would
/// drive twice per frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OutletAttachError {
    /// An outlet cannot nest inside itself.
    #[error("a route outlet cannot nest inside itself")]
    SelfAttachment,
    /// The child already reaches the parent through nested attachments,
    /// so the edge would close a directed cycle and cascade driving
    /// could recurse through it forever.
    #[error(
        "attaching this outlet would cycle cascade driving: \
         it already reaches its parent"
    )]
    Cycle,
    /// The child is already attached to a different live parent. Detach
    /// it explicitly first: cascade driving follows registration, so a
    /// second parent would drive the same outlet twice per frame.
    #[error(
        "this outlet is already attached to a different parent: \
         detach it explicitly before reattaching"
    )]
    AlreadyAttached,
}

#[derive(Clone)]
struct MountedRouteFocusScope {
    node: FocusScopeNode,
    key: Key,
}

struct NavigationNotice {
    dispatcher: NotificationDispatcher,
    can_handle_pop: bool,
    initial_before_will_pop: bool,
}

struct NotifiedNavigator {
    owner_runtime: u64,
    mount: ElementId,
    snapshot: FrameAttempt,
    can_handle_pop: bool,
}

/// Mounts one [`Navigator`] as presentation-aware stack content.
///
/// The outlet owns the integration state the navigator cannot: per-route
/// mount tags feeding the focus ownership oracle, a [`RouteFocusState`]
/// driven across transitions, and one [`RouteTaskBinding`] per live
/// route (lifetime-owned, including unmounted-but-alive routes). Use one
/// outlet per navigator; nested navigators get nested
/// outlets and stay isolated through disjoint tags and states.
///
/// Dropping the outlet releases the integration: focus records, bindings,
/// and tags go with it (bound scopes then follow ordinary [`TaskScope`]
/// ownership, detached from later removals).
///
/// State inventory (owner → invariant): `navigator` (cloned handle —
/// identity and lifetimes live in navigation); `focus`, `bindings`,
/// `tags` (outlet — pruned to live routes on every reconcile);
/// `nested`/`parent` (attachment graph — weak both ways, single-parent,
/// acyclic); `driver` (driving runtime — claimed on drive, released on
/// detach or runtime drop); `task_parent` (host scope — never mutated);
/// `presented`/`pending` (transition bookkeeping — advance only on
/// commit); `epoch` (attempt context — one per driven frame);
/// `composing`/`consumed` (composition record — receipted mounting
/// builders only, promoted on success only); `signaled`
/// (schedule memo — edge-triggered per revision); `namespace`/`root_key`
/// (immutable
/// construction identity); `tag_sequence` (monotonic, never reused);
/// `revision` (invalidation generation — doubles as the drive counter);
/// `mount` (attached element — cleared when it vanishes).
pub struct RouteOutlet {
    navigator: Navigator,
    navigator_context: Rc<Navigator>,
    #[cfg(debug_assertions)]
    route_allocation_claims: HashMap<RouteId, Rc<incular_navigation::RouteAllocation>>,
    mounted_observers: Option<RouteOutletObservers>,
    barrier_dismiss_scope: RefCell<Rc<ModalBarrierDismissScope>>,
    barrier_driver: BarrierDriver,
    barrier_owner: RefCell<Option<BarrierOwner>>,
    focus: RouteFocusState,
    accessibility: RefCell<Option<RouteAccessibility>>,
    bindings: HashMap<RouteId, RouteTaskBinding>,
    tags: Rc<RefCell<HashMap<RouteId, Key>>>,
    route_focus_scopes: RefCell<HashMap<RouteId, MountedRouteFocusScope>>,
    route_back_scopes:
        RefCell<HashMap<RouteId, Rc<incular_widgets::NavigationBackButtonDispatcher>>>,
    // Stored with the route identity, not its possibly unmounted body.
    route_page_storage: RefCell<HashMap<RouteId, incular_widgets::PageStorageBucket>>,
    /// Directly nested outlets, weakest first. Elements inside a nested
    /// outlet belong to it even when an outer tag sits above them;
    /// transitivity follows containment, so only direct children register.
    /// Weak handles release automatically when a nested outlet drops, and
    /// dead entries prune on every present, so repeated replacement never
    /// grows metadata. Registration is what cascade driving follows: a
    /// detached outlet receives no frame work even while retained.
    nested: Rc<RefCell<Vec<Weak<RefCell<RouteOutlet>>>>>,
    /// Whether route content is wrapped in a [`ModalRoute`] scope.
    modal_route_scopes: bool,
    /// Whether overlay-presented routes mount their entries here (the
    /// default) rather than failing the frame for an external portal host.
    host_overlay_routes: bool,
    /// This outlet's parent, if attached. Single-parent by design (see
    /// [`OutletAttachError`]): set on attach, cleared on detach or when
    /// the parent drops.
    parent: Rc<RefCell<Option<Weak<RefCell<RouteOutlet>>>>>,
    /// The runtime driving this outlet, with its liveness token. Claimed
    /// on attach and on every driven present (roots and cascade children
    /// alike); released on detach and automatically when the runtime
    /// drops. No global registry: ownership lives in this claim plus the
    /// runtime's own builder registration.
    driver: RefCell<Option<(u64, Weak<u64>)>>,
    task_parent: TaskScope,
    /// Last successfully presented active route. Transitions capture
    /// against this and advance it only on commit — never on failure.
    presented: Option<RouteId>,
    notified: Option<NotifiedNavigator>,
    /// Uncommitted capture: `Some` while a frame transition is in flight.
    pending: Option<PendingTransition>,
    /// Frame attempt counter: bumped by every [`Self::begin_frame`].
    /// Necessary context for [`Self::composing`], not proof of mounting:
    /// only a receipt stamped by a mounting builder during the current
    /// attempt authorizes adoption.
    epoch: Cell<u64>,
    /// Publication slot for in-flight composition: the mounting builders
    /// write a receipt (attempt plus snapshot) here on every execution
    /// (see [`Self::compose_and_record`]). Never read directly for
    /// decisions — reconciliation promotes it (see `consumed`) only on
    /// the success path for the current attempt, so failed composition
    /// publishes nothing and discarded descriptors authorize nothing.
    composing: RefCell<Option<(u64, FrameAttempt)>>,
    /// Last composition a frame carried through reconciliation for this
    /// outlet. Comparing it against live state answers whether newer
    /// navigation still requires a frame (see [`Self::needs_frame`])
    /// independently of the pending save above. Each outlet promotes its
    /// own: nested slot builders promote when they execute and reconcile,
    /// skipped builders keep the previous publication.
    consumed: Option<FrameAttempt>,
    /// A pure keyed reorder does not request focus. If it covers the
    /// currently focused route, keep only that route's focusability until
    /// focus moves or a subsequent stack mutation changes membership.
    focus_neutral_reorder: Option<(u64, Option<RouteId>)>,
    /// The previous focus owner while the current route explicitly
    /// declines automatic focus. A revision gates speculative reuse.
    focus_neutral_activation: Option<(u64, RouteId)>,
    /// A focus-taking route can interrupt a neutral route without that
    /// neutral route ever owning primary focus. Keep the actual anchor
    /// separate from each route's own saved descendant.
    neutral_focus_returns: HashMap<RouteId, RouteFocusCapture>,
    /// Live revision last scheduled for. Follow-up scheduling is
    /// edge-triggered per outlet: a stale revision flags exactly once no
    /// matter how many frames observe it, so unconsumable staleness
    /// (content no present can compose) idles instead of spinning. Reset
    /// whenever a present fails: a failed frame consumes nothing, so the
    /// next success must re-evaluate from scratch instead of inheriting
    /// the failure's suppression.
    signaled: Cell<u64>,
    /// Latest navigation revision considered by the attached frame driver.
    navigation_frame_attempt: Cell<u64>,
    namespace: u64,
    /// Monotonic tag counter. Freed tags are never reassigned (unlike the
    /// map length, which shrinks on removal), so element identity can never
    /// alias across removals. Interior so [`Self::widget`] shares by ref.
    tag_sequence: Cell<u64>,
    /// Mount tag on the outlet root, used to locate it for [`Self::attach`].
    root_key: Key,
    /// Invalidation generation bumped once per driven frame; nested
    /// stateful slots observe it to rebuild outlet content (builder-owned
    /// children survive ancestor rebuilds, so nested state and focus
    /// persist across outer frames). Doubles as the drive counter read by
    /// [`Self::frame_drive_count`]: one begin per present per outlet.
    revision: Rc<Cell<u64>>,
    /// Route animations (Flutter `TransitionRoute`): the routes the last
    /// frame presented, the routes whose animations already started, and
    /// popped or replaced routes still presented while they animate out.
    animated: RefCell<RouteAnimations>,
    /// Whether the widget that shows the navigator is in a page of another,
    /// which the first composition has to know, before `parent` is set.
    is_nested: Cell<bool>,
    /// Whether the last composition showed every route at rest, so that only
    /// navigation or a gesture gives the next frame something to compose.
    composed_at_rest: Cell<bool>,
    /// Whether a frame has committed that composition and left nothing over.
    settled: Cell<bool>,
    /// Attached mount element, if [`Self::attach`] located the outlet root.
    /// Cleared when the mount disappears so later frames degrade to
    /// frame-plus-reconcile instead of erroring forever.
    mount: Cell<Option<ElementId>>,
}

impl RouteOutlet {
    /// Hosts `navigator`, parenting route task scopes under `task_parent`
    /// (typically the window scope, so close still cancels through existing
    /// ownership).
    pub fn new(navigator: &Navigator, task_parent: &TaskScope) -> Self {
        let tags: Rc<RefCell<HashMap<RouteId, Key>>> = Rc::default();
        let tags_for_oracle = tags.clone();
        let nested: Rc<RefCell<Vec<Weak<RefCell<RouteOutlet>>>>> = Rc::default();
        let nested_for_oracle = nested.clone();
        let chain_scratch: Rc<RefCell<Vec<ElementId>>> = Rc::default();
        let focus = RouteFocusState::new(move |tree: &WidgetTree, id: ElementId| {
            // Ancestor chain of the element, self included. Nested outlets
            // win first: anything at or below a nested outlet root belongs
            // to that outlet, even with an outer tag above it. Remaining
            // attribution is by ancestry — sibling route subtrees never
            // contain each other, so any matched own tag is the nearest.
            // Scans stay bounded: one ancestor walk plus one reverse lookup
            // per tag, on transitions and vacant retries only — never a
            // per-route sweep. Dead handles simply miss.
            let mut chain = chain_scratch.borrow_mut();
            chain.clear();
            let mut cursor = Some(id);
            while let Some(current) = cursor {
                chain.push(current);
                cursor = tree.parent(current);
            }
            for nested in nested_for_oracle.borrow().iter() {
                let Some(nested) = nested.upgrade() else {
                    continue;
                };
                let nested = nested.borrow();
                if let Some(root) = tree.element_with_key(&nested.root_key)
                    && (root == id || chain.contains(&root))
                {
                    return None;
                }
            }
            tags_for_oracle.borrow().iter().find_map(|(route, key)| {
                tree.element_with_key(key)
                    .is_some_and(|root| chain.contains(&root))
                    .then_some(*route)
            })
        });
        let namespace = OUTLET_SEQUENCE.next();
        let barrier_driver: BarrierDriver = Rc::default();
        let initial_barrier_owner = Arc::new(AtomicBool::new(false));
        Self {
            navigator: navigator.clone(),
            navigator_context: Rc::new(navigator.clone()),
            #[cfg(debug_assertions)]
            route_allocation_claims: HashMap::new(),
            mounted_observers: None,
            barrier_dismiss_scope: RefCell::new(outlet_barrier_scope(
                navigator.clone(),
                namespace,
                barrier_driver.clone(),
                Some(Arc::downgrade(&initial_barrier_owner)),
            )),
            barrier_driver,
            barrier_owner: RefCell::new(Some(BarrierOwner(initial_barrier_owner))),
            focus,
            accessibility: RefCell::new(None),
            bindings: HashMap::new(),
            tags,
            route_focus_scopes: RefCell::default(),
            route_back_scopes: RefCell::default(),
            route_page_storage: RefCell::default(),
            nested,
            modal_route_scopes: true,
            host_overlay_routes: true,
            parent: Rc::default(),
            driver: RefCell::default(),
            task_parent: task_parent.clone(),
            presented: None,
            notified: None,
            pending: None,
            epoch: Cell::new(0),
            composing: RefCell::default(),
            consumed: None,
            focus_neutral_reorder: None,
            focus_neutral_activation: None,
            neutral_focus_returns: HashMap::new(),
            signaled: Cell::new(0),
            navigation_frame_attempt: Cell::new(navigator.revision()),
            animated: RefCell::default(),
            is_nested: Cell::default(),
            composed_at_rest: Cell::new(false),
            settled: Cell::new(false),
            namespace,
            // NOTE: no separate drive counter — `revision` below advances
            // once per driven frame and serves as the drive count.
            tag_sequence: Cell::new(0),
            root_key: Self::root_key_for(namespace),
            revision: Rc::new(Cell::new(0)),
            mount: Cell::new(None),
        }
    }

    /// Registers a directly nested outlet whose content mounts inside this
    /// outlet's routes. Nested elements resolve to the nested outlet, so
    /// inner navigation can neither overwrite outer saved focus nor be
    /// restored over by it. Sibling outlets sharing only an ancestor need
    /// nothing: disjoint subtrees never attribute across. Transitivity
    /// follows containment — register each outlet with its direct parent.
    ///
    /// Topology is enforced before any mutation, borrowing the
    /// back-dispatch lesson without coupling to it: self-attachment and
    /// cycles are rejected (cascade driving must terminate), and each
    /// outlet has at most one live parent (cascade driving visits every
    /// registered child, so a shared child would drive twice per frame).
    /// Re-registering with the same parent is an idempotent no-op;
    /// moving parents requires [`Self::detach_nested`] first.
    /// Registration holds weakly: dropping the nested outlet releases it,
    /// and dead entries prune on every present, so repeated replacement
    /// never grows metadata.
    pub fn attach_nested(
        outlet: &Rc<RefCell<Self>>,
        nested: &Rc<RefCell<Self>>,
    ) -> Result<(), OutletAttachError> {
        if Rc::ptr_eq(outlet, nested) {
            return Err(OutletAttachError::SelfAttachment);
        }
        if nested.borrow().reaches(outlet) {
            return Err(OutletAttachError::Cycle);
        }
        {
            let child = nested.borrow();
            let mut parent = child.parent.borrow_mut();
            if let Some(current) = parent.as_ref().and_then(Weak::upgrade) {
                if Rc::ptr_eq(&current, outlet) {
                    return Ok(());
                }
                return Err(OutletAttachError::AlreadyAttached);
            }
            // A dead parent link is just a leftover: detach cleared the
            // registration but the child outlived this assignment.
            *parent = Some(Rc::downgrade(outlet));
        }
        let outlet = outlet.borrow_mut();
        let mut attached = outlet.nested.borrow_mut();
        attached.retain(|existing| {
            existing
                .upgrade()
                .is_some_and(|live| !Rc::ptr_eq(&live, nested))
        });
        attached.push(Rc::downgrade(nested));
        outlet.settled.set(false);
        Ok(())
    }

    /// Detaches a nested outlet. The child keeps its own records, bindings,
    /// and tags, but the parent's cascade no longer drives it: a detached
    /// outlet receives no frame work even while application code retains
    /// its handle. Detach also releases the child's driver claim, so
    /// ownership transfers cleanly — reattaching elsewhere (or driving it
    /// standalone, including under another runtime) claims anew.
    /// Detaching a non-child is a no-op.
    pub fn detach_nested(outlet: &Rc<RefCell<Self>>, nested: &Rc<RefCell<Self>>) {
        {
            let child = nested.borrow_mut();
            let mut parent = child.parent.borrow_mut();
            let mine = parent
                .as_ref()
                .and_then(Weak::upgrade)
                .is_some_and(|current| Rc::ptr_eq(&current, outlet));
            if mine {
                parent.take();
                child.driver.borrow_mut().take();
                child.barrier_owner.borrow_mut().take();
                child.barrier_driver.borrow_mut().take();
            }
        }
        {
            let outlet = outlet.borrow_mut();
            outlet.nested.borrow_mut().retain(|existing| {
                existing
                    .upgrade()
                    .is_some_and(|live| !Rc::ptr_eq(&live, nested))
            });
        }
    }

    /// Whether `target` is reachable from this outlet by following nested
    /// attachments. Dead entries are skipped, never traversed.
    fn reaches(&self, target: &Rc<RefCell<Self>>) -> bool {
        let mut visited: Vec<*const RefCell<Self>> = Vec::new();
        let mut stack: Vec<Rc<RefCell<Self>>> = self.live_nested();
        // The outlet itself counts: self-attachment is checked separately
        // for its error, but a zero-length path must not read as a cycle.
        while let Some(node) = stack.pop() {
            if Rc::ptr_eq(&node, target) {
                return true;
            }
            let address = Rc::as_ptr(&node);
            if visited.contains(&address) {
                continue;
            }
            visited.push(address);
            stack.extend(node.borrow().live_nested());
        }
        false
    }

    /// Frames driven through this outlet, cascade included. Each
    /// [`Self::present_frame`] on the driving root advances every
    /// participating outlet by exactly one. Reads the invalidation
    /// generation, which advances once per driven frame and needs no
    /// separate counter.
    #[must_use]
    pub fn frame_drive_count(&self) -> u64 {
        self.revision.get()
    }

    /// Mounts a nested outlet's widget with the required builder identity:
    /// a stable keyed boundary driven by the nested revision, so ancestor
    /// rebuilds retain the slot instead of remounting it. Hosts compose
    /// this inside outer route content instead of assembling stateful
    /// builders by hand; no nested `attach` is needed on top. Presenting
    /// the outer outlet drives the whole tree in one frame — nested
    /// outlets never need their own `present_frame` calls.
    pub fn nested_widget(nested: &Rc<RefCell<Self>>) -> Widget {
        let (revision, namespace) = {
            let nested = nested.borrow();
            (nested.revision.clone(), nested.namespace)
        };
        let nested_for_build = Rc::clone(nested);
        Widget::stateful_builder(revision, move |_| {
            nested_for_build.borrow().compose_and_record()
        })
        .with_key(Key::String(format!("route-outlet-slot-{namespace}")))
    }

    /// Number of live nested attachments. Dead handles prune on every
    /// present; useful for hosts composing nested outlets dynamically.
    #[must_use]
    pub fn attached_nested_count(&self) -> usize {
        self.nested
            .borrow()
            .iter()
            .filter(|weak| weak.upgrade().is_some())
            .count()
    }

    /// Live nested outlets for cascade driving.
    fn live_nested(&self) -> Vec<Rc<RefCell<Self>>> {
        self.nested
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .collect()
    }

    /// The live parent, if this outlet is attached under one.
    fn live_parent(&self) -> Option<Rc<RefCell<Self>>> {
        self.parent.borrow().as_ref().and_then(Weak::upgrade)
    }

    /// The live driver claim's runtime id, if a live runtime owns it. A
    /// dead token means teardown released the claim: treated as unowned.
    fn live_driver(&self) -> Option<u64> {
        self.driver
            .borrow()
            .as_ref()
            .and_then(|(id, token)| token.upgrade().is_some().then_some(*id))
    }

    /// Claims this outlet for `runtime`, superseding a dead owner's
    /// leftover. Callers verify conflicts first.
    fn claim_driver(&self, runtime: &Runtime) {
        if self.live_driver() != Some(runtime.id()) {
            self.accessibility.replace(Some(RouteAccessibility::new(
                &self.navigator,
                runtime.accessibility_focus(),
            )));
            // First mounting may record callbacks before attach. Activate
            // that lease in place; a different owner needs a fresh lease
            // so a callback left in the old tree cannot target it.
            let initial = self
                .barrier_driver
                .borrow()
                .is_none()
                .then(|| {
                    self.barrier_owner
                        .borrow()
                        .as_ref()
                        .map(|lease| lease.0.clone())
                })
                .flatten();
            let weak = if let Some(initial) = initial {
                initial.store(true, Ordering::Release);
                Arc::downgrade(&initial)
            } else {
                let lease = Arc::new(AtomicBool::new(true));
                let weak = Arc::downgrade(&lease);
                let scope = outlet_barrier_scope(
                    self.navigator.clone(),
                    self.namespace,
                    self.barrier_driver.clone(),
                    Some(weak.clone()),
                );
                self.barrier_owner.replace(Some(BarrierOwner(lease)));
                self.barrier_dismiss_scope.replace(scope);
                weak
            };
            self.barrier_driver
                .replace(Some((weak, runtime.dispatcher())));
        }
        *self.driver.borrow_mut() = Some((runtime.id(), runtime.driver_token()));
    }

    /// Rejects conflicting drivers for the whole tree before any mutation:
    /// the root must not nest under a live parent (drive the root
    /// instead), and every participant must be unclaimed or claimed by
    /// `runtime` — a live foreign claim fails with both identities.
    fn check_drivers(&self, runtime: &Runtime, is_root: bool) -> Result<(), OutletError> {
        if is_root && let Some(parent) = self.live_parent() {
            return Err(OutletError::SeparateDrive {
                outlet: self.id(),
                parent: parent.borrow().id(),
            });
        }
        if let Some(owner) = self.live_driver()
            && owner != runtime.id()
        {
            return Err(OutletError::DriverConflict {
                outlet: self.id(),
                owner,
                attempted: runtime.id(),
            });
        }
        for nested in self.live_nested() {
            nested.borrow().check_drivers(runtime, false)?;
        }
        Ok(())
    }

    /// Claims the whole tree for `runtime` after [`Self::check_drivers`]
    /// passes. Refreshes matching claims harmlessly.
    fn claim_tree(&self, runtime: &Runtime) {
        self.claim_driver(runtime);
        self.navigation_frame_attempt.set(self.navigator.revision());
        for nested in self.live_nested() {
            nested.borrow().claim_tree(runtime);
        }
    }

    /// Returns the navigator this outlet hosts.
    /// Publishes each route's [`ModalRoute`] to its content, so
    /// `ModalRoute::of` works inside routes. On by default, as Flutter
    /// installs the scope on every route. The scope's child is fixed, so
    /// tree prevalidation still checks route content before the outlet
    /// commits a rebuild and a malformed route fails it atomically.
    pub fn set_modal_route_scopes(&mut self, enabled: bool) {
        self.modal_route_scopes = enabled;
    }

    #[must_use]
    pub fn modal_route_scopes(&self) -> bool {
        self.modal_route_scopes
    }

    /// Whether routes presented as overlay entries ([`Route::overlay`])
    /// mount here. On by default, as Flutter's `OverlayRoute` inserts its
    /// entries into the navigator's own overlay: the entries mount in entry
    /// order at the route's stack position, an entry with a barrier veils
    /// everything below it (blocking input and semantics, and dismissing
    /// its route), and the route's transition and heroes wrap the entries.
    /// Entries are not opaque and do not maintain state while covered by
    /// an opaque page (Flutter's `OverlayEntry` defaults).
    ///
    /// Disable it when an application hosts those entries itself in an
    /// `OverlayPortal`: presenting such a stack then fails typed with
    /// [`OutletError::UnsupportedPresentation`] rather than omitting the
    /// entries silently.
    pub fn set_host_overlay_routes(&mut self, enabled: bool) {
        self.host_overlay_routes = enabled;
    }

    #[must_use]
    pub fn host_overlay_routes(&self) -> bool {
        self.host_overlay_routes
    }

    /// Configures reusable observers for this outlet's mounted lifetime.
    /// Merely composing or retaining an unmounted outlet does not attach
    /// them. Existing history is not replayed.
    #[must_use]
    pub fn with_observers(self, observers: impl IntoIterator<Item = NavigatorObserver>) -> Self {
        self.with_observer_list(RouteOutletObservers::new(observers))
    }

    /// Uses an observer list that can be changed while this outlet is mounted.
    #[must_use]
    pub fn with_observer_list(mut self, observers: RouteOutletObservers) -> Self {
        self.mounted_observers = Some(observers);
        self
    }

    #[must_use]
    pub fn navigator(&self) -> &Navigator {
        &self.navigator
    }

    /// Returns this outlet's identity, for error data and host bookkeeping.
    #[must_use]
    pub fn id(&self) -> OutletId {
        OutletId(self.namespace)
    }

    /// Whether navigation arrived that no composition consumed yet — for
    /// this outlet or any nested outlet. True before the first composition
    /// with a non-empty stack, and after navigation newer than the last
    /// consumed snapshot (including navigation during a build, whose paint
    /// lags one frame behind the bookkeeping). False once composition
    /// consumes current state. Diagnostics and custom drivers only:
    /// ordinary hosts must not poll this for mandatory work — the
    /// scheduler flag from `present_frame` carries that. It does not
    /// report failed frames (their error return does that).
    #[must_use]
    pub fn needs_frame(&self) -> bool {
        let stale = match &self.consumed {
            None => !self.navigator.routes().is_empty(),
            Some(consumed) => consumed.revision != self.navigator.revision(),
        };
        stale
            || !self.animated.borrow().exiting.is_empty()
            || self
                .live_nested()
                .iter()
                .any(|nested| nested.borrow().needs_frame())
    }

    /// Even at rest, a committed route mutation is real work for the
    /// attached runtime. Do not register a placeholder animation callback.
    pub(crate) fn requests_navigation_frame(&self, runtime: &Runtime) -> bool {
        self.live_driver() == Some(runtime.id())
            && self.live_parent().is_none()
            && self
                .mount
                .get()
                .is_some_and(|id| runtime.tree().element_with_key(&self.root_key) == Some(id))
            && self.has_unattempted_navigation(runtime.id())
    }

    fn has_unattempted_navigation(&self, runtime_id: u64) -> bool {
        if self.live_driver().is_some_and(|owner| owner != runtime_id) {
            return false;
        }
        self.navigation_frame_attempt.get() != self.navigator.revision()
            || self
                .nested
                .borrow()
                .iter()
                .filter_map(Weak::upgrade)
                .any(|nested| {
                    nested
                        .try_borrow()
                        .is_ok_and(|nested| nested.has_unattempted_navigation(runtime_id))
                })
    }

    fn note_navigation_frame_attempt(&self, runtime_id: u64) {
        if self.live_driver().is_some_and(|owner| owner != runtime_id) {
            return;
        }
        self.navigation_frame_attempt.set(self.navigator.revision());
        for nested in self.live_nested() {
            nested.borrow().note_navigation_frame_attempt(runtime_id);
        }
    }

    /// Rejects this outlet's stack when it contains overlay routes while
    /// overlay hosting is disabled. Pure check: no state changes
    /// either way.
    fn preflight(&self) -> Result<(), OutletError> {
        if self.host_overlay_routes {
            return Ok(());
        }
        let unsupported: Vec<RouteId> = self
            .navigator
            .routes()
            .iter()
            .filter(|route| route.presentation.is_overlay())
            .map(|route| route.id)
            .collect();
        if unsupported.is_empty() {
            Ok(())
        } else {
            Err(OutletError::UnsupportedPresentation {
                outlet: self.id(),
                routes: unsupported,
            })
        }
    }

    /// Validates the whole outlet tree top-down: this outlet, then every
    /// nested outlet transitively. Pure check — no revisions, captures,
    /// rebuilds, or frames happen on either outcome — so
    /// [`Self::present_frame`] runs it before driving anything and again
    /// after the frame (navigation may have moved mid-build) before
    /// committing anything. Reports the outermost offender first.
    fn preflight_tree(&self) -> Result<(), OutletError> {
        self.preflight()?;
        for nested in self.live_nested() {
            nested.borrow().preflight_tree()?;
        }
        Ok(())
    }

    /// Attaches the outlet to its mounted widget so [`Self::present_frame`]
    /// rebuilds outlet content every frame. Call once after mounting
    /// [`Self::widget`]: the mount element is located through the outlet
    /// root tag. Re-attaching replaces the previous builder harmlessly.
    ///
    /// Attachment claims the outlet for `runtime`'s driver domain: an
    /// outlet nested under a live parent, or claimed by another live
    /// runtime, is rejected before mutation. Detach (nested) or drop the
    /// owning runtime (teardown releases) before attaching elsewhere.
    ///
    /// ```rust
    /// use std::{cell::RefCell, rc::Rc};
    /// use incular_config::Constraints;
    /// use incular_core::{Color, Size};
    /// use incular_navigation::{Navigator, Page};
    /// use incular_runtime::{RouteOutlet, Runtime};
    /// use incular_widgets::{Column, Widget};
    ///
    /// let navigator = Navigator::new();
    /// let mut runtime =
    ///     Runtime::new(Column::new(Vec::<Widget>::new()).into()).unwrap();
    /// let parent = runtime.spawner().scope();
    /// let outlet = Rc::new(RefCell::new(RouteOutlet::new(&navigator, &parent)));
    /// // One-time setup: mount the outlet widget, then attach its builder.
    /// let root = runtime.tree().root().expect("root");
    /// let outlet_for_build = outlet.clone();
    /// runtime
    ///     .register_builder(root, move || {
    ///         Column::new(vec![outlet_for_build.borrow().widget()]).into()
    ///     })
    ///     .unwrap();
    /// runtime
    ///     .run_frame(Constraints::tight(Size::new(200., 200.)))
    ///     .unwrap();
    /// RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    /// navigator.push_page(Page::new("a", Widget::box_(Size::new(40., 40.), Color::WHITE)));
    /// // The single recurring operation: rebuild, frame, reconcile.
    /// let _frame =
    ///     RouteOutlet::present_frame(&outlet, &mut runtime, Constraints::tight(Size::new(200., 200.)))
    ///         .unwrap();
    /// assert!(navigator.current().is_some());
    /// ```
    pub fn attach(
        outlet: &Rc<RefCell<RouteOutlet>>,
        runtime: &mut Runtime,
    ) -> Result<(), OutletError> {
        {
            let outlet = outlet.borrow();
            if let Some(parent) = outlet.live_parent() {
                return Err(OutletError::SeparateDrive {
                    outlet: outlet.id(),
                    parent: parent.borrow().id(),
                });
            }
            if let Some(owner) = outlet.live_driver()
                && owner != runtime.id()
            {
                return Err(OutletError::DriverConflict {
                    outlet: outlet.id(),
                    owner,
                    attempted: runtime.id(),
                });
            }
        }
        let mount = {
            let outlet = outlet.borrow();
            runtime
                .tree()
                .element_with_key(&outlet.root_key)
                .ok_or_else(|| {
                    OutletError::Frame(TreeError::InvalidWidgetConfiguration {
                        widget: "RouteOutlet",
                        reason: "mount outlet.widget() in the tree before attaching".to_owned(),
                    })
                })?
        };
        // The builder carries no reactive dependencies: present_frame
        // rebuilds it explicitly, so content never refreshes behind the
        // transition bookkeeping's back.
        let outlet_for_build = Rc::clone(outlet);
        runtime
            .register_builder(mount, move || {
                outlet_for_build.borrow().compose_and_record()
            })
            .map_err(OutletError::Frame)?;
        outlet.borrow().claim_driver(runtime);
        outlet.borrow_mut().mount.set(Some(mount));
        runtime.track_route_frames(outlet);
        Ok(())
    }

    /// Builds the outlet widget: mounted routes in stack order with each
    /// route's veil as a direct sibling preceding its content, so barrier
    /// semantics block every earlier route while the veiled route itself
    /// stays visible. The visible suffix paints from the top down to the
    /// first opaque page inclusive; retained but covered routes stay
    /// Builds the outlet widget for mounting, without touching any
    /// bookkeeping: safe to call speculatively and discard. Only the
    /// mounting builders (registered by `attach`, and nested slots)
    /// acknowledge what they accept. Covered routes without retention
    /// unmount (disposal); retained ones stay mounted inert while
    /// invisible; overlay entries mount when the outlet hosts them.
    #[must_use]
    pub fn widget(&self) -> Widget {
        self.compose().0
    }

    /// Composes the widget from the current routes alongside the immutable
    /// snapshot it was built from. Pure: acquisition and composition stay
    /// together here, publication happens only where the result mounts.
    fn compose(&self) -> (Widget, FrameAttempt) {
        let input_epoch = self.navigator.input_epoch();
        let routes = self.navigator.routes();
        let attempt = FrameAttempt::of(self.navigator.revision(), &routes);
        let retained_focus_owner = self
            .focus_neutral_activation
            .and_then(|(revision, owner)| (attempt.revision == revision).then_some(owner))
            .or_else(|| {
                self.focus_neutral_reorder.and_then(|(revision, owner)| {
                    (attempt.revision == revision).then_some(owner).flatten()
                })
            });
        // Building an incoming route is speculative. Preserve the live
        // focus of a retained outgoing route until the build is admitted:
        // a builder can navigate again, fail, or request an unsupported
        // route after we have already staged the new visibility.
        let staged_focus_owner = self
            .pending
            .as_ref()
            .and_then(|pending| pending.saved)
            .map(|saved| saved.owner);
        // Top-down visibility: everything paints until (and including) the
        // first opaque page.
        let (exiting, deferred) = {
            let animated = self.animated.borrow();
            (
                animated.exiting.clone(),
                animated
                    .deferred_batch
                    .keys()
                    .copied()
                    .collect::<HashSet<_>>(),
            )
        };
        // A replaced opaque route can still sit between its incoming
        // replacement and older pages. Until that outgoing route is
        // removed, it continues to cover the pages below it.
        let covered_by_replaced: HashSet<_> = exiting
            .iter()
            .filter_map(|leaving| match leaving.placement {
                ExitPlacement::Above(under)
                    if leaving.visible
                        && leaving.until.is_some()
                        && leaving.route.obscures_routes_below() =>
                {
                    Some(under)
                }
                _ => None,
            })
            .collect();
        let mut visible = vec![false; routes.len()];
        let mut occluded = false;
        for (index, route) in routes.iter().enumerate().rev() {
            if deferred.contains(&route.id) {
                continue;
            }
            occluded |= covered_by_replaced.contains(&route.id);
            visible[index] = !occluded;
            // Flutter `TransitionRoute`: a page is opaque only once its
            // animation completes, so the route below shows while it
            // animates in.
            if route.obscures_routes_below() {
                occluded = true;
            }
        }
        // The incoming route's offstage Hero-preparation frame still owns
        // input. Do not let pointer hits fall through its invisible layout
        // to the previous route, which remains painted for this one frame.
        let preparing_current_hero = routes
            .iter()
            .any(|route| attempt.active == Some(route.id) && route.heroes().preparing_flight());
        let mut children = Vec::with_capacity(routes.len() + exiting.len() * 2);
        let entering_before_dependents = self.presented.is_some_and(|previous| {
            attempt.active != Some(previous) && self.navigator.observes_modal_currency(previous)
        });
        let mut navigation_prebuild_slot = None;
        // A replaced only route stays under its replacement.
        for leaving in exiting
            .iter()
            .filter(|leaving| leaving.placement == ExitPlacement::Bottom)
        {
            self.append_exiting_widgets(&mut children, leaving);
        }
        for (route, visible) in routes.iter().zip(visible) {
            if deferred.contains(&route.id) {
                continue;
            }
            // Unhosted overlay entries never mount here: `present_frame`
            // rejects their stacks typed (before and after the frame), so
            // reaching that skip means setup-time composition ahead of
            // validation — never half-mounted, never silent.
            // Hosted overlay routes mount like stacked content; their
            // entries carry their own barriers (see `route_body`).
            let (visible, barrier) = match OutletPlacement::of_route(route, visible) {
                OutletPlacement::Stacked { visible, barrier } => (visible, barrier),
                OutletPlacement::ExternalOverlay if self.host_overlay_routes => (visible, None),
                OutletPlacement::ExternalOverlay => continue,
            };
            if visible || route.presentation.maintains_state() {
                // Veil before content: semantic blocking hides preceding
                // siblings only, so the veil must precede its route's content
                // (paint and hit order still resolve top-down correctly, since
                // the veil sits above every earlier route). Veils follow
                // visibility: a covered retained route keeps its content but
                // not an active veil — the veil would dim and intercept input
                // for content the user can no longer see.
                if visible && let Some(barrier) = barrier {
                    children.push(self.route_veil_widget(route, &barrier, false));
                }
                let is_current = attempt.active == Some(route.id);
                if entering_before_dependents && is_current {
                    navigation_prebuild_slot = Some(children.len());
                }
                children.push(self.content_widget(
                    route,
                    visible,
                    is_current,
                    retained_focus_owner == Some(route.id) || staged_focus_owner == Some(route.id),
                    false,
                    preparing_current_hero && !is_current,
                ));
            }
            // Routes leaving above this one: replaced routes stay under
            // their replacement until it settles.
            for leaving in exiting
                .iter()
                .filter(|leaving| leaving.placement == ExitPlacement::Above(route.id))
            {
                self.append_exiting_widgets(&mut children, leaving);
            }
        }
        // Popped routes animate out on top.
        for leaving in exiting
            .iter()
            .filter(|leaving| leaving.placement == ExitPlacement::Top)
        {
            self.append_exiting_widgets(&mut children, leaving);
        }
        // The outlet root carries the mount tag so `attach` locates it;
        // route tags live on the per-route wrappers inside. A stable scope
        // wraps the stack even when empty, so the nearest
        // nested outlet owns the default dismissal of barriers within it.
        let navigator = self.navigator.clone();
        let namespace = self.namespace;
        let clip = navigator.clip_behavior();
        let stack = FocusTraversalGroup::with_inherited_policy_builder(move |context| {
            let mut scoped_children = children.clone();
            let controller = HeroControllerScope::maybe_of(context);
            if let Some(overlay) = navigator.scoped_hero_overlay(controller.is_some()) {
                scoped_children.push(
                    overlay.with_key(Key::String(format!("route-hero-overlay-{namespace}",))),
                );
            }
            if let Some(controller) = controller {
                let controller_id = controller.scope_id();
                let attachment = Widget::from(SizedBox::shrink())
                    .observe_retained_mount({
                        let navigator = navigator.clone();
                        let lease = RefCell::new(None);
                        move |mounted| {
                            if mounted {
                                *lease.borrow_mut() = Some(controller.attach_scoped(&navigator));
                            } else {
                                drop(lease.borrow_mut().take());
                            }
                        }
                    })
                    .with_key(Key::String(format!(
                        "route-hero-attachment-{namespace}-{controller_id}",
                    )));
                scoped_children.push(attachment);
            }
            let stack = Widget::from(Stack::new(scoped_children).clip_behavior(clip));
            let stack = if let Some(slot) = navigation_prebuild_slot {
                stack.with_navigation_prebuild_slot(slot)
            } else {
                stack
            };
            // As in Flutter, a Navigator consumes the inherited controller
            // itself. Its page content cannot accidentally forward it to
            // another Navigator.
            HeroControllerScope::none(stack).into()
        });
        let root = self.barrier_dismiss_scope.borrow().wrap(stack);
        let root = incular_widgets::internal::RouteInputFence::new({
            let navigator = self.navigator.clone();
            move || navigator.input_epoch() == input_epoch
        })
        .wrap(root);
        let root = incular_widgets::internal::shared_environment_scope(
            self.navigator_context.clone(),
            root,
        );
        let root = if let Some(observers) = &self.mounted_observers {
            let navigator = self.navigator.clone();
            let observers = observers.clone();
            let generation = Cell::new(None);
            root.observe_retained_mount(move |mounted| {
                if mounted {
                    generation.set(Some(observers.mount(&navigator)));
                } else if let Some(generation) = generation.take() {
                    observers.unmount(generation);
                }
            })
        } else {
            root
        };
        (root.with_key(self.root_key.clone()), attempt)
    }

    /// Composes for mounting and publishes the consumed receipt: the only
    /// path (besides [`Self::compose`]'s pure construction) that writes
    /// [`Self::composing`], stamped with the current attempt. Called
    /// solely by the mounting builders, so a discarded or speculative
    /// descriptor can never authorize a frame.
    fn compose_and_record(&self) -> Widget {
        let (widget, attempt) = self.compose();
        *self.composing.borrow_mut() = Some((self.epoch.get(), attempt));
        self.composed_at_rest.set(self.is_at_rest());
        self.settled.set(false);
        widget
    }

    /// Composes one mounted route's content inside the outlet's own
    /// visibility wrapper carrying the mount tag. The tag sits on the
    /// outlet-owned wrapper — never on the presented child — so caller
    /// keys on route content survive navigation untouched, and the tag
    /// element stays stable across visibility flips.
    fn content_widget(
        &self,
        route: &Route,
        visible: bool,
        is_current: bool,
        retained_focus: bool,
        exiting: bool,
        covered_by_hero_preparation: bool,
    ) -> Widget {
        // `ModalRoute.of` for everything the route presents, when enabled.
        let bucket = self
            .route_page_storage
            .borrow_mut()
            .entry(route.id)
            .or_default()
            .clone();
        let body = Widget::from(incular_widgets::PageStorage::with_bucket(
            bucket,
            self.route_body(route, is_current),
        ));
        let mut content = if self.modal_route_scopes {
            Widget::environment_scope(TapRegionRouteCurrent(is_current), body)
        } else {
            body
        };
        if self.modal_route_scopes
            && (route.requests_focus()
                || self.navigator.route_focus_preference(route).is_some()
                || route.directional_traversal_edge_behavior.is_some())
        {
            let scope = self
                .route_focus_scopes
                .borrow_mut()
                .entry(route.id)
                .or_insert_with(|| {
                    use incular_widgets::TraversalEdgeBehavior;
                    let node = FocusScopeNode::new();
                    node.set_traversal_edge_behavior(if cfg!(target_arch = "wasm32") {
                        TraversalEdgeBehavior::LeaveFlutterView
                    } else {
                        TraversalEdgeBehavior::ParentScope
                    });
                    MountedRouteFocusScope {
                        node,
                        key: GlobalKey::new().into(),
                    }
                })
                .clone();
            let directional_edge = route
                .directional_traversal_edge_behavior
                .unwrap_or_else(|| self.navigator.route_directional_traversal_edge_behavior());
            content = Widget::from(
                FocusScope::new(content)
                    .node(scope.node)
                    .with_mounted_directional_edge(directional_edge),
            )
            .with_key(scope.key);
        }
        if self.modal_route_scopes {
            content = Widget::environment_scope(
                ModalRoute::new(route.clone(), self.navigator.clone()),
                content,
            );
        }
        if let Some(scope) = self.navigator.route_restoration_context(route) {
            content = UnmanagedRestorationScope::with_optional_scope(scope, content).into();
        }
        content = route.observe_presented_widget(content);
        let back = self.route_back_scope(route.id);
        let content = incular_widgets::internal::shared_environment_scope(back, content);
        // A retiring page is still the same mounted subtree for the rest
        // of its animation. Toggle policies on the persistent wrappers
        // rather than replacing the route's scope and rebuilding its body.
        let content = IgnorePointer::new(content).ignoring(exiting || covered_by_hero_preparation);
        let preparing = route.heroes().preparing_flight();
        let visible = visible && !preparing;
        let visibility = Visibility::new(content)
            .visible(visible)
            .maintain_state(true)
            .maintain_focusability(retained_focus);
        // An incoming Hero route needs one complete layout without any
        // paint, input or semantics. A normally occluded route can instead
        // skip layout and keep its last geometry.
        let mut wrapped = if preparing {
            Widget::from(visibility)
        } else {
            Widget::from(visibility.defer_layout_while_hidden())
        };
        if exiting {
            wrapped = ExcludeFocus::new(ExcludeFocusTraversal::new(wrapped)).into();
        } else if !visible {
            wrapped = ExcludeFocusTraversal::new(wrapped).into();
        } else if overlay_has_barrier(&route.presentation) {
            // A barrier entry veils every earlier route: semantic blocking
            // reaches preceding siblings only, so it sits on this direct
            // outlet child; the entry's own veil blocks earlier entries.
            wrapped = wrapped.block_semantics();
        }
        wrapped.with_key(self.tag_for(route.id))
    }

    fn route_back_scope(&self, id: RouteId) -> Rc<incular_widgets::NavigationBackButtonDispatcher> {
        self.route_back_scopes
            .borrow_mut()
            .entry(id)
            .or_insert_with(|| {
                let navigator = self.navigator.clone();
                let dispatcher = Rc::new(
                    incular_widgets::NavigationBackButtonDispatcher::for_mounted_route_dispatch(
                        move || navigator.current().is_some_and(|route| route.id == id),
                        {
                            let navigator = self.navigator.clone();
                            move || navigator.mounted_dispatch_back()
                        },
                    ),
                );
                self.navigator.bind_mounted_pop_scope(id, &dispatcher);
                dispatcher
            })
            .clone()
    }

    /// What a mounted route presents: its child, or for a hosted overlay
    /// route its entries in order, each entry with a barrier preceded by
    /// that barrier's veil (Flutter's `ModalRoute` barrier and content
    /// entries), inside the route's transition and heroes.
    fn route_body(&self, route: &Route, is_current: bool) -> Widget {
        let ancestor_eligibility = (self.is_nested.get() || self.live_parent().is_some())
            .then_some(is_current && matches!(route.presentation, RoutePresentation::Page { .. }));
        let RoutePresentation::Overlay { entries } = &route.presentation else {
            return route.present_with_nested_heroes(route.child.clone(), ancestor_eligibility);
        };
        let mut layers = Vec::with_capacity(entries.len() * 2);
        for entry in entries {
            if let Some(barrier) = &entry.barrier {
                layers.push(self.veil_widget(route.id, barrier, None, None, false, false));
            }
            layers.push(entry.child.clone());
        }
        route.present_with_nested_heroes(
            Stack::new(layers)
                .clip_behavior(self.navigator.clip_behavior())
                .into(),
            ancestor_eligibility,
        )
    }

    /// Retains a popped or replaced route's paint and content until its
    /// animation ends. Its barrier stays below its old content, and
    /// neither layer takes input or focus from the new current route.
    fn append_exiting_widgets(&self, children: &mut Vec<Widget>, leaving: &Exiting) {
        let route = &leaving.route;
        if leaving.visible
            && matches!(route.transition, RouteTransition::Animated(_))
            && let Some(barrier) = route.modal_barrier()
        {
            children.push(self.route_veil_widget(route, barrier, true));
        }
        children.push(self.content_widget(route, leaving.visible, false, false, true, false));
    }

    /// Flutter's route animation lifecycle, once per frame before
    /// composition: pushed routes animate in (routes present on the first
    /// frame start complete, as `didAdd` does), a popped route animates out
    /// on top, a replaced route stays under its replacement until that
    /// completes, and every route's secondary animation follows the route
    /// above it.
    ///
    /// Routes that a declarative update added or removed follow the
    /// navigator's transition delegate instead (Flutter
    /// `TransitionDelegate`): an added route pushes or appears at once, and
    /// a removed route pops where it was or leaves at once.
    fn drive_route_animations(
        &self,
        is_mounted: &dyn Fn(&Key) -> bool,
        now: incular_core::time::Instant,
        ticker: (bool, bool),
    ) {
        let (muted, force_frames) = ticker;
        let set_policy = |controller: &AnimationController| {
            controller.set_ticker_muted(muted);
            controller.set_ticker_force_frames(force_frames);
        };
        let routes = self.navigator.routes();
        let decisions = self.navigator.take_page_transitions();
        let bulk_retirements = self.navigator.take_bulk_visual_retirements();
        let mut state = self.animated.borrow_mut();
        let initial = !state.started;
        state.started = true;
        // Flutter postpones non-animated adds below a new pushing top.
        // Until it finishes, that top transitions over the old visible page,
        // not over an intermediate page that has never been presented.
        let batch_gate = routes
            .last()
            .filter(|top| {
                !initial
                    && decisions.entering(top.id) == Some(PageEntering::Push)
                    && top.transition.route_animation().is_some()
                    && !top.transition.is_settled()
            })
            .map(|top| top.id);
        let mut pushed = Vec::new();
        for route in &routes {
            let entering = state.seen.insert(route.id);
            let add = entering && decisions.entering(route.id) == Some(PageEntering::Add);
            if add && let Some(gate) = batch_gate {
                state.deferred_batch.insert(route.id, gate);
            }
            if let Some(animation) = route.transition.route_animation() {
                let controller = animation.animation();
                set_policy(&controller);
                if !entering {
                    let former = state.presented.iter().find(|former| former.id == route.id);
                    if let Some(former) = former {
                        continue_animation(former, animation, &controller);
                    }
                } else if !state.deferred_batch.contains_key(&route.id) {
                    if initial || add {
                        controller.set_value(1.0);
                    } else if controller.is_dismissed() {
                        animation.start_transition(true);
                    }
                }
            }
            if entering {
                pushed.push(route.id);
            }
        }
        let mut batch_completed = Vec::new();
        if !state.deferred_batch.is_empty() {
            let indices: HashMap<_, _> = routes
                .iter()
                .enumerate()
                .map(|(index, route)| (route.id, index))
                .collect();
            let mut completing_gates = HashSet::new();
            state.deferred_batch.retain(|route, gate| {
                let Some(&entry_index) = indices.get(route) else {
                    return false;
                };
                let waiting = indices.get(gate).is_some_and(|&gate_index| {
                    let gate_route = &routes[gate_index];
                    gate_index > entry_index
                        && !gate_route.transition.is_settled()
                        && gate_route.transition.animation().is_some_and(|controller| {
                            if !controller.is_done_at(now) {
                                return true;
                            }
                            if completing_gates.insert(*gate) {
                                batch_completed.push((gate_index, false, controller));
                            }
                            false
                        })
                });
                if !waiting && let Some(controller) = routes[entry_index].transition.animation() {
                    batch_completed.push((entry_index, true, controller));
                }
                waiting
            });
        }
        let live: HashSet<RouteId> = routes.iter().map(|route| route.id).collect();
        let previous = std::mem::take(&mut state.presented);
        let previous_top = previous.last().map(|route| route.id);
        if !bulk_retirements.is_empty() {
            let mut placement_for_removed_anchors = HashMap::new();
            for leaving in &mut state.exiting {
                if !leaving.bulk {
                    continue;
                }
                let Some(replacement) = leaving
                    .until
                    .and_then(|gate| bulk_retirements.get(&gate))
                    .copied()
                    .filter(|replacement| live.contains(replacement))
                else {
                    continue;
                };
                leaving.until = Some(replacement);
                if let ExitPlacement::Above(anchor) = leaving.placement
                    && !live.contains(&anchor)
                {
                    leaving.placement = *placement_for_removed_anchors
                        .entry(anchor)
                        .or_insert_with(|| {
                            previous
                                .iter()
                                .take_while(|route| route.id != anchor)
                                .filter(|route| live.contains(&route.id))
                                .last()
                                .map_or(ExitPlacement::Bottom, |route| {
                                    ExitPlacement::Above(route.id)
                                })
                        });
                }
            }
        }
        let mut preceding_live = None;
        for old in &previous {
            if live.contains(&old.id) {
                preceding_live = Some(old.id);
                continue;
            }
            state.seen.remove(&old.id);
            if let Some(&replacement) = bulk_retirements.get(&old.id)
                && live.contains(&replacement)
            {
                let was_mounted = self.tags.borrow().get(&old.id).is_some_and(is_mounted);
                if was_mounted {
                    state.exiting.push(Exiting {
                        route: old.clone(),
                        placement: preceding_live
                            .map_or(ExitPlacement::Bottom, ExitPlacement::Above),
                        visible: previous_top == Some(old.id),
                        bulk: true,
                        until: Some(replacement),
                    });
                }
                // Uninstalled routes do not get mounted just to retire.
                continue;
            }
            let decision = decisions.exiting(old.id);
            if previous_top == Some(old.id)
                && let Some(replacement) = routes
                    .last()
                    .filter(|replacement| pushed.contains(&replacement.id))
                && (decision.is_none()
                    || (decision.is_some_and(|(exit, _)| !exit.animates())
                        && decisions.entering(replacement.id) == Some(PageEntering::Push)
                        && replacement.heroes().preparing_flight()))
            {
                // A push replacement keeps the old presentation under the
                // new one even when the old route has no animation. The
                // initial Hero layout needs the same source when a pages
                // update completes the old top instead of reversing it.
                let placement = routes
                    .iter()
                    .rev()
                    .skip(1)
                    .find(|candidate| !state.deferred_batch.contains_key(&candidate.id))
                    .map_or(ExitPlacement::Bottom, |candidate| {
                        ExitPlacement::Above(candidate.id)
                    });
                state.exiting.push(Exiting {
                    route: old.clone(),
                    placement,
                    visible: true,
                    bulk: false,
                    until: Some(replacement.id),
                });
                continue;
            }
            let Some(controller) = old.transition.animation() else {
                continue;
            };
            if controller.is_dismissed() {
                continue;
            }
            if let Some((exiting, location)) = decision {
                // A declarative removal: the delegate decided.
                if exiting.animates() {
                    let placement = if previous_top == Some(old.id) {
                        ExitPlacement::Top
                    } else {
                        location
                            .filter(|location| live.contains(location))
                            .map_or(ExitPlacement::Bottom, ExitPlacement::Above)
                    };
                    reverse_exit(old, &controller, now);
                    state.exiting.push(Exiting {
                        route: old.clone(),
                        placement,
                        visible: true,
                        bulk: false,
                        until: None,
                    });
                }
                continue;
            }
            // Only the top route animates out; a route removed from below
            // goes at once, as Flutter's `removeRoute` does.
            if previous_top != Some(old.id) {
                continue;
            }
            // `pop`: the route animates out on top of the stack.
            reverse_exit(old, &controller, now);
            state.exiting.push(Exiting {
                route: old.clone(),
                placement: ExitPlacement::Top,
                visible: true,
                bulk: false,
                until: None,
            });
        }
        for exiting in &state.exiting {
            if let Some(animation) = exiting.route.transition.route_animation() {
                set_policy(&animation.animation());
            }
        }
        let finished = retain_unfinished_exits(&mut state, &routes, now);
        state.presented = routes.clone();
        // Secondary animations follow the logical successor. A replaced
        // page may remain below its replacement for paint, but it is not
        // a logical successor: it can only be the old train in a handoff.
        let mut order = Vec::with_capacity(routes.len() + state.exiting.len());
        order.extend(
            state
                .exiting
                .iter()
                .filter(|leaving| leaving.placement == ExitPlacement::Bottom)
                .map(|leaving| (&leaving.route, true, leaving.until.is_some())),
        );
        for route in &routes {
            if state.deferred_batch.contains_key(&route.id) {
                continue;
            }
            order.push((route, false, false));
            order.extend(
                state
                    .exiting
                    .iter()
                    .filter(|leaving| leaving.placement == ExitPlacement::Above(route.id))
                    .map(|leaving| (&leaving.route, true, leaving.until.is_some())),
            );
        }
        order.extend(
            state
                .exiting
                .iter()
                .filter(|leaving| leaving.placement == ExitPlacement::Top)
                .map(|leaving| (&leaving.route, true, leaving.until.is_some())),
        );
        let mut above: Option<(&Route, bool)> = None;
        for (route, exiting, replaced) in order.into_iter().rev() {
            let animation = route.transition.route_animation();
            if let Some(animation) = animation {
                animation.update_secondary_animation(above.and_then(|(next, exiting)| {
                    let next_animation = next.transition.route_animation()?;
                    route
                        .moves_for(next)
                        .then(|| (next_animation.primary_animation(), exiting))
                }));
                animation.update_received_transition(above.map(|(next, exiting)| {
                    let delegate = next
                        .transition
                        .route_animation()
                        .filter(|_| route.accepts_transition_to(next))
                        .and_then(|animation| animation.delegated_transition());
                    (delegate, exiting)
                }));
            }
            if !replaced {
                above = Some((route, exiting));
            }
        }
        drop(state);
        // Flutter flushes the history from the top down. Listeners on
        // completed additions must not depend on hash iteration order.
        batch_completed.compact_sort_by_key(|(index, _, _)| std::cmp::Reverse(*index));
        for (_, complete, controller) in batch_completed {
            if complete {
                controller.set_value(1.0);
            } else {
                controller.tick(now);
            }
        }
        // A popped route that left on this frame no longer mounts, so the
        // runtime will not tick its controller again: settle it here, at the
        // frame time, so its listeners still hear the dismissal on the frame
        // it happens (Flutter's `AnimationStatus.dismissed`). The bookkeeping
        // borrow is released first because listeners may reenter.
        for controller in finished {
            controller.tick(now);
        }
    }

    /// Veils the outlet area for one route through the shared animated
    /// barrier mechanism: unconditional pointer interception, background
    /// semantics blocked for every preceding sibling, and dismissal that
    /// pops the barrier's own route — never whatever happens to be on top.
    /// The veil is a direct stack sibling preceding its content (not nested
    /// inside it) so semantic blocking reaches across routes while the
    /// route's own content stays visible; it is sized to the outlet area
    /// because an unsized barrier container collapses and lets taps fall
    /// through to the supposedly blocked content.
    fn route_veil_widget(&self, route: &Route, barrier: &ModalBarrier, exiting: bool) -> Widget {
        let (animation, builder, ignoring) = match &route.transition {
            RouteTransition::Animated(route_animation) => {
                let controller = route_animation.animation();
                let ignoring = exiting || !controller.is_forward_or_completed();
                let builder = route.modal_barrier_builder().map(|builder| {
                    (
                        builder.clone(),
                        RouteBarrierDetails {
                            animation: route_animation.primary_animation(),
                            barrier_color: Some(barrier.color),
                            barrier_label: barrier.label.clone(),
                            barrier_dismissible: barrier.dismissible,
                        },
                    )
                });
                let animation = (barrier.color.alpha != 0).then(|| {
                    let color = barrier.color;
                    let mut transparent = color;
                    transparent.alpha = 0;
                    let primary = route_animation.primary_animation();
                    let curve = route.modal_barrier_curve();
                    OptionalColorAnimation::from_sample(controller, move || {
                        let color = incular_core::Color::interpolate(
                            transparent,
                            color,
                            curve.transform(primary.value()),
                        );
                        (color.alpha != 0).then_some(color)
                    })
                });
                (animation, builder, ignoring)
            }
            _ => (None, None, exiting),
        };
        self.veil_widget(route.id, barrier, animation, builder, ignoring, true)
            .with_key(self.route_barrier_key(route.id))
    }

    fn route_barrier_key(&self, route: RouteId) -> Key {
        Key::String(format!("route-veil-{}-{route:?}", self.namespace))
    }

    pub(crate) fn root_key_for(namespace: u64) -> Key {
        Key::String(format!("route-outlet-root-{namespace}"))
    }

    /// Finds the mounted barrier for this route in this outlet only.
    /// Covered retained pages do not retain an active barrier.
    #[must_use]
    pub fn mounted_route_barrier(&self, tree: &WidgetTree, route: RouteId) -> Option<ElementId> {
        tree.element_with_key(&self.route_barrier_key(route))
    }

    fn veil_widget(
        &self,
        route: RouteId,
        barrier: &ModalBarrier,
        animation: Option<OptionalColorAnimation>,
        builder: Option<(RouteBarrierBuilder, RouteBarrierDetails)>,
        ignoring: bool,
        route_barrier: bool,
    ) -> Widget {
        let navigator = self.navigator.clone();
        let driver = self.barrier_driver.clone();
        let expected_driver = self
            .barrier_owner
            .borrow()
            .as_ref()
            .map(|lease| Arc::downgrade(&lease.0));
        let namespace = self.namespace;
        let barrier = barrier.clone();
        let widget = Widget::from(LayoutBuilder::new(move |context, constraints| {
            // Bounded hosts (windows, dialogs) size the veil to the outlet
            // area; unbounded heights fall back to the raw veil, which still
            // blocks its own content but cannot cover an unknown area.
            let size = constraints.biggest();
            let navigator = navigator.clone();
            let driver = driver.clone();
            let expected_driver = expected_driver.clone();
            let dismiss = move || {
                dismiss_outlet_barrier(
                    &navigator,
                    namespace,
                    route,
                    &driver,
                    expected_driver.as_ref(),
                )
            };
            let veiled: Widget = if let Some(animation) = &animation {
                let mut veil = AnimatedModalBarrier::with_optional_color(animation.clone())
                    .dismissible(barrier.dismissible)
                    .after_route_content(route_barrier)
                    .dismissal_handler(dismiss);
                if let Some(label) = &barrier.label {
                    veil = veil.semantics_label(label.clone());
                }
                veil.into()
            } else {
                let mut veil = ModalBarrierWidget::new()
                    .color((barrier.color.alpha != 0).then_some(barrier.color))
                    .dismissible(barrier.dismissible)
                    .after_route_content(route_barrier)
                    .dismissal_handler(dismiss);
                if let Some(label) = &barrier.label {
                    veil = veil.semantics_label(label.clone());
                }
                veil.into()
            };
            let veiled = match &builder {
                Some((builder, details)) => builder(context, details.clone(), veiled),
                None => veiled,
            };
            if size.width.is_finite() && size.height.is_finite() {
                SizedBox::from_dimensions(Some(size.width), Some(size.height), Some(veiled)).into()
            } else {
                veiled
            }
        }))
        .block_semantics();
        // The reverse veil keeps painting above the previous page, but it
        // no longer takes pointer input or dismisses a different route.
        if ignoring {
            IgnorePointer::new(widget).into()
        } else {
            widget
        }
    }

    /// Returns the route task scope for spawning route-bound work, if the
    /// route is currently mounted and bound.
    #[must_use]
    pub fn route_task_scope(&self, route: RouteId) -> Option<TaskScope> {
        self.bindings
            .get(&route)
            .map(|binding| binding.scope().clone())
    }

    /// Presents one production frame through the outlet: validates the
    /// tree, captures any pending transition, rebuilds outlet content,
    /// runs layout, then commits the transition against the mounted tree.
    /// This is the supported recurring operation: the save runs before
    /// the frame reconciles (rebuilding may unmount covered content and
    /// the drain clears dead focus), while the restore runs after layout
    /// when targets are eligible.
    ///
    /// Takes the outlet shared (rather than `&mut self`) because the
    /// attached builder reenters it immutably while the frame runs; short
    /// borrows never span the frame. Driving claims the whole tree for
    /// `runtime`: presenting a nested child directly, or through a second
    /// live runtime, fails before any mutation. A rebuild or frame failure
    /// keeps the pending capture for a safe retry instead of consuming the
    /// activation, and navigation mid-frame abandons the stale capture
    /// without touching committed records.
    pub fn present_frame(
        outlet: &Rc<RefCell<Self>>,
        runtime: &mut Runtime,
        constraints: Constraints,
    ) -> Result<(DisplayList, FrameStats), OutletError> {
        Self::present_frame_at(outlet, runtime, constraints, incular_core::time::now())
    }

    /// [`Self::present_frame`] at a given frame time, for deterministic
    /// animation tests and embedders with their own clock.
    pub fn present_frame_at(
        outlet: &Rc<RefCell<Self>>,
        runtime: &mut Runtime,
        constraints: Constraints,
        now: incular_core::time::Instant,
    ) -> Result<(DisplayList, FrameStats), OutletError> {
        // Unsupported stacks anywhere in the tree fail before revisions,
        // capture, rebuild, frame, or reconcile — nothing mounted or
        // committed changes on this path. Driver conflicts fail next, also
        // before any mutation; the claim lands only on this success path.
        {
            let outlet = outlet.borrow();
            let admissible = outlet
                .preflight_tree()
                .and_then(|()| outlet.check_drivers(runtime, true));
            if admissible.is_err()
                && outlet.live_driver() == Some(runtime.id())
                && outlet.live_parent().is_none()
            {
                outlet.note_navigation_frame_attempt(runtime.id());
            }
            admissible?;
            outlet.claim_tree(runtime);
        }
        runtime.cancel_stale_navigation_presses();
        {
            let mut outlet = outlet.borrow_mut();
            outlet.begin_frame(runtime, now);
        }
        // The fallible section runs builders, layout, and reconciliation —
        // all application-reachable code. The attempt guard owns cleanup:
        // every early return — and panic unwind — drops it armed and
        // resets the schedule memos, since a failed present consumes
        // nothing and the next success must re-evaluate outstanding work.
        // Neither path repairs tree state — recovery stays the retry's
        // job.
        let mut attempt = AttemptGuard::arm(outlet, runtime.id());
        // Rebuild outlet content explicitly before framing: reactive
        // dependencies alone cannot cover content the host descriptors
        // never mention, and an explicit rebuild keeps mounting ordered
        // with the capture above. A vanished mount (unmounted content
        // prunes its builder) detaches gracefully instead of erroring —
        // or panicking — every frame. The existence check precedes the
        // rebuild because pruned builders no longer fail with
        // `MissingElement`.
        let attached = outlet
            .borrow()
            .mount
            .get()
            .filter(|mount| runtime.tree().element_exists(*mount));
        if attached.is_none() {
            outlet.borrow_mut().mount.set(None);
        }
        if let Some(mount) = attached {
            match runtime.rebuild_from_builder(mount) {
                Ok(()) => {}
                Err(TreeError::MissingElement(_)) => {
                    outlet.borrow_mut().mount.set(None);
                }
                Err(error) => return Err(OutletError::Frame(error)),
            }
        }
        // No post-rebuild sampling here: each outlet's builders publish
        // what they actually consume (see `consumed`), and reconciliation
        // adopts it. Sampling afterward would credit the rebuild with
        // navigation it never saw.
        let output = runtime.run_frame_at(constraints, now)?;
        // A preflight snapshot cannot authorize later content: builders
        // may have navigated mid-frame, so the tree re-validates before
        // anything commits. On failure the pending capture survives for a
        // retry (which preflights first anyway) and no commit, bind,
        // prune, or restore runs — the error names the offender instead
        // of silently omitting its content.
        outlet.borrow().preflight_tree()?;
        Self::finish_frame(outlet, runtime, &mut attempt);
        Ok(output)
    }

    /// Commits what a successful frame built for the whole outlet tree, then
    /// tells focus and navigation listeners.
    fn finish_frame(
        outlet: &Rc<RefCell<Self>>,
        runtime: &mut Runtime,
        attempt: &mut AttemptGuard<'_>,
    ) {
        let mut focus_deliveries = Vec::new();
        let mut navigation_notices = Vec::new();
        #[cfg(debug_assertions)]
        let mut disposed_routes = Vec::new();
        outlet.borrow_mut().reconcile_tree(
            runtime,
            &mut focus_deliveries,
            &mut navigation_notices,
            #[cfg(debug_assertions)]
            &mut disposed_routes,
        );
        attempt.disarm();
        // Successful-but-stale output schedules its own follow-up: paint
        // may lag the bookkeeping by a frame, and the run_frame reset
        // wipes anything flagged mid-frame. Quiet frames schedule
        // nothing; errors never reach here.
        outlet.borrow().flag_stale_frames(runtime);
        // Debug listeners may navigate. Deliver only after releasing
        // the outlet and the retained tree's mutable borrows.
        #[cfg(debug_assertions)]
        if !disposed_routes.is_empty() {
            drop(disposed_routes);
            outlet.borrow().flag_stale_frames(runtime);
        }
        for delivery in focus_deliveries {
            delivery.deliver(runtime);
        }
        // Listener callbacks can navigate. They run after the mounted tree
        // is committed and with no outlet or navigator borrow held.
        if !navigation_notices.is_empty() {
            for notice in navigation_notices {
                if notice.initial_before_will_pop {
                    notice.dispatcher.dispatch(&NavigationNotification {
                        kind: NavigationNotificationKind::RouteStackChanged,
                        route_information: None,
                        can_handle_pop: false,
                        error: None,
                    });
                }
                notice.dispatcher.dispatch(&NavigationNotification {
                    kind: NavigationNotificationKind::RouteStackChanged,
                    route_information: None,
                    can_handle_pop: notice.can_handle_pop,
                    error: None,
                });
            }
            outlet.borrow().flag_stale_frames(runtime);
        }
    }

    /// Captures a pending transition when none is outstanding and the
    /// active route moved since the last commit. The actual primary
    /// focus may belong to a lower route when the top opted out. The
    /// owner and target are read once into the pending slot. An
    /// abandoned destination can still cover the outgoing widget and clear
    /// its focus, so reuse that initial read when recapturing the same
    /// outgoing route. Committed records change only on a valid transition.
    fn capture_transition(&mut self, runtime: &Runtime, prior: Option<&PendingTransition>) {
        if self.pending.is_some() {
            return;
        }
        let active = self.navigator.current().map(|route| route.id);
        if active == self.presented {
            return;
        }
        let saved = self
            .presented
            .filter(|&previous| self.navigator.lifetime_of(previous).is_some())
            .and_then(|previous| {
                if let Some(prior) = prior.filter(|prior| prior.previous == Some(previous)) {
                    prior.saved
                } else {
                    let owner = self.focus.current_owner(runtime)?;
                    self.navigator.lifetime_of(owner)?;
                    self.focus
                        .read_owned_focus(runtime, owner)
                        .map(|target| RouteFocusCapture { owner, target })
                }
            });
        // Push and replacement can request focus from outside this
        // navigator. Returning to a route that was already presented is
        // not a new focus request, nor is a reentrant request from a
        // different element after this capture.
        let external_focus = active
            .filter(|id| !self.bindings.contains_key(id))
            .and_then(|incoming| {
                if let Some(prior) = prior.filter(|prior| prior.incoming == Some(incoming)) {
                    prior.external_focus
                } else {
                    runtime.focused_element().filter(|&element| {
                        self.focus.current_owner(runtime).is_none()
                            && Self::outside_any_route(runtime, element)
                    })
                }
            });
        self.pending = Some(PendingTransition {
            previous: self.presented,
            incoming: active,
            saved,
            external_focus,
            attempt: FrameAttempt::capture(&self.navigator),
        });
    }

    fn outside_any_route(runtime: &Runtime, element: ElementId) -> bool {
        // Two independently hosted navigators in the same runtime must
        // not treat each other's route-owned focus as a free stage.
        runtime
            .tree()
            .with_element_context(element, |context| context.find::<ModalRoute>().is_none())
            .unwrap_or(false)
    }

    /// Commits the pending transition when the frame actually presented
    /// it: the active route still matches the captured incoming route, the
    /// incoming lifetime is alive, and the attempt snapshot still covers
    /// the navigator — so the mounted content is the transition's own.
    /// Anything else — navigation mid-frame beyond order/child-only
    /// changes, or a removed incoming route — abandons the capture and
    /// re-captures fresh, leaving committed records alone. Returns whether
    /// a transition committed.
    fn commit_transition(&mut self, runtime: &mut Runtime) -> bool {
        let active = self.navigator.current().map(|route| route.id);
        let Some(pending) = self.pending.take() else {
            return false;
        };
        if active.is_some() && active == pending.previous && active == self.presented {
            // The entire push unwound before a transition committed.
            // A stale frame may still cover the returning route. Keep
            // the original snapshot until that route is actually mounted
            // as current, then restore only onto a vacant focus slot.
            if self
                .consumed
                .as_ref()
                .is_some_and(|attempt| attempt.active == active && attempt.covers(&self.navigator))
            {
                if let Some(saved) = pending.saved {
                    self.focus.restore_capture_if_vacant(
                        runtime,
                        &self.navigator,
                        saved.owner,
                        saved.target,
                    );
                }
            } else {
                self.pending = Some(pending);
            }
            return false;
        }
        if active != pending.incoming
            || pending
                .incoming
                .is_some_and(|incoming| self.navigator.lifetime_of(incoming).is_none())
            || !pending.attempt.covers(&self.navigator)
        {
            // Stale capture (already taken above): re-capture fresh for the
            // route that actually won, without writing anything first.
            self.capture_transition(runtime, Some(&pending));
            return false;
        }
        let enters_requested_scope = self
            .navigator
            .current()
            .is_some_and(|route| self.navigator.route_requests_focus(&route));
        let release_staged_focus = enters_requested_scope
            && pending.saved.is_some_and(|saved| {
                Some(saved.owner) != active
                    && runtime.focused_element() == Some(saved.target)
                    && self.focus.current_owner(runtime) == Some(saved.owner)
                    && !self.focus_neutral_reorder.is_some_and(|(revision, owner)| {
                        revision == self.navigator.revision() && owner == Some(saved.owner)
                    })
            });
        if let Some(previous) = pending.previous {
            self.focus.commit_saved(
                previous,
                pending
                    .saved
                    .filter(|saved| saved.owner == previous)
                    .map(|saved| saved.target),
            );
            self.neutral_focus_returns.remove(&previous);
            if release_staged_focus && let Some(saved) = pending.saved {
                self.neutral_focus_returns.insert(previous, saved);
            }
        }
        self.presented = active;
        self.pending = None;
        // The capture belongs to the previously committed stack until
        // this point. Release only that exact target; do not blur an
        // unrelated or reentrant focus request made during the build.
        let release_external_focus = enters_requested_scope
            && active
                .and_then(|route| self.scope_focus_target(runtime, route))
                .is_some()
            && pending.external_focus.is_some_and(|element| {
                runtime.focused_element() == Some(element)
                    && self.focus.current_owner(runtime).is_none()
                    && Self::outside_any_route(runtime, element)
            });
        if release_staged_focus || release_external_focus {
            runtime.set_focus(None);
        }
        true
    }

    /// Drops records, bindings, and tags for permanently removed routes.
    /// Lifetime-end notifications already fired at commit time, so bound
    /// scopes were cancelled before their bindings drop here. Unmounted
    /// but live routes (covered, retained, disposal-unmounted) keep
    /// everything: removal is a lifetime event, not a mount event.
    fn prune_removed(&mut self) {
        self.focus.retain_mounted(&self.navigator);
        self.neutral_focus_returns.retain(|route, saved| {
            self.navigator.lifetime_of(*route).is_some()
                && self.navigator.lifetime_of(saved.owner).is_some()
        });
        self.bindings
            .retain(|id, _| self.navigator.lifetime_of(*id).is_some());
        let animated = self.animated.borrow();
        self.tags.borrow_mut().retain(|id, _| {
            self.navigator.lifetime_of(*id).is_some()
                || animated
                    .exiting
                    .iter()
                    .any(|leaving| leaving.route.id == *id)
        });
        let tags = self.tags.borrow();
        self.route_focus_scopes
            .get_mut()
            .retain(|id, _| tags.contains_key(id));
        self.route_back_scopes
            .get_mut()
            .retain(|id, _| tags.contains_key(id));
        self.route_page_storage
            .get_mut()
            .retain(|id, _| tags.contains_key(id));
    }

    /// Binds every live route lacking a binding. Scope ownership follows
    /// the route lifetime — not mounted content: covered, retained, and
    /// even disposal-unmounted routes stay bound while alive, so their
    /// tasks outlive their pixels; only permanent removal ends them.
    /// Focus records are the mounted-content side of the integration
    /// (attributed through the live tree); bindings are the lifetime side
    /// (keyed by navigator state, including routes with no pixels).
    fn ensure_bindings(&mut self) {
        for route in self.navigator.routes() {
            if !self.bindings.contains_key(&route.id)
                && let Some(lifetime) = self.navigator.lifetime_of(route.id)
            {
                self.bindings.insert(
                    route.id,
                    RouteTaskBinding::bind(&self.task_parent, &lifetime),
                );
            }
        }
    }

    fn scope_focus_target(&self, runtime: &Runtime, route: RouteId) -> Option<ElementId> {
        let tree = runtime.tree();
        let scopes = self.route_focus_scopes.borrow();
        let semantic_wrapper = tree.element_with_key(&scopes.get(&route)?.key)?;
        let anchor = tree.focus_scope_anchor_at(semantic_wrapper)?;
        tree.can_request_focus(anchor).then_some(anchor)
    }

    /// Restores on committed transitions; otherwise retries a pending
    /// restore only when it cannot displace valid focus (deferred content
    /// may have mounted or enabled through ordinary invalidation since).
    fn restore_or_retry(&mut self, runtime: &mut Runtime, transitioned: bool) {
        let current = self.navigator.with_routes(|routes| {
            let route = routes.next_back()?;
            Some((route.id, self.navigator.route_focus_preference(route)))
        });
        let Some((id, preference)) = current else {
            return;
        };
        if preference == Some(false) {
            if transitioned
                && self.presented == Some(id)
                && let Some(saved) = self.neutral_focus_returns.remove(&id)
            {
                self.focus.restore_capture_if_vacant(
                    runtime,
                    &self.navigator,
                    saved.owner,
                    saved.target,
                );
            }
            return;
        }
        if transitioned {
            if self.presented != Some(id) {
                // A focus listener navigated after commitment. The new
                // route must mount before its focus can be restored.
                return;
            }
            self.focus.restore_saved(runtime, &self.navigator, id);
            let current = self.navigator.current();
            if current.is_some_and(|route| self.navigator.route_requests_focus(&route))
                && runtime.focused_element().is_none()
                && !self.focus.has_saved_target(id)
                && let Some(element) = self.scope_focus_target(runtime, id)
            {
                // A page without a focused child still owns primary
                // focus at its scope. Do not take valid outside focus or
                // replace an explicit invalidated saved target.
                runtime.set_focus(Some(element));
            }
        } else {
            self.focus.restore_if_vacant(runtime, &self.navigator, id);
        }
    }

    /// Promotes the in-flight composition into the published snapshot and
    /// adopts it into the pending attempt — without touching the outgoing
    /// save — so the commit judges built content, and retries describe
    /// their own build. Runs only on the success path (reconciliation),
    /// so failed composition publishes nothing; skipped builders simply
    /// re-promote their previous publication. Only mounting builders
    /// write the slot, and only the current attempt's receipt adopts: a
    /// stale receipt (failed attempt, predated capture) authorizes
    /// nothing even at a matching revision. Within the attempt, only
    /// newer-or-equal snapshots relabel. All values are immutable copies,
    /// so application callbacks running later in reconciliation cannot
    /// relabel built content.
    fn adopt_consumed(&mut self) {
        let Some((epoch, composing)) = self.composing.borrow().clone() else {
            return;
        };
        if epoch != self.epoch.get() {
            return;
        }
        if let Some(pending) = self.pending.as_mut()
            && composing.revision >= pending.attempt.revision
        {
            pending.attempt = composing.clone();
        }
        self.consumed = Some(composing);
    }

    /// Schedules follow-up frames for stale output through the runtime's
    /// own invalidation (`request_frame`) — but only for revisions never
    /// scheduled before. Successful output older than live navigation
    /// still requires a frame, and ordinary hosts must not poll
    /// [`Self::needs_frame`] to discover it; the edge trigger keeps
    /// unconsumable staleness (and every quiet frame) from scheduling
    /// anything. Errors return before reconciliation, so rejected stacks
    /// schedule no retry loop. Nested staleness wakes the root driver
    /// through the same cascade. The per-revision suppression loses no
    /// outstanding demand: failures and panics reset it, and every new
    /// navigation (including slot remounts) carries a new revision.
    fn flag_stale_frames(&self, runtime: &mut Runtime) {
        let live = self.navigator.revision();
        // This revision has either been presented or is covered by the
        // existing one-shot follow-up below. Don't request it a second way.
        self.navigation_frame_attempt.set(live);
        let stale = match &self.consumed {
            None => !self.navigator.routes().is_empty(),
            Some(consumed) => consumed.revision != live,
        };
        if stale && self.signaled.get() != live {
            self.signaled.set(live);
            runtime.request_frame();
        }
        for nested in self.live_nested() {
            nested.borrow().flag_stale_frames(runtime);
        }
    }

    /// Forgets what a failed present noted for the runtime.
    fn forget_attempt(&self, runtime_id: u64) {
        self.reset_signaled_tree();
        // An unsuccessful present must not spin a redraw on the rejected
        // revision. A new navigation can request one again.
        self.note_navigation_frame_attempt(runtime_id);
    }

    /// Clears schedule memos across the tree. A failed present consumes
    /// nothing, so its suppression must not survive: the next success
    /// re-evaluates outstanding work from scratch.
    fn reset_signaled_tree(&self) {
        self.signaled.set(0);
        for nested in self.live_nested() {
            nested.borrow().reset_signaled_tree();
        }
    }

    /// Post-frame reconciliation: adopt the consumed snapshot, commit the
    /// pending transition against it, then prune, bind, and restore or
    /// retry. The commit runs before pruning so a just-committed record
    /// for a route removed mid-frame is dropped rather than resurrected.
    fn reconcile_presented(&mut self, runtime: &mut Runtime) {
        self.adopt_consumed();
        let transitioned = self.commit_transition(runtime);
        self.prune_removed();
        self.ensure_bindings();
        self.follow_focus(runtime, transitioned);
    }

    /// Gives the active route its focus, unless only the order of the routes
    /// changed.
    fn follow_focus(&mut self, runtime: &mut Runtime, transitioned: bool) {
        if !self.focus_neutral_reorder.is_some_and(|(revision, _)| {
            revision == self.navigator.revision()
                && self
                    .consumed
                    .as_ref()
                    .is_some_and(|attempt| attempt.revision == revision)
        }) {
            self.restore_or_retry(runtime, transitioned);
        }
    }

    fn capture_focus_neutral_reorder(&mut self, runtime: &Runtime) {
        let revision = self.navigator.revision();
        let Some(previous) = self.consumed.as_ref() else {
            self.focus_neutral_reorder = None;
            return;
        };
        if let Some((recorded_revision, owner)) = self.focus_neutral_reorder.as_mut()
            && *recorded_revision == revision
        {
            if owner.is_some() && self.focus.current_owner(runtime) != *owner {
                *owner = None;
            }
            return;
        }
        let prior_reorder = self.focus_neutral_reorder.take();
        if previous.revision == revision {
            return;
        }
        let current = FrameAttempt::capture(&self.navigator);
        if current.members == previous.members {
            // A compatible Page update in the same order is not a new
            // focus request either. Keep the existing no-push policy.
            if let Some((_, owner)) = prior_reorder {
                let live_owner = self.focus.current_owner(runtime);
                self.focus_neutral_reorder =
                    Some((revision, owner.filter(|id| live_owner == Some(*id))));
            }
            return;
        }
        if current.members.len() != previous.members.len() {
            return;
        }
        let former: HashSet<_> = previous.members.iter().copied().collect();
        if current.members.iter().all(|id| former.contains(id)) {
            self.focus_neutral_reorder = Some((
                revision,
                self.focus
                    .current_owner(runtime)
                    .filter(|id| former.contains(id)),
            ));
        }
    }

    fn advance_attempt(&self) {
        self.settled.set(false);
        self.epoch.set(self.epoch.get().wrapping_add(1));
        let revision = self.revision.get().checked_add(1);
        self.revision.set(revision.expect("revision exhausted"));
    }

    /// Bumps this outlet and every nested outlet, then captures pending
    /// transitions top-down. One call drives the whole outlet tree, so a
    /// single frame presents nested navigation without rendering the
    /// runtime once per outlet. The topology guarantees (acyclic,
    /// single-parent) make every participant reachable exactly once.
    fn begin_frame(&mut self, runtime: &Runtime, now: incular_core::time::Instant) {
        #[cfg(debug_assertions)]
        self.route_allocation_claims
            .extend(self.navigator.route_allocation_claims());

        self.advance_attempt();
        let ticker = self
            .mount
            .get()
            .filter(|&element| runtime.tree().element_exists(element))
            .map(|element| runtime.tree().owner_ticker_policy(element))
            .unwrap_or((false, false));
        let tree = runtime.tree();
        self.drive_route_animations(&|key| tree.element_with_key(key).is_some(), now, ticker);
        self.capture_focus_neutral_reorder(runtime);
        self.focus_neutral_activation = self.navigator.current().and_then(|route| {
            if self.navigator.route_focus_preference(&route) != Some(false) {
                return None;
            }
            self.focus
                .current_owner(runtime)
                .filter(|owner| self.navigator.lifetime_of(*owner).is_some())
                .or_else(|| {
                    self.neutral_focus_returns
                        .get(&route.id)
                        .map(|saved| saved.owner)
                })
                .filter(|&owner| owner != route.id)
                .map(|owner| (self.navigator.revision(), owner))
        });
        self.capture_transition(runtime, None);
        for nested in self.live_nested() {
            nested.borrow_mut().begin_frame(runtime, now);
        }
    }

    /// Reconciles this outlet and every nested outlet after a frame,
    /// children first so the outer context wins focus ties
    /// deterministically. Dead nested handles prune here, keeping
    /// registrations bounded no matter how often hosts replace outlets.
    fn reconcile_tree(
        &mut self,
        runtime: &mut Runtime,
        deliveries: &mut Vec<FocusDelivery>,
        notices: &mut Vec<NavigationNotice>,
        #[cfg(debug_assertions)] disposed_routes: &mut Vec<Rc<incular_navigation::RouteAllocation>>,
    ) {
        for nested in self.live_nested() {
            nested.borrow_mut().reconcile_tree(
                runtime,
                deliveries,
                notices,
                #[cfg(debug_assertions)]
                disposed_routes,
            );
        }
        // A settled outlet only has to follow what changes without navigation:
        // where the focus can go, and whether Back has something to do.
        let is_settled = self.is_settled();
        #[cfg(debug_assertions)]
        if !is_settled {
            let active = self.navigator.route_allocation_claims();
            if !active.is_empty() || !self.route_allocation_claims.is_empty() {
                let animated = self.animated.borrow();
                let tags = self.tags.borrow();
                let live: HashSet<_> = active.iter().map(|(route, _)| *route).collect();
                self.route_allocation_claims.retain(|id, claim| {
                    if live.contains(id)
                        || animated.exiting.iter().any(|entry| entry.route.id == *id)
                        || tags
                            .get(id)
                            .is_some_and(|key| runtime.tree().element_with_key(key).is_some())
                    {
                        true
                    } else {
                        disposed_routes.push(claim.clone());
                        false
                    }
                });
                self.route_allocation_claims.extend(active);
            }
        }
        if is_settled {
            self.follow_focus(runtime, false);
        } else {
            self.reconcile_presented(runtime);
            self.note_settled();
        }
        if let Some(notice) = self.navigation_notice(runtime) {
            notices.push(notice);
        }
        if let Some(accessibility) = &*self.accessibility.borrow()
            && let Some(delivery) = accessibility.ready(
                &self.navigator,
                self.consumed.as_ref().and_then(|attempt| attempt.active),
                |route| {
                    self.animated
                        .borrow()
                        .exiting
                        .iter()
                        .any(|exit| exit.route.id == route)
                },
            )
            && !runtime.browser_text_input
        {
            deliveries.push(delivery);
        }
        self.nested
            .borrow_mut()
            .retain(|weak| weak.upgrade().is_some());
    }

    fn navigation_notice(&mut self, runtime: &Runtime) -> Option<NavigationNotice> {
        // A nested slot mounts a real outlet root without calling
        // RouteOutlet::attach. Its committed stack still has to bubble
        // availability to a NavigatorPopHandler above it.
        let scope = self
            .mount
            .get()
            .filter(|mount| runtime.tree().element_exists(*mount))
            .or_else(|| runtime.tree().element_with_key(&self.root_key))?;
        let snapshot = self.consumed.as_ref()?;
        if snapshot.revision != self.navigator.revision() {
            return None;
        }

        let can_handle_without_will_pop = self.navigator.can_pop()
            || self.navigator.current_page_blocks_pop()
            || snapshot.active.is_some_and(|route| {
                self.route_back_scopes
                    .borrow()
                    .get(&route)
                    .is_some_and(|scope| scope.has_blocking_pop_guard())
            });
        let has_will_pop = self.navigator.has_mounted_will_pop_callbacks();
        let can_handle_pop = can_handle_without_will_pop || has_will_pop;
        // Flutter publishes the initial root's capability, then the
        // change caused by the legacy callback registering in that frame.
        let initial_before_will_pop = has_will_pop
            && !can_handle_without_will_pop
            && !self.notified.as_ref().is_some_and(|notice| {
                notice.owner_runtime == runtime.id() && notice.mount == scope
            });
        if let Some(notified) = self.notified.as_mut()
            && notified.owner_runtime == runtime.id()
            && notified.mount == scope
            && notified.can_handle_pop == can_handle_pop
            && (notified.snapshot.revision == snapshot.revision
                || notified.snapshot.members == snapshot.members)
        {
            notified.snapshot.revision = snapshot.revision;
            return None;
        }
        let dispatcher = runtime
            .tree()
            .with_element_context(scope, NotificationDispatcher::of)?;
        let notify = dispatcher.has_listeners();
        self.notified = Some(NotifiedNavigator {
            owner_runtime: runtime.id(),
            mount: scope,
            snapshot: snapshot.clone(),
            can_handle_pop,
        });
        notify.then_some(NavigationNotice {
            dispatcher,
            can_handle_pop,
            initial_before_will_pop,
        })
    }

    /// Stable mount tag for a route, assigned once while the outlet lives.
    /// Tags are never reused, so a re-pushed route mounts fresh even under
    /// the same page key.
    fn tag_for(&self, route: RouteId) -> Key {
        if let Some(key) = self.tags.borrow().get(&route) {
            return key.clone();
        }
        let mut tags = self.tags.borrow_mut();
        if let Some(key) = tags.get(&route) {
            return key.clone();
        }
        let sequence = self.tag_sequence.get();
        self.tag_sequence.set(sequence.wrapping_add(1));
        let key = Key::String(format!("route-outlet-{}-{sequence}", self.namespace));
        tags.insert(route, key.clone());
        key
    }
}

/// The outlet's route animation bookkeeping.
#[derive(Default)]
struct RouteAnimations {
    /// Whether a frame has run: routes present on the first frame start
    /// complete rather than animating in.
    started: bool,
    /// Routes whose push animation has been started.
    seen: HashSet<RouteId>,
    /// Intermediate additions that wait for a specific top route's push.
    deferred_batch: HashMap<RouteId, RouteId>,
    /// The routes the previous frame presented.
    presented: Vec<Route>,
    /// Routes removed from the navigator but still presented.
    exiting: Vec<Exiting>,
}

/// Whether an overlay presentation has an entry with a barrier.
fn overlay_has_barrier(presentation: &RoutePresentation) -> bool {
    matches!(
        presentation,
        RoutePresentation::Overlay { entries }
            if entries.iter().any(|entry| entry.barrier.is_some())
    )
}

/// Lets the animation that a pages update gave a kept route go on where the
/// route's former one was. A new animation starts at the beginning, which
/// would hide the page.
fn continue_animation(
    former: &Route,
    animation: &RouteAnimation,
    controller: &AnimationController,
) {
    let former = former.transition.animation();
    if former.as_ref() == Some(controller) {
        return;
    }
    controller.set_value(former.as_ref().map_or(1.0, AnimationController::value));
    if let Some(former) = former.filter(AnimationController::is_animating) {
        animation.start_transition(former.is_forward_or_completed());
    }
}

/// Drops exiting routes whose transition has finished by `now`, the frame
/// time. A replacement's old page leaves once the new page has settled; a
/// popped page leaves once it is dismissed.
///
/// Flutter runs ticker callbacks before the build phase, so an animation that
/// finishes on a frame finalizes its route (`_handleStatusChanged` →
/// `finalizeRoute`) before that frame builds. The runtime ticks controllers
/// inside the frame, after the outlet composes, so status alone would lag a
/// frame: a run that finishes at `now` counts as finished here. Returns the
/// controllers of popped routes that left this way and still need their
/// final tick.
/// Starts a leaving route's exit animation. A route animation is armed to
/// reverse on the next tick; a bare transition controller is timed from
/// this frame, since its element ticks only while the controller runs.
fn reverse_exit(route: &Route, controller: &AnimationController, now: incular_core::time::Instant) {
    if let Some(animation) = route.transition.route_animation() {
        animation.start_transition(false);
    } else {
        controller.reverse(now);
    }
}

fn retain_unfinished_exits(
    state: &mut RouteAnimations,
    routes: &[Route],
    now: incular_core::time::Instant,
) -> Vec<AnimationController> {
    let mut settlements = HashMap::new();
    let mut settled = |id: RouteId| {
        *settlements.entry(id).or_insert_with(|| {
            routes
                .iter()
                .find(|route| route.id == id)
                .and_then(|route| route.transition.animation())
                .is_none_or(|animation| !animation.is_animating() || animation.is_done_at(now))
        })
    };
    let mut finished = Vec::new();
    state.exiting.retain(|leaving| match leaving.until {
        Some(replacement) => !settled(replacement),
        None => match leaving.route.transition.animation() {
            None => false,
            Some(animation) if animation.is_dismissed() => false,
            Some(animation) if animation.is_done_at(now) => {
                finished.push(animation);
                false
            }
            Some(_) => true,
        },
    });
    finished
}

/// Where the outlet presents a route that is still leaving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExitPlacement {
    /// Below every live route: a replaced only route, or a page popped from
    /// below every kept page.
    Bottom,
    /// Directly above this live route.
    Above(RouteId),
    /// Above every live route: a popped top route.
    Top,
}

/// A route removed from the navigator that the outlet still presents.
#[derive(Clone)]
struct Exiting {
    route: Route,
    placement: ExitPlacement,
    /// Lower pages in a bulk removal remain mounted but unpainted and inert.
    visible: bool,
    /// An explicit bulk removal can be chained to a subsequent bulk push.
    bulk: bool,
    /// For a replaced route, the replacement whose animation it waits for;
    /// a popped route waits for its own reverse animation.
    until: Option<RouteId>,
}
