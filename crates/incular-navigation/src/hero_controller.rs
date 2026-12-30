//! Flutter's `HeroController`: flies heroes between page routes when a
//! navigator's top route changes.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use incular_core::{FlutterError, FlutterErrorDetails, IdGenerator, Rect};
use incular_widgets::internal::HeroFlights;
use incular_widgets::{
    AnimationController, AnimationStatus, BuildContext, CreateRectTween, HeroFlightDirection,
    HeroRectTween, Widget,
};

use super::navigator::WeakNavigator;
use super::{
    NavigationEvent, Navigator, NavigatorObserver, Route, RouteId, RoutePresentation,
    UserGestureEvent, UserGestureObserver,
};

static HERO_CONTROLLER_IDS: IdGenerator = IdGenerator::new();
type NavigationObserver = Rc<dyn Fn(&NavigationEvent)>;

thread_local! {
    static EMPTY_HERO_SCOPE: Rc<ScopedHeroController> = Rc::new(ScopedHeroController(None));
}

/// Flutter's `HeroController`: when a navigator's top route changes between
/// two pages, the heroes with a tag in both fly from one to the other along
/// the route animation, in [`Self::overlay`] above the routes.
///
/// A popped route keeps its heroes mounted through its reverse animation, so
/// heroes fly back on pops as well. A popped route with no animation has no
/// reverse flight. A user gesture flies only if both endpoints opt in.
#[derive(Clone)]
pub struct HeroController {
    flights: HeroFlights,
    create_rect_tween: Option<CreateRectTween>,
    scoped: Rc<Cell<bool>>,
    observer: Rc<RefCell<Option<NavigatorObserver>>>,
    gesture_observer: Rc<RefCell<Option<HeroGestureObserver>>>,
    observe_navigation: Rc<RefCell<Option<NavigationObserver>>>,
    scopes: Rc<RefCell<ScopeClaims>>,
    scope_value: Rc<RefCell<Weak<ScopedHeroController>>>,
    id: u64,
    #[cfg(debug_assertions)]
    _allocation: Rc<incular_core::memory::allocations::ObjectLifetime>,
}

struct HeroGestureObserver {
    _subscription: UserGestureObserver,
    flights: HeroFlights,
}

impl Drop for HeroGestureObserver {
    fn drop(&mut self) {
        self.flights.finish_user_gesture();
    }
}

#[derive(Default)]
struct ScopeClaims {
    next: u64,
    claims: Vec<(u64, WeakNavigator)>,
    validation_queued: bool,
}

/// One mounted Navigator's claim to a scoped controller.
#[doc(hidden)]
pub struct HeroControllerAttachment {
    controller: HeroController,
    claim: u64,
}

impl Drop for HeroControllerAttachment {
    fn drop(&mut self) {
        self.controller.release_scope(self.claim);
    }
}

/// Supplies a HeroController to the closest descendant Navigator, or
/// deliberately hides an inherited controller from a subtree.
#[derive(Clone)]
pub struct HeroControllerScope {
    controller: Option<HeroController>,
    child: Widget,
}

#[derive(Clone)]
struct ScopedHeroController(Option<HeroController>);

impl HeroControllerScope {
    #[must_use]
    pub fn new(controller: HeroController, child: impl Into<Widget>) -> Self {
        Self {
            controller: Some(controller),
            child: child.into(),
        }
    }

    #[must_use]
    pub fn none(child: impl Into<Widget>) -> Self {
        Self {
            controller: None,
            child: child.into(),
        }
    }

    /// Returns the controller hosted by this scope, if it does not mask one.
    #[must_use]
    pub fn controller(&self) -> Option<&HeroController> {
        self.controller.as_ref()
    }

    /// Resolves the nearest mounted scope, registering a dependency.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<HeroController> {
        context.depend_on::<ScopedHeroController>()?.0
    }

    /// Gets the nearest scoped controller.
    ///
    /// # Panics
    /// Panics when no controller is visible in this context.
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> HeroController {
        Self::maybe_of(context).expect("HeroControllerScope::of found no visible controller")
    }
}

