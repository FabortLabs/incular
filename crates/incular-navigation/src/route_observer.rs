//! Flutter's `ModalRoute.of`, `RouteAware` and `RouteObserver`: widgets
//! inside a route find the route that presents them, and learn when routes
//! are pushed on top of it or popped off it.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fmt,
    rc::{Rc, Weak},
};

use incular_core::reactivity::DependencySource;
use incular_widgets::BuildContext;

use super::{
    NavigationEvent, Navigator, NavigatorObserver, Route, RouteId, RoutePresentation, RouteSettings,
};
use crate::navigator::{RoutePairChange, RoutePairObserver, WeakNavigator};
use crate::route_data::ObservedRouteSettings;

/// The result of asking a modal route whether a Back request should pop it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RoutePopDisposition {
    Pop,
    DoNotPop,
    Bubble,
}

#[derive(Clone, Copy)]
pub(crate) enum ModalAspect {
    All,
    Current,
    CanPop,
    Settings,
    First,
    Active,
    Opaque,
}

pub(super) struct ModalAspectValues<'a> {
    pub(super) current: bool,
    pub(super) can_pop: bool,
    pub(super) first: bool,
    pub(super) opaque: bool,
    pub(super) settings: &'a RouteSettings,
}

struct ObservedAspect<T> {
    value: T,
    source: DependencySource,
}

#[derive(Default)]
pub(crate) struct ModalAspects {
    pub(super) revision: u64,
    current: Option<ObservedAspect<bool>>,
    can_pop: Option<ObservedAspect<bool>>,
    settings: Option<ObservedAspect<ObservedRouteSettings>>,
    first: Option<ObservedAspect<bool>>,
    active: Option<ObservedAspect<bool>>,
    opaque: Option<ObservedAspect<bool>>,
}

impl ModalAspects {
    pub(super) fn read(&mut self, aspect: ModalAspect, values: ModalAspectValues<'_>) {
        fn track<T>(slot: &mut Option<ObservedAspect<T>>, value: impl FnOnce() -> T) {
            slot.get_or_insert_with(|| ObservedAspect {
                value: value(),
                source: DependencySource::default(),
            })
            .source
            .track();
        }
        if matches!(aspect, ModalAspect::Current | ModalAspect::All) {
            track(&mut self.current, || values.current);
        }
        if matches!(aspect, ModalAspect::CanPop | ModalAspect::All) {
            track(&mut self.can_pop, || values.can_pop);
        }
        if matches!(aspect, ModalAspect::Settings | ModalAspect::All) {
            track(&mut self.settings, || values.settings.observe());
        }
        if matches!(aspect, ModalAspect::First | ModalAspect::All) {
            track(&mut self.first, || values.first);
        }
        if matches!(aspect, ModalAspect::Active | ModalAspect::All) {
            track(&mut self.active, || true);
        }
        if matches!(aspect, ModalAspect::Opaque | ModalAspect::All) {
            track(&mut self.opaque, || values.opaque);
        }
    }

    pub(super) fn observes_current(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|aspect| aspect.source.subscriber_count() != 0)
    }

    pub(super) fn changes(
        &mut self,
        values: ModalAspectValues<'_>,
        out: &mut Vec<DependencySource>,
    ) {
        fn note<T: PartialEq + Clone>(
            slot: &mut Option<ObservedAspect<T>>,
            value: &T,
            out: &mut Vec<DependencySource>,
        ) {
            if let Some(slot) = slot
                && slot.value != *value
            {
                slot.value = value.clone();
                out.push(slot.source.clone());
            }
        }
        note(&mut self.current, &values.current, out);
        note(&mut self.can_pop, &values.can_pop, out);
        if let Some(slot) = self.settings.as_mut()
            && !slot.value.matches(values.settings)
        {
            slot.value = values.settings.observe();
            out.push(slot.source.clone());
        }
        note(&mut self.first, &values.first, out);
        note(&mut self.opaque, &values.opaque, out);
    }

    pub(super) fn retired(&self, out: &mut Vec<DependencySource>) {
        if let Some(active) = &self.active {
            out.push(active.source.clone());
        }
    }
}

