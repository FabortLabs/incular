use incular_core::reactivity::DependencySource;
use incular_core::time::Instant;
use std::{
    any::{Any, TypeId},
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};

use incular_core::{ChangeNotifier, ChangeNotifierSubscription, Color};
use incular_widgets::internal::{OpacityController, RouteHeroes, TranslationController};
use incular_widgets::{
    AnimationController, BuildContext, Builder, Curve, CurvedAnimation, Curves, DoubleAnimation,
    FadeTransition, GlobalKey, ProxyAnimation, Simulation, SlideTransition, TraversalEdgeBehavior,
    Widget, always_complete, always_dismissed,
};
use typed_builder::TypedBuilder;

use super::{
    PageKey, RouteBarrierBuilder, RouteId, RouteRestorationId, RouteScopeKey, RouteSettings,
};
use crate::{
    RouteLifecycle, pop_error::RouteResultType, route_lifecycle::RouteLifecycleBinding,
    route_secondary::RouteSecondary,
};

type PageResultCallback = Rc<dyn Fn(bool, Option<&dyn Any>)>;

#[derive(Clone, Default)]
pub(crate) struct PagePopPolicy {
    can_pop: Option<Rc<dyn Fn() -> bool>>,
    observer: Option<(RouteResultType, PageResultCallback)>,
}

impl PagePopPolicy {
    pub(crate) fn permits(&self) -> bool {
        self.can_pop.as_ref().is_none_or(|guard| guard())
    }

    pub(crate) fn result_type(&self) -> Option<TypeId> {
        self.result_type_info().map(|kind| kind.id)
    }

    pub(crate) fn result_type_info(&self) -> Option<RouteResultType> {
        self.observer.as_ref().map(|(kind, _)| *kind)
    }

    pub(crate) fn report(&self, did_pop: bool, result: Option<&dyn Any>) {
        if let Some((kind, callback)) = &self.observer
            && result.is_none_or(|value| value.type_id() == kind.id)
        {
            callback(did_pop, result);
        }
    }
}

/// A reusable description of a navigable screen.
///
/// Unlike [`Route`], a page has no runtime identity, allowing the same page
/// description to be placed in multiple navigators. The optional key is the
/// page's stable reconciliation identity: keyed pages retain their mounted
/// route across [`set_pages`](super::Navigator::set_pages) builds, while
/// unkeyed declarative pages can retain a route along matching list edges.
/// Presentation and transition ride along declaratively: pushing or
/// reconciling a keyed page with a popup or modal presentation mounts it
/// that way, and same-key updates apply the latest configuration to the
/// retained route (see `set_pages` for the lifetime rule).
#[derive(Clone, TypedBuilder)]
#[builder(builder_type(name = PageDescriptorBuilder))]
pub struct Page {
    #[builder(setter(into))]
    pub name: String,
    #[builder(setter(into))]
    pub child: Widget,
    #[builder(default, setter(strip_option))]
    pub key: Option<PageKey>,
    /// Identifies this page's bucket and the restorable routes anchored to it.
    #[builder(default, setter(strip_option))]
    pub restoration_id: Option<RouteScopeKey>,
    /// How the route presents: pages, popups, and modals are all
    /// expressible here, so transparent and veiled routes need no
    /// imperative construction.
    #[builder(default)]
    pub presentation: RoutePresentation,
    /// Transition wrapping the presented child.
    #[builder(default = RouteTransition::None)]
    pub transition: RouteTransition,
    /// Overrides the activation focus policy for this page.
    #[builder(default, setter(strip_option))]
    pub request_focus: Option<bool>,
    /// Overrides what arrow-key traversal does at the route's focus boundary.
    #[builder(default, setter(strip_option))]
    pub directional_traversal_edge_behavior: Option<TraversalEdgeBehavior>,
    #[builder(default, setter(skip))]
    pub(crate) pop_policy: PagePopPolicy,
    /// Hears of the end of the route that first shows the page.
    #[builder(default, setter(skip))]
    pub(crate) ending: Option<Rc<dyn PageEnding>>,
}

/// Who a page belongs to. However its route ends, both are called once, in
/// this order.
pub(crate) trait PageEnding {
    /// The route is gone from the stack, and nobody knows yet.
    fn left(&self);
    /// The pop scopes in the page know. A pop may have a value, of any type.
    fn finish(&self, value: Option<Box<dyn Any>>);
}

/// Rust-native route presentation composition.
///
/// These variants replace Flutter's `Route`/`ModalRoute`/`PopupRoute` class
/// hierarchy. Core owns the mechanics and Material can supply appearance.
#[derive(Clone)]
pub enum RoutePresentation {
    /// A normal page in the navigator's content area.
    Page {
        opaque: bool,
        maintain_state: bool,
        fullscreen_dialog: bool,
    },
    /// A non-fullscreen overlay presentation.
    Popup {
        barrier: Option<ModalBarrier>,
        maintain_state: bool,
    },
    /// A modal presentation that isolates background input.
    ///
    /// Focus containment was removed: the `focus_trap` flag promised modal
    /// focus trapping that no traversal or dispatch path implemented. Modal routes still block background input
    /// through the barrier; constraining traversal to the modal subtree is
    /// future work with no accepted no-op standing in for it.
    Modal { barrier: ModalBarrier },
    /// A route backed by one or more existing overlay entries.
    Overlay { entries: Vec<OverlayEntry> },
}

impl Default for RoutePresentation {
    fn default() -> Self {
        Self::Page {
            opaque: true,
            maintain_state: true,
            fullscreen_dialog: false,
        }
    }
}

impl RoutePresentation {
    #[must_use]
    pub const fn page() -> Self {
        Self::Page {
            opaque: true,
            maintain_state: true,
            fullscreen_dialog: false,
        }
    }

    #[must_use]
    pub fn popup(barrier: Option<ModalBarrier>) -> Self {
        Self::Popup {
            barrier,
            maintain_state: true,
        }
    }

    #[must_use]
    pub fn modal(barrier: ModalBarrier) -> Self {
        Self::Modal { barrier }
    }

    #[must_use]
    pub fn overlay(entries: impl IntoIterator<Item = OverlayEntry>) -> Self {
        Self::Overlay {
            entries: entries.into_iter().collect(),
        }
    }

    #[must_use]
    pub const fn is_opaque(&self) -> bool {
        matches!(self, Self::Page { opaque: true, .. })
    }

    /// Whether a covered route keeps its mounted content. Pages and popups
    /// follow their flag; modals always retain (a covered dialog keeps its
    /// state); overlay entries are portal-managed, so outlet retention does
    /// not apply to them.
    #[must_use]
    pub const fn maintains_state(&self) -> bool {
        match self {
            Self::Page { maintain_state, .. } | Self::Popup { maintain_state, .. } => {
                *maintain_state
            }
            Self::Modal { .. } => true,
            Self::Overlay { .. } => false,
        }
    }

    /// The veil for content below this route, if it declares one.
    #[must_use]
    pub fn barrier(&self) -> Option<&ModalBarrier> {
        match self {
            Self::Popup { barrier, .. } => barrier.as_ref(),
            Self::Modal { barrier } => Some(barrier),
            Self::Page { .. } | Self::Overlay { .. } => None,
        }
    }

    /// Whether this route's content is portal-managed overlay entries
    /// rather than outlet-mounted stack content.
    #[must_use]
    pub const fn is_overlay(&self) -> bool {
        matches!(self, Self::Overlay { .. })
    }

    #[must_use]
    pub const fn blocks_background_input(&self) -> bool {
        matches!(self, Self::Modal { .. })
    }
}

impl Page {
    #[must_use]
    pub fn new(name: impl Into<String>, child: impl Into<Widget>) -> Self {
        Self {
            name: name.into(),
            child: child.into(),
            key: None,
            restoration_id: None,
            presentation: RoutePresentation::default(),
            transition: RouteTransition::None,
            request_focus: None,
            directional_traversal_edge_behavior: None,
            pop_policy: PagePopPolicy::default(),
            ending: None,
        }
    }

    /// Whether a guarded pop may remove this page. Defaults to true.
    #[must_use]
    pub fn can_pop(mut self, can_pop: bool) -> Self {
        self.pop_policy.can_pop = (!can_pop).then(|| Rc::new(|| false) as Rc<dyn Fn() -> bool>);
        self
    }

    /// Reads the current permission when a guarded pop is attempted.
    #[must_use]
    pub fn can_pop_when(mut self, can_pop: impl Fn() -> bool + 'static) -> Self {
        self.pop_policy.can_pop = Some(Rc::new(can_pop));
        self
    }