impl From<HeroControllerScope> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(scope: HeroControllerScope) -> Self {
        let value = match scope.controller {
            Some(controller) => controller.inherited_scope_value(),
            None => EMPTY_HERO_SCOPE.with(Clone::clone),
        };
        incular_widgets::internal::shared_environment_scope(value, scope.child)
    }
}

impl Default for HeroController {
    fn default() -> Self {
        Self::new()
    }
}

impl HeroController {
    #[must_use]
    pub fn new() -> Self {
        Self::with_flights(None)
    }

    /// Flutter's `HeroController(createRectTween:)`: the tween of flights
    /// whose destination hero has none.
    #[must_use]
    pub fn with_create_rect_tween(create: impl Fn(Rect, Rect) -> HeroRectTween + 'static) -> Self {
        let create: CreateRectTween = Rc::new(create);
        Self::with_flights(Some(create))
    }

    fn with_flights(create_rect_tween: Option<CreateRectTween>) -> Self {
        Self {
            flights: HeroFlights::default(),
            create_rect_tween,
            scoped: Rc::new(Cell::new(false)),
            observer: Rc::new(RefCell::new(None)),
            gesture_observer: Rc::new(RefCell::new(None)),
            observe_navigation: Rc::new(RefCell::new(None)),
            scopes: Rc::new(RefCell::new(ScopeClaims::default())),
            scope_value: Rc::new(RefCell::new(Weak::new())),
            id: HERO_CONTROLLER_IDS.next(),
            #[cfg(debug_assertions)]
            _allocation: Rc::new(incular_core::memory::allocations::ObjectLifetime::new(
                "widgets",
                "HeroController",
            )),
        }
    }

    fn inherited_scope_value(&self) -> Rc<ScopedHeroController> {
        // Dependents are notified only when the controller identity changes.
        // Keep a weak cache so the scope and its controller cannot own a cycle.
        let mut cached = self.scope_value.borrow_mut();
        if let Some(value) = cached.upgrade() {
            return value;
        }
        let value = Rc::new(ScopedHeroController(Some(self.clone())));
        *cached = Rc::downgrade(&value);
        value
    }

    /// Observes the actual lifecycle events received by this controller.
    /// Only the attached navigator contributes events. Replacing the
    /// callback does not move the controller or replay history.
    pub fn set_navigation_observer(&self, observe: impl Fn(&NavigationEvent) + 'static) {
        let previous = self
            .observe_navigation
            .borrow_mut()
            .replace(Rc::new(observe));
        drop(previous);
    }

    /// Observes `navigator`, replacing any navigator observed before.
    /// From then on its routes register their heroes; a route already
    /// mounted rebuilds its content once to do so.
    pub fn attach(&self, navigator: &Navigator) {
        self.attach_mode(navigator, false);
    }