/// The route presenting a widget, as Flutter's `ModalRoute.of` returns it.
///
/// Route outlets publish it around every route's content. The route value is
/// a snapshot of the route when it was mounted; the status queries read the
/// navigator, so they are always current.
#[derive(Clone)]
pub struct ModalRoute {
    route: Route,
    navigator: Navigator,
}

impl fmt::Debug for ModalRoute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModalRoute")
            .field("id", &self.route.id)
            .field("name", &self.route.name)
            .finish()
    }
}

impl ModalRoute {
    /// The scope value a route outlet publishes for `route`.
    #[must_use]
    pub fn new(mut route: Route, navigator: Navigator) -> Self {
        // Build/inherited-context caches may outlive a removed element.
        // The actual navigator route owns its opaque argument; a mounted
        // metadata projection can borrow it but must not extend that lifetime.
        route.settings.as_mounted_metadata();
        Self { route, navigator }
    }

    /// The enclosing modal route, tracking its public status aspects
    /// during a build. As with Flutter, the specific accessor methods
    /// below subscribe only to the property they expose.
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> Option<Self> {
        let route = Self::for_aspect(context, ModalAspect::All)?;
        route.observe_veto();
        Some(route)
    }

    /// Looks up a modal route without creating any status dependencies.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<Self> {
        context.find::<Self>()
    }

    fn for_aspect(context: &BuildContext<'_>, aspect: ModalAspect) -> Option<Self> {
        let route = Self::maybe_of(context)?;
        route.navigator.track_modal_aspect(route.id(), aspect);
        Some(route)
    }

    /// Flutter's `ModalRoute.settingsOf`.
    #[must_use]
    pub fn settings_of(context: &BuildContext<'_>) -> Option<RouteSettings> {
        Self::for_aspect(context, ModalAspect::Settings)
            .map(|route| route.route.settings.take_public_metadata())
    }

    /// Flutter's `ModalRoute.isCurrentOf`.
    #[must_use]
    pub fn is_current_of(context: &BuildContext<'_>) -> Option<bool> {
        Self::for_aspect(context, ModalAspect::Current).map(|route| route.is_current())
    }

    /// Flutter's `ModalRoute.canPopOf`.
    #[must_use]
    pub fn can_pop_of(context: &BuildContext<'_>) -> Option<bool> {
        Self::for_aspect(context, ModalAspect::CanPop).map(|route| route.can_pop())
    }

    /// Flutter's `ModalRoute.isFirstOf`.
    #[must_use]
    pub fn is_first_of(context: &BuildContext<'_>) -> Option<bool> {
        Self::for_aspect(context, ModalAspect::First).map(|route| route.is_first())
    }

    /// Flutter's `ModalRoute.isActiveOf`.
    #[must_use]
    pub fn is_active_of(context: &BuildContext<'_>) -> Option<bool> {
        Self::for_aspect(context, ModalAspect::Active).map(|route| route.is_active())
    }

    /// Flutter's `ModalRoute.opaqueOf`. The route presentation property
    /// does not change just because its transition is in progress.
    #[must_use]
    pub fn opaque_of(context: &BuildContext<'_>) -> Option<bool> {
        Self::for_aspect(context, ModalAspect::Opaque)
            .map(|route| route.route.presentation.is_opaque())
    }

    /// Flutter's `ModalRoute.popDispositionOf`. A veto masks changes to
    /// canPop until that veto is actually removed or allowed.
    #[must_use]
    pub fn pop_disposition_of(context: &BuildContext<'_>) -> Option<RoutePopDisposition> {
        let route = Self::maybe_of(context)?;
        if route.observe_veto() {
            return Some(RoutePopDisposition::DoNotPop);
        }
        route
            .navigator
            .track_modal_aspect(route.id(), ModalAspect::CanPop);
        Some(if route.can_pop() {
            RoutePopDisposition::Pop
        } else {
            RoutePopDisposition::Bubble
        })
    }

    fn observe_veto(&self) -> bool {
        self.navigator
            .mounted_pop_scope(self.route.id)
            .is_some_and(|scope| scope.observe_blocking_pop_guard())
    }

    #[must_use]
    pub fn id(&self) -> RouteId {
        self.route.id
    }

    #[must_use]
    pub fn route(&self) -> &Route {
        &self.route
    }

    #[must_use]
    pub fn settings(&self) -> &RouteSettings {
        &self.route.settings
    }

    #[must_use]
    pub fn navigator(&self) -> &Navigator {
        &self.navigator
    }

    /// Effective opacity of the route's viewport entry. This is the value
    /// the route outlet uses to hide older pages, distinct from the
    /// configured page opacity read by [Self::opaque_of].
    #[must_use]
    pub fn is_overlay_opaque(&self) -> bool {
        self.route.obscures_routes_below()
    }

    /// The most recent transition received from the route above this scope.
    #[must_use]
    pub fn received_transition(&self) -> Option<crate::DelegatedTransition> {
        self.route
            .transition
            .route_animation()?
            .received_transition()
    }

    /// The observable restoration scope ID of this mounted route.
    #[must_use]
    pub fn restoration_scope_id(&self) -> Option<crate::RouteRestorationId> {
        self.route.restoration_scope_id()
    }

    /// Flutter's `ModalRoute.requestFocus`: the resolved activation policy.
    #[must_use]
    pub fn request_focus(&self) -> bool {
        self.navigator.route_requests_focus(&self.route)
    }

    /// Flutter's `Route.isCurrent`: this route is the navigator's top route.
    #[must_use]
    pub fn is_current(&self) -> bool {
        self.navigator
            .current()
            .is_some_and(|current| current.id == self.route.id)
    }

    /// Flutter's `Route.isFirst`: this route is the navigator's bottom route.
    #[must_use]
    pub fn is_first(&self) -> bool {
        self.navigator
            .routes()
            .first()
            .is_some_and(|first| first.id == self.route.id)
    }

    /// Flutter's `Route.isActive`: this route is still on the navigator.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.navigator
            .routes()
            .iter()
            .any(|route| route.id == self.route.id)
    }

    /// Whether a local history entry can handle back without retiring
    /// this route.
    #[must_use]
    pub fn will_handle_pop_internally(&self) -> bool {
        self.navigator.will_handle_pop_internally(self.route.id)
    }

    pub fn add_local_history_entry(&self, entry: crate::LocalHistoryEntry) -> bool {
        self.navigator.add_local_history_entry(self.route.id, entry)
    }

    /// Flutter's `ModalRoute.popDisposition`: a mounted PopScope may veto
    /// without making Back bubble out of the navigator. Otherwise a sole
    /// route bubbles unless it can consume local history.
    #[must_use]
    pub fn pop_disposition(&self) -> RoutePopDisposition {
        if self
            .navigator
            .mounted_pop_scope(self.route.id)
            .is_some_and(|scope| scope.has_blocking_pop_guard())
        {
            RoutePopDisposition::DoNotPop
        } else if self.can_pop() {
            RoutePopDisposition::Pop
        } else {
            RoutePopDisposition::Bubble
        }
    }

    /// Flutter's `ModalRoute.canPop`: there is a preceding route or this
    /// route can consume the pop locally.
    #[must_use]
    pub fn can_pop(&self) -> bool {
        self.is_active() && (!self.is_first() || self.will_handle_pop_internally())
    }
}