    /// Receives both vetoed and committed declarative-page pops. The result
    /// is borrowed before it is returned to the caller or completed.
    #[must_use]
    pub fn on_pop_invoked_with_result<T: 'static>(
        mut self,
        callback: impl Fn(bool, Option<&T>) + 'static,
    ) -> Self {
        self.pop_policy.observer = Some((
            RouteResultType::of::<T>(),
            Rc::new(move |did_pop, value| {
                callback(did_pop, value.and_then(|value| value.downcast_ref::<T>()));
            }),
        ));
        self
    }

    /// Assigns the stable reconciliation identity for declarative builds.
    #[must_use]
    pub fn key(mut self, key: PageKey) -> Self {
        self.key = Some(key);
        self
    }

    /// Allows the declarative page and its attached routes to restore
    /// state. The ID must be stable and unique in this navigator.
    #[must_use]
    pub fn restoration_id(mut self, id: RouteScopeKey) -> Self {
        self.restoration_id = Some(id);
        self
    }

    /// Describes how the route presents. Same-key updates apply the latest
    /// presentation to the retained route; only key removal (or no key)
    /// ends the lifetime.
    #[must_use]
    pub fn presentation(mut self, presentation: RoutePresentation) -> Self {
        self.presentation = presentation;
        self
    }

    /// Whether activating this page should request its own focus.
    #[must_use]
    pub fn request_focus(mut self, request: bool) -> Self {
        self.request_focus = Some(request);
        self
    }

    /// Flutter's directional traversal edge behavior for this route.
    #[must_use]
    pub fn directional_traversal_edge_behavior(mut self, behavior: TraversalEdgeBehavior) -> Self {
        self.directional_traversal_edge_behavior = Some(behavior);
        self
    }

    /// Wraps the presented child in this transition. Same-key updates
    /// replace the transition on the retained route.
    #[must_use]
    pub fn transition(mut self, transition: RouteTransition) -> Self {
        self.transition = transition;
        self
    }
}

/// A declarative route: an application name and the widget it displays.
#[derive(Clone, TypedBuilder)]
pub struct Route {
    /// Session-local identity assigned when a navigator pushes this presentation.
    #[builder(default = RouteId(0), setter(skip))]
    pub id: RouteId,
    #[builder(setter(into))]
    pub name: String,
    #[builder(setter(into))]
    pub child: Widget,
    #[builder(default = RouteTransition::None)]
    pub transition: RouteTransition,
    /// Route metadata is initialized from `name` and can be changed through
    /// [`Route::settings`], which keeps the legacy name mirror synchronized.
    #[builder(default = RouteSettings::new((*name).clone()), setter(skip))]
    pub settings: RouteSettings,
    #[builder(default)]
    pub presentation: RoutePresentation,
    /// Explicit override for automatic focus when this route activates.
    #[builder(default, setter(strip_option))]
    pub request_focus: Option<bool>,
    /// Overrides what arrow-key traversal does at the route's focus boundary.
    #[builder(default, setter(strip_option))]
    pub directional_traversal_edge_behavior: Option<TraversalEdgeBehavior>,
    /// The route's heroes, shared by its clones.
    #[builder(default, setter(skip))]
    pub(crate) heroes: RouteHeroes,
    #[builder(default, setter(skip))]
    pub(crate) announcements: Option<crate::navigator::RouteAnnouncementCallback>,
    #[builder(default, setter(skip))]
    pub(crate) general_dialog: bool,
    #[builder(default = "Route", setter(skip))]
    pub(crate) diagnostic_kind: &'static str,
    #[builder(default, setter(skip))]
    pub(crate) transition_content_key: Option<GlobalKey>,
    #[builder(default, setter(skip))]
    pub(crate) barrier_curve: Option<Rc<Curve>>,
    #[builder(default, setter(skip))]
    pub(crate) barrier_builder: Option<RouteBarrierBuilder>,
    #[builder(default, setter(skip))]
    pub(crate) page_barrier: Option<ModalBarrier>,
    #[builder(default, setter(skip))]
    pub(crate) page_pop_policy: PagePopPolicy,
    #[builder(default, setter(skip))]
    pub(crate) restoration_id: Option<RouteRestorationId>,
    #[builder(default, setter(skip))]
    pub(crate) page_restoration_key: Option<RouteScopeKey>,
    #[builder(default, setter(skip))]
    pub(crate) lifecycle: Option<RouteLifecycleBinding>,
    #[builder(default, setter(skip))]
    pub(crate) transition_to: Option<RouteFilter>,
    #[builder(default, setter(skip))]
    pub(crate) transition_from: Option<RouteFilter>,
}

/// Which neighbors a route shares a transition with.
pub(crate) type RouteFilter = Rc<dyn Fn(&Route) -> bool>;

impl Route {
    #[must_use]
    pub fn new(name: impl Into<String>, child: impl Into<Widget>) -> Self {
        let name = name.into();
        Self {
            id: RouteId(0),
            settings: RouteSettings::new(name.clone()),
            name,
            child: child.into(),
            transition: RouteTransition::None,
            presentation: RoutePresentation::default(),
            request_focus: None,
            directional_traversal_edge_behavior: None,
            heroes: RouteHeroes::new(),
            announcements: None,
            general_dialog: false,
            diagnostic_kind: "Route",
            transition_content_key: None,
            barrier_curve: None,
            barrier_builder: None,
            page_barrier: None,
            page_pop_policy: PagePopPolicy::default(),
            restoration_id: None,
            page_restoration_key: None,
            lifecycle: None,
            transition_to: None,
            transition_from: None,
        }
    }
    pub(crate) fn assign_identity(&mut self, id: RouteId) {
        self.id = id;
        self.lifecycle = self
            .lifecycle
            .as_ref()
            .map(RouteLifecycleBinding::new_installation);
        self.transition_content_key = Some(GlobalKey::new());
    }