    fn attach_mode(&self, navigator: &Navigator, scoped: bool) {
        if self.scoped.get() == scoped
            && self
                .observer
                .borrow()
                .as_ref()
                .and_then(NavigatorObserver::navigator)
                .is_some_and(|current| current.downgrade().points_to(navigator))
        {
            return;
        }
        for route in navigator.routes() {
            route.heroes().activate();
        }
        let flights = if scoped {
            navigator.scoped_hero_flights()
        } else {
            self.flights.clone()
        };
        let gesture_flights = flights.clone();
        let gesture_tween = self.create_rect_tween.clone();
        let gesture_observer = navigator.observe_user_gesture(move |event| match event {
            UserGestureEvent::Started {
                route,
                previous: Some(previous),
            } if matches!(route.presentation, RoutePresentation::Page { .. })
                && matches!(previous.presentation, RoutePresentation::Page { .. }) =>
            {
                if let Some(animation) = route.transition.animation()
                    && animation.value() > 0.
                {
                    gesture_flights.start_user_gesture(
                        route.heroes(),
                        previous.heroes(),
                        animation,
                        gesture_tween.clone(),
                        previous.presentation.maintains_state(),
                    );
                }
            }
            UserGestureEvent::Stopped => gesture_flights.finish_user_gesture(),
            _ => {}
        });
        let old_gesture = self
            .gesture_observer
            .borrow_mut()
            .replace(HeroGestureObserver {
                _subscription: gesture_observer,
                flights: flights.clone(),
            });
        drop(old_gesture);
        let create_rect_tween = self.create_rect_tween.clone();
        let routes = navigator.downgrade();
        let observe = Rc::downgrade(&self.observe_navigation);
        // A pop commits `Popped` immediately before its `ActiveRouteChanged`,
        // so the popped route is known when the top change arrives. Its
        // reverse animation starts on the next frame, after this event.
        let popping = Cell::new(None::<RouteId>);
        let removing = Cell::new(None::<RouteId>);
        let pushing = Cell::new(None::<RouteId>);
        let observer = navigator.observe(move |event| {
            // Pushes, replacements and page reconciliation all add routes.
            let Some(navigator) = routes.upgrade() else {
                return;
            };
            for route in navigator.routes() {
                route.heroes().activate();
            }
            match &event {
                NavigationEvent::Pushed { route, .. } => pushing.set(Some(route.id)),
                NavigationEvent::Popped { route, .. } => popping.set(Some(route.id)),
                NavigationEvent::Removed { route, .. } => removing.set(Some(route.id)),
                NavigationEvent::ActiveRouteChanged { previous, current } => {
                    let (popped, removed, pushed) =
                        (popping.take(), removing.take(), pushing.take());
                    if let (Some(previous), Some(current)) = (previous, current)
                        && (removed != Some(previous.id) || pushed == Some(current.id))
                        && !navigator.user_gesture_in_progress()
                    {
                        // Immediate removal has no outgoing flight, unless
                        // a batch push still contributes its own animation.
                        Self::maybe_start_hero_transition(
                            &flights,
                            previous,
                            current,
                            popped == Some(previous.id),
                            create_rect_tween.clone(),
                        );
                    }
                }
                _ => {}
            }
            let callback = observe
                .upgrade()
                .and_then(|observe| observe.borrow().clone());
            if let Some(callback) = callback {
                callback(&event);
            }
        });
        self.scoped.set(scoped);
        *self.observer.borrow_mut() = Some(observer);
    }

    /// Stops observing the navigator.
    pub fn detach(&self) {
        self.observer.borrow_mut().take();
        let gesture = self.gesture_observer.borrow_mut().take();
        drop(gesture);
    }

    /// The layer the heroes fly in: place it above the navigator's routes,
    /// covering the same area.
    #[must_use]
    pub fn overlay(&self) -> Widget {
        self.flights.overlay()
    }

    /// The navigator that currently owns this controller, if any.
    #[must_use]
    pub fn navigator(&self) -> Option<Navigator> {
        self.observer
            .borrow()
            .as_ref()
            .and_then(NavigatorObserver::navigator)
    }

    /// A stable identifier for its mounted overlay and scope-marker keys.
    #[doc(hidden)]
    #[must_use]
    pub fn scope_id(&self) -> u64 {
        self.id
    }

    /// Binds a mounted scope claim until its widget unmounts.
    #[doc(hidden)]
    pub fn attach_scoped(&self, navigator: &Navigator) -> HeroControllerAttachment {
        let (claim, validate) = {
            let mut scopes = self.scopes.borrow_mut();
            scopes.next = scopes
                .next
                .checked_add(1)
                .expect("hero scope claim exhausted");
            let claim = scopes.next;
            scopes.claims.retain(|(_, owner)| owner.upgrade().is_some());
            let shared = scopes
                .claims
                .iter()
                .any(|(_, owner)| !owner.points_to(navigator));
            scopes.claims.push((claim, navigator.downgrade()));
            let validate = shared && !scopes.validation_queued && cfg!(debug_assertions);
            scopes.validation_queued |= validate;
            (claim, validate)
        };
        self.attach_mode(navigator, true);
        if validate {
            let controller = self.clone();
            incular_animation::scheduler::add_post_frame_callback(move |_| {
                controller.validate_scopes();
            });
        }
        HeroControllerAttachment {
            controller: self.clone(),
            claim,
        }
    }