/// Flutter's `RouteAware`: told about navigation relative to the route it
/// subscribed to with a [`RouteObserver`]. Every method defaults to doing
/// nothing.
pub trait RouteAware {
    /// The subscribed route was pushed, or the subscription was just made.
    fn did_push(&self) {}
    /// The subscribed route was popped.
    fn did_pop(&self) {}
    /// A route was pushed on top of the subscribed route.
    fn did_push_next(&self) {}
    /// The route on top of the subscribed route was popped, so it is shown.
    fn did_pop_next(&self) {}
}

type Callback = Option<Rc<dyn Fn()>>;

/// A [`RouteAware`] built from closures.
#[derive(Clone, Default)]
pub struct RouteAwareCallbacks {
    pub did_push: Callback,
    pub did_pop: Callback,
    pub did_push_next: Callback,
    pub did_pop_next: Callback,
}

impl fmt::Debug for RouteAwareCallbacks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RouteAwareCallbacks")
            .finish_non_exhaustive()
    }
}

impl RouteAwareCallbacks {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn on_push(mut self, callback: impl Fn() + 'static) -> Self {
        self.did_push = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_pop(mut self, callback: impl Fn() + 'static) -> Self {
        self.did_pop = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_push_next(mut self, callback: impl Fn() + 'static) -> Self {
        self.did_push_next = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_pop_next(mut self, callback: impl Fn() + 'static) -> Self {
        self.did_pop_next = Some(Rc::new(callback));
        self
    }
}

impl RouteAware for RouteAwareCallbacks {
    fn did_push(&self) {
        if let Some(callback) = &self.did_push {
            callback();
        }
    }

    fn did_pop(&self) {
        if let Some(callback) = &self.did_pop {
            callback();
        }
    }

    fn did_push_next(&self) {
        if let Some(callback) = &self.did_push_next {
            callback();
        }
    }

    fn did_pop_next(&self) {
        if let Some(callback) = &self.did_pop_next {
            callback();
        }
    }
}

#[derive(Default)]
struct ObserverInner {
    subscribers: RefCell<HashMap<RouteId, Vec<Weak<dyn RouteAware>>>>,
    navigators: RefCell<Vec<NavigatorObserver>>,
    page_navigator: RefCell<Option<(WeakNavigator, RoutePairObserver)>>,
    page_routes_only: bool,
}

impl ObserverInner {
    fn subscribers_of(&self, route: RouteId) -> Vec<Rc<dyn RouteAware>> {
        let mut subscribers = self.subscribers.borrow_mut();
        let Some(list) = subscribers.get_mut(&route) else {
            return Vec::new();
        };
        list.retain(|aware| aware.strong_count() != 0);
        let live = list.iter().filter_map(Weak::upgrade).collect::<Vec<_>>();
        if list.is_empty() {
            subscribers.remove(&route);
        }
        live
    }
}

#[derive(Clone, Copy)]
enum PendingTransition {
    Push(RouteId),
    Pop(RouteId),
}

/// Flutter's `RouteObserver`: tells subscribed [`RouteAware`]s about
/// navigation relative to their routes, for every navigator it is attached
/// to.
///
/// Subscriptions hold the subscriber weakly: dropping the last `Rc` of a
/// subscriber unsubscribes it, the counterpart of calling `unsubscribe` in
/// Flutter's `dispose`.
#[derive(Clone, Default)]
pub struct RouteObserver {
    inner: Rc<ObserverInner>,
}

impl fmt::Debug for RouteObserver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RouteObserver")
            .field("routes", &self.inner.subscribers.borrow().len())
            .finish()
    }
}

impl PartialEq for RouteObserver {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}

impl RouteObserver {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Observes only transitions between page routes, like Flutter's
    /// `RouteObserver<PageRoute>`. A popup or dialog covering a page does
    /// not trigger its page-aware callbacks. Like Flutter's observer, a
    /// page observer attaches to one live navigator at a time.
    #[must_use]
    pub fn for_pages() -> Self {
        Self {
            inner: Rc::new(ObserverInner {
                page_routes_only: true,
                ..ObserverInner::default()
            }),
        }
    }