    /// Observes this route's own installation, navigation and disposal.
    /// Separate installations of the descriptor have independent lifetimes.
    #[must_use]
    pub fn on_lifecycle(mut self, observer: impl for<'a> Fn(RouteLifecycle<'a>) + 'static) -> Self {
        self.lifecycle = Some(RouteLifecycleBinding::new(observer));
        self
    }

    /// Gives the runtime's mounted presenter a visual lifetime separate
    /// from the committed navigator entry.
    #[doc(hidden)]
    #[must_use]
    pub fn observe_presented_widget(&self, content: Widget) -> Widget {
        if let Some(binding) = &self.lifecycle {
            binding.observe_widget(content)
        } else {
            content
        }
    }

    /// Returns the live restoration-ID observer for a registered route.
    ///
    /// Ordinary routes have no restoration observer. Registered routes
    /// expose their current eligibility through [`RouteRestorationId::get`].
    #[must_use]
    pub fn restoration_scope_id(&self) -> Option<RouteRestorationId> {
        self.restoration_id.clone()
    }

    /// Whether this route's presentation currently covers everything below
    /// it. Unlike a page's configured opacity, an opaque page is not
    /// occluding while its Flutter-style transition is in flight.
    #[must_use]
    pub fn obscures_routes_below(&self) -> bool {
        self.presentation.is_opaque() && self.transition.is_settled()
    }

    /// Observes changes to this route's predecessor or successor and a
    /// pop of its next route (`didChangePrevious`, `didChangeNext` and
    /// `didPopNext`). Watching an initial edge reports `None`.
    #[must_use]
    pub fn on_announcement(
        mut self,
        callback: impl Fn(crate::RouteAnnouncement) + 'static,
    ) -> Self {
        self.announcements = Some(Rc::new(callback));
        self
    }

    /// Replaces the route metadata and keeps the legacy `name` field in sync.
    #[must_use]
    pub fn settings(mut self, settings: RouteSettings) -> Self {
        self.name = settings.name().to_owned();
        self.settings = settings;
        self
    }

    #[must_use]
    pub fn presentation(mut self, presentation: RoutePresentation) -> Self {
        self.presentation = presentation;
        self
    }

    /// Overrides automatic focus at activation. Ordinary pages request
    /// focus by default; an unspecified native popup remains focus-neutral.
    #[must_use]
    pub fn request_focus(mut self, request: bool) -> Self {
        self.request_focus = Some(request);
        self
    }

    /// Flutter's directional traversal edge behavior for this route.
    #[must_use]
    pub fn directional_traversal_edge_behavior(mut self, behavior: TraversalEdgeBehavior) -> Self {
        self.directional_traversal_edge_behavior = Some(behavior);
        self
    }

    /// Chooses the routes this one moves for when they open above it
    /// (Flutter's `TransitionRoute.canTransitionTo`). For any other route
    /// its secondary animation stays dismissed. By default a page moves only
    /// for another page, so it stands still behind a dialog; other routes
    /// move for all.
    #[must_use]
    pub fn can_transition_to(mut self, accepts: impl Fn(&Route) -> bool + 'static) -> Self {
        self.transition_to = Some(Rc::new(accepts));
        self
    }

    /// Chooses the routes that move when this one opens above them
    /// (Flutter's `TransitionRoute.canTransitionFrom`). The default is that
    /// of [`Self::can_transition_to`].
    #[must_use]
    pub fn can_transition_from(mut self, accepts: impl Fn(&Route) -> bool + 'static) -> Self {
        self.transition_from = Some(Rc::new(accepts));
        self
    }

    fn accepts(&self, filter: Option<&RouteFilter>, neighbor: &Route) -> bool {
        match filter {
            Some(accepts) => accepts(neighbor),
            None => !self.is_page() || neighbor.is_page(),
        }
    }

    const fn is_page(&self) -> bool {
        matches!(self.presentation, RoutePresentation::Page { .. })
    }

    /// Whether this route uses the transition `next` provides for it.
    #[doc(hidden)]
    #[must_use]
    pub fn accepts_transition_to(&self, next: &Route) -> bool {
        self.accepts(self.transition_to.as_ref(), next)
    }

    /// Whether this route's secondary animation follows `next`.
    #[doc(hidden)]
    #[must_use]
    pub fn moves_for(&self, next: &Route) -> bool {
        self.accepts_transition_to(next) && next.accepts(next.transition_from.as_ref(), self)
    }

    /// Resolved automatic focus policy of this presentation.
    #[must_use]
    pub fn requests_focus(&self) -> bool {
        self.request_focus.unwrap_or(
            self.general_dialog || matches!(self.presentation, RoutePresentation::Page { .. }),
        )
    }

    /// The veil this route actually presents, including PageRouteBuilder's
    /// modal barrier on a page. A transparent color has no ink but retains
    /// the barrier's input and lifecycle behavior.
    #[must_use]
    pub fn modal_barrier(&self) -> Option<&ModalBarrier> {
        match &self.presentation {
            RoutePresentation::Page { .. } => self.page_barrier.as_ref(),
            other => other.barrier(),
        }
    }

    /// Sets the curve for the animated barrier of a popup or modal route.
    /// Changes the barrier's fade, not the dialog content's animation.
    #[must_use]
    pub fn barrier_curve(mut self, curve: Curve) -> Self {
        self.barrier_curve = Some(Rc::new(curve));
        self
    }

    /// Flutter's `ModalRoute.barrierCurve` defaults to ease.
    #[must_use]
    pub fn modal_barrier_curve(&self) -> Curve {
        self.barrier_curve
            .as_deref()
            .cloned()
            .unwrap_or(Curves::EASE)
    }

    #[doc(hidden)]
    #[must_use]
    pub fn modal_barrier_builder(&self) -> Option<&RouteBarrierBuilder> {
        self.barrier_builder.as_ref()
    }

    #[must_use]
    pub fn popup(self, barrier: Option<ModalBarrier>) -> Self {
        self.presentation(RoutePresentation::popup(barrier))
    }

    #[must_use]
    pub fn modal(self, barrier: ModalBarrier) -> Self {
        self.presentation(RoutePresentation::modal(barrier))
    }

    #[must_use]
    pub fn dialog(self) -> Self {
        self.modal(ModalBarrier::default())
    }

    #[must_use]
    pub fn overlay(self, entries: impl IntoIterator<Item = OverlayEntry>) -> Self {
        self.presentation(RoutePresentation::overlay(entries))
    }
    #[must_use]
    pub fn transition(mut self, transition: RouteTransition) -> Self {
        self.transition = transition;
        self
    }
    /// Returns the retained presentation with its transition layer applied.
    /// With a hero controller on the navigator, the child is the route's
    /// hero subtree, inside the transition, so hero locations are in the
    /// route's own coordinates.
    #[must_use]
    pub fn presented_child(&self) -> Widget {
        self.present(self.child.clone())
    }

    /// Presents `content` as this route presents its own child: inside the
    /// route's hero subtree and transition layer. Outlets use it for content
    /// composed from the route's presentation, such as an overlay route's
    /// entries.
    #[must_use]
    pub fn present(&self, content: Widget) -> Widget {
        self.present_with_nested_heroes(content, None)
    }

    /// Presents an attached nested route with its eligibility for Hero
    /// selection in the enclosing Navigator.
    #[doc(hidden)]
    #[must_use]
    pub fn present_with_nested_heroes(
        &self,
        content: Widget,
        ancestor_eligibility: Option<bool>,
    ) -> Widget {
        let content = self.heroes.scope_nested(content, ancestor_eligibility);
        if let (Some(animation), Some(key)) = (
            self.transition.route_animation(),
            self.transition_content_key,
        ) {
            // A delegate can introduce an ancestor without replacing the
            // route's retained subtree or overriding a caller's child key.
            let stable = Widget::from(Builder::new(move |_| content.clone())).with_key(key);
            animation.apply(stable, self.heroes.preparing_flight())
        } else {
            self.transition.apply(content)
        }
    }

    /// The route's heroes.
    #[must_use]
    pub fn heroes(&self) -> &RouteHeroes {
        &self.heroes
    }
}

/// Ergonomic builder for a page route with a custom transition.
#[derive(Clone, TypedBuilder)]
#[builder(builder_type(name = PageRouteDescriptorBuilder))]
pub struct PageRouteBuilder {
    #[builder(setter(into))]
    name: String,
    #[builder(setter(into))]
    child: Widget,
    /// An explicit transition replaces the default route animation.
    #[builder(default, setter(strip_option))]
    transition: Option<RouteTransition>,
    #[builder(default)]
    presentation: RoutePresentation,
    #[builder(default, setter(strip_option))]
    request_focus: Option<bool>,
    #[builder(default, setter(strip_option))]
    directional_traversal_edge_behavior: Option<TraversalEdgeBehavior>,
    #[builder(default = RouteSettings::new((*name).clone()), setter(skip))]
    settings: RouteSettings,
    #[builder(default = DEFAULT_PAGE_TRANSITION_DURATION, setter(skip))]
    transition_duration: Duration,
    #[builder(default = DEFAULT_PAGE_TRANSITION_DURATION, setter(skip))]
    reverse_transition_duration: Duration,
    #[builder(default, setter(skip))]
    primary_curve: Option<Curve>,
    #[builder(default, setter(skip))]
    simulation: Option<RouteSimulationBuilder>,
    #[builder(default, setter(skip))]
    delegated_transition: Option<DelegatedTransition>,
    #[builder(default = true, setter(skip))]
    allow_snapshotting: bool,
    #[builder(default, setter(skip))]
    transitions_builder: Option<PageTransitionBuilder>,
    #[builder(default = default_page_route_barrier(), setter(skip))]
    barrier: ModalBarrier,
}

/// Flutter `PageRouteBuilder.transitionDuration` and
/// `reverseTransitionDuration` default (`widgets/pages.dart:96-97`).
const DEFAULT_PAGE_TRANSITION_DURATION: Duration = Duration::from_millis(300);

fn default_page_route_barrier() -> ModalBarrier {
    ModalBarrier {
        color: Color::TRANSPARENT,
        dismissible: false,
        label: None,
    }
}

impl PageRouteBuilder {
    #[must_use]
    pub fn new(name: impl Into<String>, child: impl Into<Widget>) -> Self {
        let name = name.into();
        Self {
            settings: RouteSettings::new(name.clone()),
            name,
            child: child.into(),
            transition: None,
            presentation: RoutePresentation::default(),
            request_focus: None,
            directional_traversal_edge_behavior: None,
            transition_duration: DEFAULT_PAGE_TRANSITION_DURATION,
            reverse_transition_duration: DEFAULT_PAGE_TRANSITION_DURATION,
            primary_curve: None,
            simulation: None,
            delegated_transition: None,
            allow_snapshotting: true,
            transitions_builder: None,
            barrier: default_page_route_barrier(),
        }
    }

    /// Flutter `PageRouteBuilder.transitionDuration`: the forward route
    /// animation's duration, used by the default route animation.
    #[must_use]
    pub fn transition_duration(mut self, duration: Duration) -> Self {
        self.transition_duration = duration;
        self
    }

    /// Flutter `PageRouteBuilder.reverseTransitionDuration`: the duration of
    /// the route's reverse animation when popped. The popped route stays
    /// mounted until it completes.
    #[must_use]
    pub fn reverse_transition_duration(mut self, duration: Duration) -> Self {
        self.reverse_transition_duration = duration;
        self
    }

    /// Curves the public primary animation, as a Flutter transition route
    /// can do in `createAnimation`, without changing its controller clock.
    #[must_use]
    pub fn primary_animation_curve(mut self, curve: Curve) -> Self {
        self.primary_curve = Some(curve);
        self
    }

    /// Optionally drives each push or pop with its own simulation.
    ///
    /// The callback receives the current uncurved controller value and
    /// whether the route is entering. A returned simulation determines
    /// both the sampled values and the finish time; `None` uses the
    /// configured forward or reverse duration.
    #[must_use]
    pub fn simulation_builder(
        mut self,
        builder: impl Fn(f64, bool) -> Option<Rc<dyn Simulation>> + 'static,
    ) -> Self {
        self.simulation = Some(Rc::new(builder));
        self
    }

    /// Supplies a transition for the previous route as this page enters
    /// and leaves. Passing the same delegate to adjacent routes avoids
    /// wrapping the earlier route in its own transition again.
    #[must_use]
    pub fn delegated_transition(mut self, delegate: DelegatedTransition) -> Self {
        self.delegated_transition = Some(delegate);
        self
    }