    fn release_scope(&self, claim: u64) {
        let (released, fallback) = {
            let mut scopes = self.scopes.borrow_mut();
            let released = scopes
                .claims
                .iter()
                .position(|(id, _)| *id == claim)
                .and_then(|position| scopes.claims.remove(position).1.upgrade());
            let fallback = scopes
                .claims
                .iter()
                .rev()
                .find_map(|(_, owner)| owner.upgrade());
            (released, fallback)
        };
        if self.navigator().is_some_and(|owner| {
            released
                .as_ref()
                .is_some_and(|released| owner.downgrade().points_to(released))
        }) {
            if let Some(fallback) = fallback {
                self.attach_mode(&fallback, true);
            } else {
                self.detach();
            }
        }
    }

    fn validate_scopes(&self) {
        let pair = {
            let mut scopes = self.scopes.borrow_mut();
            scopes.validation_queued = false;
            scopes.claims.retain(|(_, owner)| owner.upgrade().is_some());
            let mut owners = scopes
                .claims
                .iter()
                .rev()
                .filter_map(|(_, owner)| owner.upgrade());
            let primary = owners.next();
            primary.and_then(|primary| {
                owners
                    .find(|candidate| !candidate.downgrade().points_to(&primary))
                    .map(|other| (primary, other))
            })
        };
        let Some((first, second)) = pair else {
            return;
        };
        let describe = |navigator: &Navigator| {
            let count = navigator
                .routes()
                .iter()
                .filter(|route| route.transition.route_animation().is_some())
                .count();
            let noun = if count == 1 { "ticker" } else { "tickers" };
            format!(
                "NavigatorState#{:05x}(tickers: tracking {count} {noun})",
                navigator.diagnostic_short_id()
            )
        };
        let message = format!(
            "A HeroController can not be shared by multiple Navigators. The Navigators that share the same HeroController are:\n- {}\n- {}\nPlease create a HeroControllerScope for each Navigator or use a HeroControllerScope.none to prevent subtree from receiving a HeroController.",
            describe(&first),
            describe(&second),
        );
        FlutterError::report_error(
            &FlutterErrorDetails::from_error(&FlutterError::new(message)).library("widget library"),
        );
    }

    /// Computes the flight for `didChangeTop`; popped selects the old
    /// route's reverse animation rather than the new route's push.
    fn maybe_start_hero_transition(
        flights: &HeroFlights,
        from: &Route,
        to: &Route,
        popped: bool,
        create_rect_tween: Option<CreateRectTween>,
    ) {
        let is_page = |route: &Route| matches!(route.presentation, RoutePresentation::Page { .. });
        if from.id == to.id || !is_page(from) || !is_page(to) {
            return;
        }
        // A popped route without an animation has no reverse flight.
        if popped && from.transition.animation().is_none() {
            return;
        }
        // A route without a transition has a completed animation.
        let (new_animation, new_status, new_value) = route_animation(to);
        let (old_animation, old_status, old_value) = route_animation(from);
        let direction = match (old_status, new_status) {
            _ if popped => Some(HeroFlightDirection::Pop),
            (AnimationStatus::Reverse, _) => Some(HeroFlightDirection::Pop),
            (_, AnimationStatus::Forward) => Some(HeroFlightDirection::Push),
            // Incular's outlet starts a PageRouteBuilder animation on
            // its first frame, after this navigation event. The post-frame
            // flight callback checks that it actually began, so an initial,
            // added, or zero-duration route still does not fly.
            (_, AnimationStatus::Dismissed) if to.transition.route_animation().is_some() => {
                Some(HeroFlightDirection::Push)
            }
            _ => None,
        };
        match direction {
            Some(HeroFlightDirection::Pop) if old_value == 0. => return,
            Some(HeroFlightDirection::Push) if new_value == 1. => return,
            _ => {}
        }
        let animation = if direction == Some(HeroFlightDirection::Pop) {
            old_animation
        } else {
            new_animation
        };
        flights.transition(
            from.heroes(),
            to.heroes(),
            direction,
            animation,
            create_rect_tween,
        );
    }
}

/// The route's animation with its status and value.
fn route_animation(route: &Route) -> (AnimationController, AnimationStatus, f32) {
    match route.transition.animation() {
        Some(animation) => {
            let (status, value) = (animation.status(), animation.value());
            (animation, status, value)
        }
        None => (
            AnimationController::default(),
            AnimationStatus::Completed,
            1.,
        ),
    }
}