    /// Observes `navigator` (Flutter's `Navigator.observers`) for as long as
    /// this observer lives.
    pub fn attach(&self, navigator: &Navigator) {
        let inner = Rc::downgrade(&self.inner);
        if self.inner.page_routes_only {
            let mut attachment = self.inner.page_navigator.borrow_mut();
            if let Some((owner, _)) = &*attachment {
                if owner.points_to(navigator) {
                    return;
                }
                // The route keys are local to one navigator's session.
                // Accept reattachment after that owner is gone, but never
                // make two unrelated routes with the same ID share listeners.
                assert!(
                    owner.upgrade().is_none(),
                    "a page route observer cannot attach to two live navigators"
                );
                self.inner.subscribers.borrow_mut().clear();
            }
            let token = navigator.observe_route_pairs(move |change, previous, current| {
                let Some(inner) = inner.upgrade() else { return };
                if !matches!(previous.presentation, RoutePresentation::Page { .. })
                    || !matches!(current.presentation, RoutePresentation::Page { .. })
                {
                    return;
                }
                match change {
                    RoutePairChange::Pushed => {
                        for aware in inner.subscribers_of(previous.id) {
                            aware.did_push_next();
                        }
                    }
                    RoutePairChange::Popped => {
                        for aware in inner.subscribers_of(current.id) {
                            aware.did_pop_next();
                        }
                        for aware in inner.subscribers_of(previous.id) {
                            aware.did_pop();
                        }
                    }
                }
            });
            *attachment = Some((navigator.downgrade(), token));
            return;
        }
        let pending = Cell::new(None::<PendingTransition>);
        let token = navigator.observe(move |event| {
            let Some(inner) = inner.upgrade() else {
                return;
            };
            match event {
                NavigationEvent::Pushed { route, .. } => {
                    pending.set(Some(PendingTransition::Push(route.id)));
                }
                NavigationEvent::Popped { route, .. } => {
                    pending.set(Some(PendingTransition::Pop(route.id)));
                    for aware in inner.subscribers_of(route.id) {
                        aware.did_pop();
                    }
                }
                NavigationEvent::Removed { .. } => {
                    // didRemove does not produce route-aware pop callbacks.
                    // During pushAndRemoveUntil, an earlier push is pending.
                }
                NavigationEvent::Replaced { .. } => pending.set(None),
                NavigationEvent::ActiveRouteChanged { previous, current } => {
                    match pending.take() {
                        // `didPush(route, previousRoute)`.
                        Some(PendingTransition::Push(pushed))
                            if current.as_ref().is_some_and(|route| route.id == pushed) =>
                        {
                            if let Some(previous) = previous {
                                for aware in inner.subscribers_of(previous.id) {
                                    aware.did_push_next();
                                }
                            }
                        }
                        // `didPop(route, previousRoute)`.
                        Some(PendingTransition::Pop(popped))
                            if previous.as_ref().is_some_and(|route| route.id == popped) =>
                        {
                            if let Some(current) = current {
                                for aware in inner.subscribers_of(current.id) {
                                    aware.did_pop_next();
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        });
        self.inner.navigators.borrow_mut().push(token);
    }

    /// Flutter's `RouteObserver.subscribe`: `aware` hears about navigation
    /// relative to `route`, and is told [`RouteAware::did_push`] at once.
    pub fn subscribe(&self, aware: &Rc<dyn RouteAware>, route: RouteId) {
        let added = {
            let mut subscribers = self.inner.subscribers.borrow_mut();
            let list = subscribers.entry(route).or_default();
            let present = list
                .iter()
                .any(|existing| std::ptr::addr_eq(existing.as_ptr(), Rc::as_ptr(aware)));
            if !present {
                list.push(Rc::downgrade(aware));
            }
            !present
        };
        if added {
            aware.did_push();
        }
    }

    /// Flutter's `RouteObserver.unsubscribe`: removes `aware` from every
    /// route.
    pub fn unsubscribe(&self, aware: &Rc<dyn RouteAware>) {
        let mut subscribers = self.inner.subscribers.borrow_mut();
        for list in subscribers.values_mut() {
            list.retain(|existing| !std::ptr::addr_eq(existing.as_ptr(), Rc::as_ptr(aware)));
        }
        subscribers.retain(|_, list| !list.is_empty());
    }

    /// Whether `route` has live subscribers (Flutter's `debugObservingRoute`).
    #[must_use]
    pub fn is_observing(&self, route: RouteId) -> bool {
        !self.inner.subscribers_of(route).is_empty()
    }
}