    /// Snapshot preference passed to transition delegates. Native routes
    /// continue to use live retained content unless a delegate takes a snapshot.
    #[must_use]
    pub fn allow_snapshotting(mut self, allow: bool) -> Self {
        self.allow_snapshotting = allow;
        self
    }

    /// Flutter `PageRouteBuilder.transitionsBuilder`, used by the default
    /// route animation. An explicit [`Self::transition`] takes precedence.
    #[must_use]
    pub fn transitions_builder(
        mut self,
        builder: impl Fn(&DoubleAnimation, &DoubleAnimation, Widget) -> Widget + 'static,
    ) -> Self {
        self.transitions_builder = Some(Rc::new(builder));
        self
    }

    #[must_use]
    pub fn settings(mut self, settings: RouteSettings) -> Self {
        self.name = settings.name().to_owned();
        self.settings = settings;
        self
    }

    #[must_use]
    pub fn presentation(mut self, presentation: RoutePresentation) -> Self {
        self.presentation = presentation;
        self
    }

    #[must_use]
    pub fn transition(mut self, transition: RouteTransition) -> Self {
        self.transition = Some(transition);
        self
    }

    /// Flutter `PageRouteBuilder.requestFocus` for this route.
    #[must_use]
    pub fn request_focus(mut self, request: bool) -> Self {
        self.request_focus = Some(request);
        self
    }

    /// Flutter's directional traversal edge behavior for this route.
    #[must_use]
    pub fn directional_traversal_edge_behavior(mut self, behavior: TraversalEdgeBehavior) -> Self {
        self.directional_traversal_edge_behavior = Some(behavior);
        self
    }

    /// Flutter `PageRouteBuilder.opaque` (default true): the route hides
    /// the routes below it. Applies to page presentations.
    #[must_use]
    pub fn opaque(mut self, value: bool) -> Self {
        if let RoutePresentation::Page { opaque, .. } = &mut self.presentation {
            *opaque = value;
        }
        self
    }

    /// Flutter PageRouteBuilder.barrierColor. None is a transparent
    /// barrier, not a switch that makes input fall through to lower routes.
    #[must_use]
    pub fn barrier_color(mut self, color: impl Into<Option<Color>>) -> Self {
        self.barrier.color = color.into().unwrap_or(Color::TRANSPARENT);
        self
    }

    /// Flutter PageRouteBuilder.barrierDismissible (default false).
    #[must_use]
    pub fn barrier_dismissible(mut self, dismissible: bool) -> Self {
        self.barrier.dismissible = dismissible;
        self
    }

    /// Accessibility label used by a dismissible page barrier.
    #[must_use]
    pub fn barrier_label(mut self, label: impl Into<String>) -> Self {
        self.barrier.label = Some(label.into());
        self
    }

    /// Flutter `PageRouteBuilder.maintainState` (default true): a covered
    /// route keeps its state. Applies to page and popup presentations.
    #[must_use]
    pub fn maintain_state(mut self, value: bool) -> Self {
        if let RoutePresentation::Page { maintain_state, .. }
        | RoutePresentation::Popup { maintain_state, .. } = &mut self.presentation
        {
            *maintain_state = value;
        }
        self
    }

    /// Flutter `PageRoute.fullscreenDialog` (default false). Applies to page
    /// presentations.
    #[must_use]
    pub fn fullscreen_dialog(mut self, value: bool) -> Self {
        if let RoutePresentation::Page {
            fullscreen_dialog, ..
        } = &mut self.presentation
        {
            *fullscreen_dialog = value;
        }
        self
    }

    /// Builds the route. Without an explicit transition the route owns a
    /// [`RouteAnimation`] with this builder's durations, so it animates in
    /// and out as Flutter's page routes do, and a popped route stays mounted
    /// until its reverse animation completes.
    #[must_use]
    pub fn build(self) -> Route {
        let transition = match self.transition {
            Some(transition) => transition,
            None => {
                let builder = self.transitions_builder;
                let mut animation = RouteAnimation::new_configured(
                    self.transition_duration,
                    self.reverse_transition_duration,
                    self.primary_curve,
                    self.simulation,
                    move |animation, secondary, child| match &builder {
                        Some(builder) => builder(animation, secondary, child),
                        None => child,
                    },
                );
                animation.delegated_transition = self.delegated_transition;
                animation.allow_snapshotting = self.allow_snapshotting;
                RouteTransition::Animated(animation)
            }
        };
        let mut route = Route::new(self.name, self.child)
            .settings(self.settings)
            .transition(transition)
            .presentation(self.presentation);
        route.diagnostic_kind = "PageRouteBuilder";
        route.page_barrier = Some(self.barrier);
        route.request_focus = self.request_focus;
        route.directional_traversal_edge_behavior = self.directional_traversal_edge_behavior;
        route
    }
}
impl From<Page> for Route {
    fn from(page: Page) -> Self {
        let mut route = Self::new(page.name, page.child)
            .presentation(page.presentation)
            .transition(page.transition);
        route.request_focus = page.request_focus;
        route.directional_traversal_edge_behavior = page.directional_traversal_edge_behavior;
        route.page_pop_policy = page.pop_policy;
        route
    }
}

/// Flutter `PageTransitionsBuilder.buildTransitions`: wraps a route's child
/// given its animation and its secondary animation (the animation of the
/// route pushed above it).
pub type PageTransitionBuilder = Rc<dyn Fn(&DoubleAnimation, &DoubleAnimation, Widget) -> Widget>;

type RouteSimulationBuilder = Rc<dyn Fn(f64, bool) -> Option<Rc<dyn Simulation>>>;

type DelegatedTransitionCallback = dyn for<'a> Fn(
    &BuildContext<'a>,
    &DoubleAnimation,
    &DoubleAnimation,
    bool,
    Widget,
) -> Option<Widget>;

/// A transition a route supplies to its immediate predecessor. Clones
/// identify the same transition and can be reused across adjacent routes.
#[derive(Clone)]
pub struct DelegatedTransition(Rc<DelegatedTransitionCallback>);

#[derive(Default)]
struct ReceivedTransition {
    delegate: Option<DelegatedTransition>,
    last_neighbor_popped: bool,
}

impl DelegatedTransition {
    /// The callback receives the previous route's mounted context, primary
    /// and secondary animations, snapshot preference, and its regular
    /// transition with the secondary input temporarily suppressed.
    pub fn new(
        build: impl for<'a> Fn(
            &BuildContext<'a>,
            &DoubleAnimation,
            &DoubleAnimation,
            bool,
            Widget,
        ) -> Option<Widget>
        + 'static,
    ) -> Self {
        Self(Rc::new(build))
    }
}

impl PartialEq for DelegatedTransition {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Flutter `TransitionRoute`'s animations. The outlet drives them: the
/// animation runs forward when the route is pushed (an initial route starts
/// complete), backward when it is popped, while the route stays presented
/// until it is dismissed; the secondary animation follows the route above.
/// A page only hides the routes below once its animation completes.
#[derive(Clone)]
pub struct RouteAnimation {
    controller: AnimationController,
    primary: DoubleAnimation,
    secondary: RouteSecondary,
    simulation: Option<RouteSimulationBuilder>,
    builder: PageTransitionBuilder,
    delegated_transition: Option<DelegatedTransition>,
    received_transition: Rc<RefCell<ReceivedTransition>>,
    allow_snapshotting: bool,
}

impl RouteAnimation {
    /// Whether this transition prefers snapshots to live route content.
    /// This is the configured policy, not a guarantee that a snapshot
    /// exists for the current frame.
    #[must_use]
    pub const fn allows_snapshotting(&self) -> bool {
        self.allow_snapshotting
    }

    /// A route animation over `duration` (and `reverse_duration` when
    /// popped) whose transition `builder` wraps the route's child.
    #[must_use]
    pub fn new(
        duration: Duration,
        reverse_duration: Duration,
        builder: impl Fn(&DoubleAnimation, &DoubleAnimation, Widget) -> Widget + 'static,
    ) -> Self {
        Self::new_configured(duration, reverse_duration, None, None, builder)
    }

    fn new_configured(
        duration: Duration,
        reverse_duration: Duration,
        curve: Option<Curve>,
        simulation: Option<RouteSimulationBuilder>,
        builder: impl Fn(&DoubleAnimation, &DoubleAnimation, Widget) -> Widget + 'static,
    ) -> Self {
        let controller = AnimationController::new(duration)
            .with_reverse_duration(reverse_duration)
            .with_external_ticker_policy();
        let base = DoubleAnimation::from(controller.clone());
        let primary = match curve {
            Some(curve) => DoubleAnimation::from(CurvedAnimation::new(base, curve)),
            None => base,
        };
        Self {
            controller,
            primary,
            secondary: RouteSecondary::new(),
            simulation,
            builder: Rc::new(builder),
            delegated_transition: None,
            received_transition: Rc::new(RefCell::default()),
            allow_snapshotting: true,
        }
    }

    #[doc(hidden)]
    pub fn start_transition(&self, forward: bool) {
        if let Some(simulation) = self
            .simulation
            .as_ref()
            .and_then(|create| create(self.controller.value_f64(), forward))
        {
            self.controller.animate_with_shared(simulation, forward);
        } else if forward {
            self.controller.forward_on_next_tick();
        } else {
            self.controller.reverse_on_next_tick();
        }
    }

    /// The underlying timing controller, independent of the route's
    /// optional curve on the exposed animation.
    #[must_use]
    pub fn animation(&self) -> AnimationController {
        self.controller.clone()
    }

    /// Flutter `TransitionRoute.animation`, including the route-level curve.
    #[must_use]
    pub fn primary_animation(&self) -> DoubleAnimation {
        self.primary.clone()
    }

    /// Flutter `TransitionRoute.secondaryAnimation`.
    #[must_use]
    pub fn secondary_animation(&self) -> ProxyAnimation {
        self.secondary.proxy()
    }

    #[doc(hidden)]
    pub fn update_secondary_animation(&self, target: Option<(DoubleAnimation, bool)>) {
        self.secondary.update(target);
    }

    /// The transition this route advertises to a compatible predecessor.
    #[must_use]
    pub fn delegated_transition(&self) -> Option<DelegatedTransition> {
        self.delegated_transition.clone()
    }

    /// The most recent delegate. After a pop Flutter keeps the callback
    /// but stops using it as soon as the secondary animation is dismissed.
    #[must_use]
    pub fn received_transition(&self) -> Option<DelegatedTransition> {
        self.received_transition.borrow().delegate.clone()
    }

    #[doc(hidden)]
    pub fn update_received_transition(
        &self,
        neighbor: Option<(Option<DelegatedTransition>, bool)>,
    ) {
        let retired = {
            let mut received = self.received_transition.borrow_mut();
            let delegate = match neighbor {
                Some((next, exiting)) => {
                    received.last_neighbor_popped = exiting;
                    if next == self.delegated_transition {
                        None
                    } else {
                        next
                    }
                }
                None if received.last_neighbor_popped => return,
                None => None,
            };
            if received.delegate == delegate {
                None
            } else {
                std::mem::replace(&mut received.delegate, delegate)
            }
        };
        drop(retired);
    }

    fn apply(&self, child: Widget, prepare_hero: bool) -> Widget {
        if prepare_hero {
            return (self.builder)(&always_complete(), &always_dismissed(), child);
        }
        let secondary = DoubleAnimation::from(self.secondary.proxy());
        let Some(delegate) = self
            .received_transition()
            .filter(|_| !secondary.is_dismissed())
        else {
            return (self.builder)(&self.primary, &secondary, child);
        };
        let primary = self.primary.clone();
        let builder = self.builder.clone();
        let allow_snapshotting = self.allow_snapshotting;
        Builder::new(move |context| {
            let fallback = builder(&primary, &always_dismissed(), child.clone());
            (delegate.0)(
                context,
                &primary,
                &secondary,
                allow_snapshotting,
                fallback.clone(),
            )
            .unwrap_or(fallback)
        })
        .into()
    }
}

/// Route-level presentation transitions backed by retained controller layers.
#[derive(Clone)]
pub enum RouteTransition {
    None,
    Fade(OpacityController),
    Slide(TranslationController),
    FadeSlide {
        opacity: OpacityController,
        translation: TranslationController,
    },
    /// A transition driven by the route's own animations, as Flutter's
    /// page routes are.
    Animated(RouteAnimation),
}
impl RouteTransition {
    /// Creates a neutral compositor fade-in without exposing the retained
    /// opacity controller. The route owns the animation and the runtime ticks
    /// it along with the rest of the retained tree.
    #[must_use]
    pub fn fade_in(duration: Duration, now: Instant) -> Self {
        let opacity = OpacityController::new();
        opacity.set_opacity(0.);
        opacity.animate_to(1., duration, now);
        Self::Fade(opacity)
    }

    /// Whether the transition permits an opaque page to cover lower
    /// routes. An animated page must complete, and compositor fades must
    /// be idle at full opacity. Compositor-only translation has no fade.
    #[must_use]
    pub fn is_settled(&self) -> bool {
        match self {
            Self::None | Self::Slide(_) => true,
            Self::Fade(opacity) | Self::FadeSlide { opacity, .. } => {
                !opacity.animation().is_animating() && opacity.opacity() >= 1.
            }
            Self::Animated(route) => route.animation().is_completed(),
        }
    }

    /// Flutter's `TransitionRoute.animation`: the animation of the
    /// transition's controller, or `None` without a transition, which
    /// Flutter's routes model as an animation already completed.
    #[must_use]
    pub fn animation(&self) -> Option<AnimationController> {
        match self {
            Self::None => None,
            Self::Fade(opacity) | Self::FadeSlide { opacity, .. } => Some(opacity.animation()),
            Self::Slide(translation) => Some(translation.animation()),
            Self::Animated(route) => Some(route.animation()),
        }
    }

    #[must_use]
    pub fn apply(&self, child: Widget) -> Widget {
        match self {
            Self::None => child,
            Self::Fade(controller) => FadeTransition::new(controller.clone(), child).into(),
            Self::Slide(controller) => SlideTransition::new(controller.clone(), child).into(),
            Self::FadeSlide {
                opacity,
                translation,
            } => FadeTransition::new(
                opacity.clone(),
                SlideTransition::new(translation.clone(), child),
            )
            .into(),
            Self::Animated(route) => route.apply(child, false),
        }
    }

    /// The route animation, for transitions the outlet drives.
    #[must_use]
    pub fn route_animation(&self) -> Option<&RouteAnimation> {
        match self {
            Self::Animated(route) => Some(route),
            _ => None,
        }
    }
}

/// Modal overlay configuration. The barrier is input-blocking by default.
#[derive(Clone, Debug, PartialEq, Eq, TypedBuilder)]
pub struct ModalBarrier {
    #[builder(default = Color::rgba(0, 0, 0, 128))]
    pub color: Color,
    #[builder(default = true)]
    pub dismissible: bool,
    #[builder(default, setter(strip_option, into))]
    pub label: Option<String>,
}
impl Default for ModalBarrier {
    fn default() -> Self {
        Self {
            color: Color::rgba(0, 0, 0, 128),
            dismissible: true,
            label: None,
        }
    }
}

/// Stable identity of one [`OverlayEntry`] within the process. Clones of an
/// entry share its identity, so an entry read back from [`Overlay::entries`]
/// can still be removed or positioned against.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OverlayEntryId(u64);

static NEXT_OVERLAY_ENTRY_ID: incular_core::IdGenerator = incular_core::IdGenerator::new();

impl OverlayEntryId {
    fn next() -> Self {
        Self(NEXT_OVERLAY_ENTRY_ID.next())
    }
}

#[derive(Default)]
struct OverlayStore {
    entries: RefCell<Vec<OverlayEntry>>,
    changes: DependencySource,
}

struct OverlayEntryIdentity {
    id: OverlayEntryId,
    owner: RefCell<Weak<OverlayStore>>,
    opaque: Cell<bool>,
    maintain_state: Cell<bool>,
    can_size_overlay: Cell<bool>,
    mounts: Cell<usize>,
    disposed: Cell<bool>,
    dispatch_depth: Cell<usize>,
    mount_notifier: RefCell<Option<ChangeNotifier>>,
    #[cfg(debug_assertions)]
    allocation: RefCell<Option<incular_core::memory::allocations::ObjectLifetime>>,
}

impl OverlayEntryIdentity {
    fn new() -> Rc<Self> {
        Rc::new(Self {
            id: OverlayEntryId::next(),
            owner: RefCell::default(),
            opaque: Cell::new(false),
            maintain_state: Cell::new(false),
            can_size_overlay: Cell::new(false),
            mounts: Cell::new(0),
            disposed: Cell::new(false),
            dispatch_depth: Cell::new(0),
            mount_notifier: RefCell::new(None),
            #[cfg(debug_assertions)]
            allocation: RefCell::new(Some(
                incular_core::memory::allocations::ObjectLifetime::new("widgets", "OverlayEntry"),
            )),
        })
    }

    fn validate_owner(&self, target: &Rc<OverlayStore>) -> Result<(), OverlayInsertError> {
        if self.disposed.get() {
            return Err(OverlayInsertError::DisposedEntry);
        }
        if let Some(current) = self.owner.borrow().upgrade() {
            return Err(if Rc::ptr_eq(&current, target) {
                OverlayInsertError::AlreadyInTarget
            } else {
                OverlayInsertError::AlreadyInDifferentOverlay
            });
        }
        Ok(())
    }

    fn attach(&self, target: &Rc<OverlayStore>) {
        *self.owner.borrow_mut() = Rc::downgrade(target);
    }

    fn claim(&self, target: &Rc<OverlayStore>) -> Result<(), OverlayInsertError> {
        self.validate_owner(target)?;
        self.attach(target);
        Ok(())
    }

    fn notify_owner(&self) {
        let owner = self.owner.borrow().upgrade();
        if let Some(owner) = owner {
            owner.changes.notify();
        }
    }

    fn note_mount(&self, mounted: bool) {
        let before = self.mounts.get();
        let after = if mounted { before + 1 } else { before - 1 };
        self.mounts.set(after);
        if (before == 0) != (after == 0) {
            let notifier = self.mount_notifier.borrow().clone();
            if let Some(notifier) = notifier {
                let depth = self.dispatch_depth.get();
                self.dispatch_depth.set(depth + 1);
                let failures = notifier.notify_listeners_collecting_panics();
                self.dispatch_depth.set(depth);
                self.finish_dispose();
                if !std::thread::panicking()
                    && let Some(error) = failures.into_iter().next()
                {
                    std::panic::resume_unwind(error);
                }
                return;
            }
        }
        self.finish_dispose();
    }

    fn finish_dispose(&self) {
        if self.disposed.get() && self.mounts.get() == 0 && self.dispatch_depth.get() == 0 {
            let notifier = self.mount_notifier.borrow_mut().take();
            if let Some(notifier) = notifier {
                notifier.dispose();
            }
        }
    }

    fn release(&self) {
        *self.owner.borrow_mut() = Weak::new();
    }
}

/// Where a group of entries is inserted in the painter-ordered overlay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverlayInsertPosition {
    #[default]
    Top,
    Above(OverlayEntryId),
    Below(OverlayEntryId),
}

impl OverlayInsertPosition {
    fn index(self, entries: &[OverlayEntry]) -> Option<usize> {
        match self {
            Self::Top => Some(entries.len()),
            Self::Above(anchor) => entries
                .iter()
                .position(|entry| entry.id() == anchor)
                .map(|i| i + 1),
            Self::Below(anchor) => entries.iter().position(|entry| entry.id() == anchor),
        }
    }
}

/// Why an overlay rejected an insertion without editing its entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum OverlayInsertError {
    #[error("Attempted to insert an OverlayEntry to an already disposed Overlay.")]
    DisposedOverlay,
    #[error("The specified entry is already present in the target Overlay.")]
    AlreadyInTarget,
    #[error("The specified entry is already present in a different Overlay.")]
    AlreadyInDifferentOverlay,
    #[error("The supplied anchor is not present in the target Overlay.")]
    MissingAnchor,
    #[error("The same OverlayEntry appears more than once in the insertion batch.")]
    DuplicateInBatch,
    #[error("The OverlayEntry has already been disposed.")]
    DisposedEntry,
}

/// An invalid operation on a manual overlay entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum OverlayEntryLifecycleError {
    #[error("Remove this OverlayEntry before disposing it.")]
    StillAttached,
    #[error("The OverlayEntry has already been disposed.")]
    AlreadyDisposed,
    #[error("An OverlayEntry should be removed only once.")]
    NotAttached,
}

type OverlayContentBuilder = dyn for<'a> Fn(&BuildContext<'a>) -> Widget;

/// An entry in painter-ordered overlay state.
#[derive(Clone, TypedBuilder)]
pub struct OverlayEntry {
    #[builder(setter(into))]
    pub child: Widget,
    #[builder(default, setter(strip_option))]
    pub barrier: Option<ModalBarrier>,
    #[builder(default = OverlayEntryIdentity::new(), setter(skip))]
    identity: Rc<OverlayEntryIdentity>,
    #[builder(default, setter(skip))]
    content_builder: Option<Rc<OverlayContentBuilder>>,
}
impl OverlayEntry {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            barrier: None,
            identity: OverlayEntryIdentity::new(),
            content_builder: None,
        }
    }

    /// Creates an entry from a context-dependent builder. The manual host
    /// rebuilds these entries in painter order after an insertion or
    /// rearrangement, retaining their existing mounted elements.
    /// Use [`Self::new`] for a fixed widget descriptor.
    #[must_use]
    pub fn from_builder(builder: impl for<'a> Fn(&BuildContext<'a>) -> Widget + 'static) -> Self {
        let builder: Rc<OverlayContentBuilder> = Rc::new(builder);
        let delegate = builder.clone();
        let mut entry = Self::new(Builder::new(move |context| delegate(context)));
        entry.content_builder = Some(builder);
        entry
    }

    fn materialize_content(&mut self, context: &BuildContext<'_>) {
        if let Some(builder) = &self.content_builder {
            self.child = builder(context);
        }
    }

    /// The entry's stable identity, for [`Overlay::remove`] and relative
    /// insertion.
    #[must_use]
    pub fn id(&self) -> OverlayEntryId {
        self.identity.id
    }
    /// Whether at least one host has actually mounted this entry.
    /// Inserting or removing the entry does not change this until rebuild.
    #[must_use]
    pub fn mounted(&self) -> bool {
        self.identity.mounts.get() != 0
    }

    /// Observes actual mounting and unmounting. Keep the returned
    /// subscription alive for as long as updates are needed.
    pub fn add_mount_listener(
        &self,
        listener: impl Fn(bool) + 'static,
    ) -> Result<ChangeNotifierSubscription, OverlayEntryLifecycleError> {
        if self.identity.disposed.get() {
            return Err(OverlayEntryLifecycleError::AlreadyDisposed);
        }
        let notifier = self
            .identity
            .mount_notifier
            .borrow_mut()
            .get_or_insert_with(ChangeNotifier::new)
            .clone();
        let identity = Rc::downgrade(&self.identity);
        Ok(notifier.add_listener(move || {
            if let Some(identity) = identity.upgrade() {
                listener(identity.mounts.get() != 0);
            }
        }))
    }

    /// Removes this entry from its current overlay. Calling this again
    /// without re-inserting the entry is an error.
    pub fn try_remove(&self) -> Result<(), OverlayEntryLifecycleError> {
        let store = self
            .identity
            .owner
            .borrow()
            .upgrade()
            .ok_or(OverlayEntryLifecycleError::NotAttached)?;
        Overlay { store, mount: None }
            .remove(self.id())
            .map(|_| ())
            .ok_or(OverlayEntryLifecycleError::NotAttached)
    }

    /// Closes this detached entry. If its element has not unmounted yet,
    /// existing listeners still receive the final unmount notification.
    pub fn try_dispose(&self) -> Result<(), OverlayEntryLifecycleError> {
        if self.identity.disposed.get() {
            return Err(OverlayEntryLifecycleError::AlreadyDisposed);
        }
        if self.identity.owner.borrow().upgrade().is_some() {
            return Err(OverlayEntryLifecycleError::StillAttached);
        }
        self.identity.disposed.set(true);
        self.identity.finish_dispose();
        #[cfg(debug_assertions)]
        {
            let allocation = self.identity.allocation.borrow_mut().take();
            drop(allocation);
        }
        Ok(())
    }

    /// Whether this entry obscures the entries behind it in a mounted host.
    #[must_use]
    pub fn is_opaque(&self) -> bool {
        self.identity.opaque.get()
    }

    /// Sets occlusion for this entry and all its handles. This is also safe
    /// before insertion; a change only notifies a live owning overlay.
    pub fn set_opaque(&self, opaque: bool) {
        if self.identity.opaque.replace(opaque) != opaque {
            self.identity.notify_owner();
        }
    }

    /// Whether this entry stays mounted while covered by an opaque entry.
    #[must_use]
    pub fn maintains_state(&self) -> bool {
        self.identity.maintain_state.get()
    }

    /// Keeps entry state mounted without laying out or displaying it while
    /// covered. In a visible entry, changing retention does not change layout.
    pub fn set_maintain_state(&self, maintain_state: bool) {
        if self.identity.maintain_state.replace(maintain_state) != maintain_state {
            self.identity.notify_owner();
        }
    }

    /// Whether this entry may determine its manual host's natural size.
    #[must_use]
    pub fn can_size_overlay(&self) -> bool {
        self.identity.can_size_overlay.get()
    }

    /// Makes a non-positioned entry eligible to size the host. The
    /// topmost visible eligible entry wins when a natural size is needed.
    pub fn set_can_size_overlay(&self, can_size: bool) {
        if self.identity.can_size_overlay.replace(can_size) != can_size {
            self.identity.notify_owner();
        }
    }

    #[must_use]
    pub fn modal(mut self, barrier: ModalBarrier) -> Self {
        self.barrier = Some(barrier);
        self
    }

    #[must_use]
    pub fn blocks_background_input(&self) -> bool {
        self.barrier.is_some()
    }

    #[must_use]
    pub fn dismissible(&self) -> bool {
        self.barrier
            .as_ref()
            .is_none_or(|barrier| barrier.dismissible)
    }
}

/// A modal dialog presentation owned by application overlay state.
#[derive(Clone, TypedBuilder)]
pub struct Dialog {
    #[builder(setter(into))]
    pub child: Widget,
    #[builder(default)]
    pub barrier: ModalBarrier,
}
impl Dialog {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            barrier: ModalBarrier::default(),
        }
    }
    #[must_use]
    pub fn barrier(mut self, barrier: ModalBarrier) -> Self {
        self.barrier = barrier;
        self
    }
    #[must_use]
    pub fn into_entry(self) -> OverlayEntry {
        OverlayEntry::new(self.child).modal(self.barrier)
    }
}

/// A modal bottom-sheet presentation. Positioning remains a widget concern.
#[derive(Clone, TypedBuilder)]
pub struct BottomSheet {
    #[builder(setter(into))]
    pub child: Widget,
    #[builder(default)]
    pub barrier: ModalBarrier,
}
impl BottomSheet {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            barrier: ModalBarrier::default(),
        }
    }
    #[must_use]
    pub fn barrier(mut self, barrier: ModalBarrier) -> Self {
        self.barrier = barrier;
        self
    }
    #[must_use]
    pub fn into_entry(self) -> OverlayEntry {
        OverlayEntry::new(self.child).modal(self.barrier)
    }
}

/// Cloneable painter-ordered overlay state. Reading [`Overlay::entries`] from a
/// build subscribes that build, and every change notifies it, so the host
/// rebuilds when entries are added or removed (Flutter `OverlayState` marks
/// its overlay for a rebuild).
#[derive(Clone, Default)]
pub struct Overlay {
    store: Rc<OverlayStore>,
    // Independent collection handles are usable before mounting and after
    // their host detaches. A context-derived handle is tied to one mount.
    mount: Option<Rc<Cell<bool>>>,
}

#[derive(Default)]
struct OverlayMountSlot(RefCell<Option<(u64, Rc<Cell<bool>>)>>);

impl OverlayMountSlot {
    fn for_owner(&self, owner: u64) -> Rc<Cell<bool>> {
        let mut slot = self.0.borrow_mut();
        if let Some((current, mounted)) = slot.as_ref() {
            if *current == owner {
                return mounted.clone();
            }
            mounted.set(false);
        }
        let mounted = Rc::new(Cell::new(false));
        *slot = Some((owner, mounted.clone()));
        mounted
    }
}

struct WrappedOverlay {
    overlay: Overlay,
    base: OverlayEntry,
}

impl Overlay {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// Wraps a child in an owned overlay. Its base can size the host in an
    /// unbounded area, and replacing the child retains the overlay state.
    #[must_use]
    pub fn wrap(child: impl Into<Widget>) -> Widget {
        Self::wrap_with_sizing(child, incular_widgets::Clip::HardEdge, false)
    }

    /// Like [Self::wrap], with explicit clipping and optional content sizing
    /// even when both incoming axes have finite maximums.
    #[must_use]
    pub fn wrap_with_sizing(
        child: impl Into<Widget>,
        clip: incular_widgets::Clip,
        always_size_to_content: bool,
    ) -> Widget {
        let child = child.into();
        Widget::with_mounted_value(
            || {
                let base = OverlayEntry::new(incular_widgets::SizedBox::shrink());
                base.set_can_size_overlay(true);
                WrappedOverlay {
                    overlay: Self::new(),
                    base,
                }
            },
            move |state, _| {
                let mut base = state.base.clone();
                base.child = child.clone();
                state
                    .overlay
                    .host_configured(clip, always_size_to_content, Some(base))
            },
        )
    }

    /// Mounts this overlay's entries within the available bounds. Entry
    /// identity remains stable as groups are inserted or rearranged.
    #[must_use]
    pub fn host(&self) -> Widget {
        self.host_with_clip(incular_widgets::Clip::HardEdge)
    }

    /// Mounts the same manual overlay with an explicit paint clip.
    #[must_use]
    pub fn host_with_clip(&self, clip: incular_widgets::Clip) -> Widget {
        self.host_with_sizing(clip, false)
    }

    /// Mounts an overlay that uses its topmost visible sizing entry when
    /// the incoming limits are unbounded or `always_size_to_content` is set.
    #[must_use]
    pub fn host_with_sizing(
        &self,
        clip: incular_widgets::Clip,
        always_size_to_content: bool,
    ) -> Widget {
        self.host_configured(clip, always_size_to_content, None)
    }

    fn host_configured(
        &self,
        clip: incular_widgets::Clip,
        always_size_to_content: bool,
        base: Option<OverlayEntry>,
    ) -> Widget {
        use incular_widgets::{
            Alignment, Clip, ClipRect, LayoutBuilder, Positioned, Stack, StackFit,
        };

        let overlay = self.clone();
        let content = LayoutBuilder::new(move |context, constraints| {
            let mut visible = overlay.entries();
            if let Some(base) = &base {
                visible.insert(0, base.clone());
            }
            let first = visible
                .iter()
                .rposition(OverlayEntry::is_opaque)
                .unwrap_or_default();
            for (index, entry) in visible.iter_mut().enumerate() {
                if index >= first || entry.maintains_state() {
                    entry.materialize_content(context);
                }
            }
            let measure_content = always_size_to_content
                || !constraints.is_width_bounded()
                || !constraints.is_height_bounded();
            let sizing_entry = if measure_content {
                visible.iter().enumerate().rposition(|(index, entry)| {
                    (index >= first || entry.maintains_state())
                        && entry.can_size_overlay()
                        && !entry.child.has_stack_position()
                })
            } else {
                None
            };
            if measure_content && sizing_entry.is_none() {
                let reason = if always_size_to_content {
                    "Overlay was asked to size itself to content but does not have a suitable child."
                } else {
                    "Overlay was given infinite constraints and cannot be sized by a suitable child."
                };
                return Widget::layout_configuration_failure("Overlay", reason);
            }
            let entries = visible
                .into_iter()
                .enumerate()
                .filter_map(|(index, entry)| {
                    let shown = index >= first;
                    if !shown && !entry.maintains_state() {
                        return None;
                    }
                    let id = entry.id();
                    let sizing = sizing_entry == Some(index);
                    let identity = entry.identity.clone();
                    let children = if let Some(barrier) = entry.barrier {
                        let owner = overlay.clone();
                        let mut veil = incular_widgets::ModalBarrier::new()
                            .color(barrier.color)
                            .dismissible(barrier.dismissible)
                            .on_dismiss(move || {
                                let _ = owner.remove(id);
                            });
                        if let Some(label) = barrier.label {
                            veil = veil.semantics_label(label);
                        }
                        vec![Widget::from(Positioned::fill(veil)), entry.child]
                    } else {
                        vec![entry.child]
                    };
                    let entry: Widget = Stack::new(children)
                        .alignment(Alignment::TOP_LEFT)
                        .fit(if sizing {
                            StackFit::Passthrough
                        } else {
                            StackFit::Expand
                        })
                        .clip_behavior(Clip::None)
                        .into();
                    let content = entry
                        .overlay_entry_visibility(shown, sizing)
                        .observe_retained_mount(move |mounted| identity.note_mount(mounted));
                    // Keep the Positioned wrapper even on the sizing entry.
                    // All-null parent data participates in natural sizing;
                    // fill stretches every other entry after size is known.
                    let positioned: Widget = if sizing {
                        Positioned::new(content).into()
                    } else {
                        Positioned::fill(content).into()
                    };
                    Some(positioned.with_key(id.0))
                });
            let surface = Stack::new(entries)
                .alignment(Alignment::TOP_LEFT)
                .fit(if measure_content {
                    StackFit::Passthrough
                } else {
                    StackFit::Expand
                })
                .clip_behavior(Clip::None);
            ClipRect::new(incular_widgets::OverlayHost::with_rendered_bounds(surface))
                .clip_behavior(clip)
                .into()
        });
        let weak_owner = Rc::downgrade(&self.store);
        let feedback_host = incular_widgets::DragFeedbackHost::new(move |feedback| {
            let Some(store) = weak_owner.upgrade() else {
                return incular_widgets::DragFeedbackEntry::new(|| {});
            };
            let owner = Self { store, mount: None };
            let entry = owner.insert(OverlayEntry::new(feedback));
            let weak_owner = weak_owner.clone();
            incular_widgets::DragFeedbackEntry::new(move || {
                if let Some(store) = weak_owner.upgrade() {
                    let _ = Self { store, mount: None }.remove(entry);
                }
            })
        });
        let collection = self.clone();
        let content: Widget = content.into();
        Widget::with_mounted_value(OverlayMountSlot::default, move |slot, _| {
            let owner = collection.store.changes.id();
            let mounted = slot.for_owner(owner);
            let context_owner = Self {
                store: collection.store.clone(),
                mount: Some(mounted.clone()),
            };
            Widget::environment_scope(context_owner, content.clone())
                .with_drag_feedback_host(feedback_host.clone())
                .observe_retained_mount(move |live| mounted.set(live))
                .with_key(owner)
        })
    }

    fn verify_mounted_access(&self) -> Result<(), OverlayInsertError> {
        if self.mount.as_ref().is_some_and(|mounted| !mounted.get()) {
            Err(OverlayInsertError::DisposedOverlay)
        } else {
            Ok(())
        }
    }

    /// Inserts an entry and returns the complete Flutter-style diagnostic
    /// with the attempted destination and, when different, its live owner.
    pub fn try_insert_with_diagnostics(
        &self,
        entry: OverlayEntry,
    ) -> Result<OverlayEntryId, incular_core::FlutterError> {
        let attempted = entry.clone();
        self.try_insert(entry).map_err(|kind| {
            let owner = attempted
                .identity
                .owner
                .borrow()
                .upgrade()
                .map(|owner| owner.changes.id());
            crate::overlay_lookup::insertion_error(
                kind,
                attempted.id(),
                self.store.changes.id(),
                owner,
            )
        })
    }

    /// Appends `entry` on top and returns its identity.
    ///
    /// Panics when the entry is already owned. Use [Self::try_insert] to
    /// handle that error without panicking.
    pub fn insert(&self, entry: OverlayEntry) -> OverlayEntryId {
        self.try_insert(entry)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    /// Appends a detached entry. A rejected insertion changes neither
    /// collection and does not notify either collection's dependents.
    pub fn try_insert(&self, entry: OverlayEntry) -> Result<OverlayEntryId, OverlayInsertError> {
        self.verify_mounted_access()?;
        entry.identity.claim(&self.store)?;
        let id = entry.id();
        self.store.entries.borrow_mut().push(entry);
        self.store.changes.notify();
        Ok(id)
    }

    /// Places `entry` above `anchor`. Returns `None` if the anchor is
    /// absent. Panics if the anchor exists and the entry is already owned.
    pub fn insert_above(
        &self,
        anchor: OverlayEntryId,
        entry: OverlayEntry,
    ) -> Option<OverlayEntryId> {
        self.try_insert_above(anchor, entry)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    /// Places `entry` below `anchor`. Returns `None` if the anchor is
    /// absent. Panics if the anchor exists and the entry is already owned.
    pub fn insert_below(
        &self,
        anchor: OverlayEntryId,
        entry: OverlayEntry,
    ) -> Option<OverlayEntryId> {
        self.try_insert_below(anchor, entry)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    pub fn try_insert_above(
        &self,
        anchor: OverlayEntryId,
        entry: OverlayEntry,
    ) -> Result<Option<OverlayEntryId>, OverlayInsertError> {
        self.try_insert_relative(anchor, entry, 1)
    }

    pub fn try_insert_below(
        &self,
        anchor: OverlayEntryId,
        entry: OverlayEntry,
    ) -> Result<Option<OverlayEntryId>, OverlayInsertError> {
        self.try_insert_relative(anchor, entry, 0)
    }

    fn try_insert_relative(
        &self,
        anchor: OverlayEntryId,
        entry: OverlayEntry,
        offset: usize,
    ) -> Result<Option<OverlayEntryId>, OverlayInsertError> {
        self.verify_mounted_access()?;
        let mut entries = self.store.entries.borrow_mut();
        let Some(index) = entries
            .iter()
            .position(|candidate| candidate.id() == anchor)
        else {
            return Ok(None);
        };
        entry.identity.claim(&self.store)?;
        let id = entry.id();
        entries.insert(index + offset, entry);
        drop(entries);
        self.store.changes.notify();
        Ok(Some(id))
    }
    /// Inserts the group in its iterator order at `position`, without
    /// changing any entry or notifying dependents unless every entry and
    /// the optional anchor validate. An empty group is a no-op.
    pub fn try_insert_all(
        &self,
        position: OverlayInsertPosition,
        entries: impl IntoIterator<Item = OverlayEntry>,
    ) -> Result<(), OverlayInsertError> {
        use std::collections::HashSet;

        self.verify_mounted_access()?;
        let incoming: Vec<_> = entries.into_iter().collect();
        let mut existing = self.store.entries.borrow_mut();
        let index = position
            .index(&existing)
            .ok_or(OverlayInsertError::MissingAnchor)?;
        if incoming.is_empty() {
            return Ok(());
        }
        let mut seen = HashSet::with_capacity(incoming.len());
        for entry in &incoming {
            entry.identity.validate_owner(&self.store)?;
            if !seen.insert(entry.id()) {
                return Err(OverlayInsertError::DuplicateInBatch);
            }
        }
        for entry in &incoming {
            entry.identity.attach(&self.store);
        }
        existing.splice(index..index, incoming);
        drop(existing);
        self.store.changes.notify();
        Ok(())
    }

    /// Reorders the requested entries (including detached additions).
    /// Existing entries not listed stay together in their previous order;
    /// `untouched_position` controls where that group lands. A relative
    /// anchor must already be attached and appear in the requested order.
    ///
    /// Invalid requests leave the overlay unchanged. Returns whether its
    /// ordered entries changed and notified dependents.
    pub fn try_rearrange(
        &self,
        requested: impl IntoIterator<Item = OverlayEntry>,
        untouched_position: OverlayInsertPosition,
    ) -> Result<bool, OverlayInsertError> {
        use std::collections::HashMap;

        self.verify_mounted_access()?;
        let mut requested: Vec<_> = requested.into_iter().collect();
        let mut existing = self.store.entries.borrow_mut();
        if let OverlayInsertPosition::Above(anchor) | OverlayInsertPosition::Below(anchor) =
            untouched_position
            && !existing.iter().any(|entry| entry.id() == anchor)
        {
            return Err(OverlayInsertError::MissingAnchor);
        }
        let index = untouched_position
            .index(&requested)
            .ok_or(OverlayInsertError::MissingAnchor)?;
        if requested.is_empty() {
            return Ok(false);
        }
        let mut requested_positions = HashMap::with_capacity(requested.len());
        for (position, entry) in requested.iter().enumerate() {
            if requested_positions.insert(entry.id(), position).is_some() {
                return Err(OverlayInsertError::DuplicateInBatch);
            }
            match entry.identity.validate_owner(&self.store) {
                Ok(()) | Err(OverlayInsertError::AlreadyInTarget) => {}
                Err(error) => return Err(error),
            }
        }
        let survives = |entry: &&OverlayEntry| !requested_positions.contains_key(&entry.id());
        let unchanged = existing.iter().map(OverlayEntry::id).eq(requested[..index]
            .iter()
            .chain(existing.iter().filter(survives))
            .chain(&requested[index..])
            .map(OverlayEntry::id));
        if unchanged {
            return Ok(false);
        }

        // Keep the mounted descriptor for a known identity. Clones used
        // to list the order do not replace existing entry content.
        let mut untouched = Vec::new();
        let mut redundant = Vec::new();
        for entry in existing.drain(..) {
            if let Some(&position) = requested_positions.get(&entry.id()) {
                redundant.push(std::mem::replace(&mut requested[position], entry));
            } else {
                untouched.push(entry);
            }
        }
        for entry in &requested {
            entry.identity.attach(&self.store);
        }
        requested.splice(index..index, untouched);
        *existing = requested;
        drop(existing);
        self.store.changes.notify();
        // Discarded declarations can contain user-owned callbacks with
        // a destructor that reads or mutates this overlay.
        drop(redundant);
        Ok(true)
    }

    /// Flutter `OverlayEntry.remove`: removes the entry with `id`, wherever
    /// it sits, and leaves the others in place. Returns the removed entry.
    pub fn remove(&self, id: OverlayEntryId) -> Option<OverlayEntry> {
        let mut entries = self.store.entries.borrow_mut();
        let index = entries.iter().position(|entry| entry.id() == id)?;
        let removed = entries.remove(index);
        removed.identity.release();
        drop(entries);
        self.store.changes.notify();
        Some(removed)
    }
    pub fn show_dialog(&self, dialog: Dialog) {
        self.insert(dialog.into_entry());
    }
    pub fn show_bottom_sheet(&self, sheet: BottomSheet) {
        self.insert(sheet.into_entry());
    }
    pub fn remove_top(&self) -> Option<OverlayEntry> {
        let removed = self.store.entries.borrow_mut().pop();
        if let Some(entry) = &removed {
            entry.identity.release();
            self.store.changes.notify();
        }
        removed
    }

    /// Removes the top entry only when it has a dismissible barrier.
    pub fn dismiss_top(&self) -> Option<OverlayEntry> {
        let dismissible = self
            .store
            .entries
            .borrow()
            .last()
            .is_some_and(OverlayEntry::dismissible);
        dismissible.then(|| self.remove_top()).flatten()
    }

    /// Whether the current overlay stack must consume pointer/keyboard input
    /// before it reaches the route underneath it.
    #[must_use]
    pub fn blocks_background_input(&self) -> bool {
        self.store.changes.track();
        self.store
            .entries
            .borrow()
            .iter()
            .rev()
            .any(OverlayEntry::blocks_background_input)
    }
    #[must_use]
    pub fn entries(&self) -> Vec<OverlayEntry> {
        self.store.changes.track();
        self.store.entries.borrow().clone()
    }
}
