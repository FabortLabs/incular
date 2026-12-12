use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_core::{
    RestorationKey, RestorationScope,
    reactivity::{DependencySource, Subscription},
};
use serde_json::Value;

use crate::{
    Navigator, RestorableNavigationError, Route, RouteId, RouteLifetimeSubscription,
    RouteRestorationId, RouteScopeKey,
    navigator::{WeakNavigator, deliver_isolated, resume_isolated},
};

type OnPresent = dyn Fn(&Navigator, Value) -> Result<RouteId, RestorableNavigationError>;

/// Failure to present or subscribe to a restorable route.
#[derive(Debug, thiserror::Error)]
pub enum RestorableRouteFutureError {
    #[error("a route is already being presented")]
    AlreadyPresent,
    #[error("the route future no longer has a live navigator")]
    NavigatorDisposed,
    #[error(transparent)]
    Navigation(#[from] RestorableNavigationError),
    #[error("on_present must return a live route pushed by a restorable navigation method")]
    NotRestorable,
    #[error("another consumer already owns the route result")]
    ResultClaimed,
}

/// Coordinates presenting, saving and reattaching to one route result.
///
/// Register the owner with its restoration scope after the navigator has
/// been restored. A route without an eligible restoration ID still completes
/// normally in this session; no ID is saved until the route becomes eligible.
#[must_use = "keep the future with the mounted owner to receive its result"]
pub struct RestorableRouteFuture<T: 'static>(Rc<FutureState<T>>);

impl<T: 'static> Clone for RestorableRouteFuture<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

struct FutureState<T> {
    navigator: WeakNavigator,
    scope: Option<RestorationScope>,
    key: RestorationKey,
    presenting: Cell<bool>,
    active: RefCell<Option<Presentation>>,
    changes: DependencySource,
    on_present: Box<OnPresent>,
    on_complete: Box<dyn Fn(Option<T>)>,
}

struct Presentation {
    route: RouteId,
    scope_id: RouteRestorationId,
    _restoration_changes: Subscription,
    _completion: RouteLifetimeSubscription,
}

struct PresentGuard<'a>(&'a Cell<bool>);
impl Drop for PresentGuard<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

impl<T: 'static> RestorableRouteFuture<T> {
    /// Creates a future and reconnects it to its saved route, if that route
    /// exists and does not already have a result consumer.
    pub fn new(
        navigator: &Navigator,
        scope: Option<RestorationScope>,
        key: RestorationKey,
        on_present: impl Fn(&Navigator, Value) -> Result<RouteId, RestorableNavigationError> + 'static,
        on_complete: impl Fn(Option<T>) + 'static,
    ) -> Self {
        let future = Self(Rc::new(FutureState {
            navigator: navigator.downgrade(),
            scope,
            key,
            presenting: Cell::new(false),
            active: RefCell::new(None),
            changes: DependencySource::default(),
            on_present: Box::new(on_present),
            on_complete: Box::new(on_complete),
        }));
        if let Some(scope) = future.0.scope.as_ref()
            && let Some(saved) = scope.get_json(&future.0.key)
        {
            let candidate = saved
                .as_str()
                .and_then(|value| RouteScopeKey::new(value).ok())
                .and_then(|id| navigator.route_for_restoration_id(&id));
            match candidate.map(|id| future.attach(navigator, id)) {
                Some(Ok(())) => scope.note_restoration_outcome(1, 0),
                Some(Err(RestorableRouteFutureError::ResultClaimed)) => {
                    // A second owner must not erase the first one's saved link.
                    scope.note_restoration_outcome(0, 1);
                }
                _ => {
                    scope.note_restoration_outcome(0, 1);
                    scope.remove(&future.0.key);
                }
            }
        }
        future
    }

    /// Presents the route selected by the callback and connects to its result.
    pub fn present(&self, arguments: Value) -> Result<(), RestorableRouteFutureError> {
        if self.0.active.borrow().is_some() || self.0.presenting.replace(true) {
            return Err(RestorableRouteFutureError::AlreadyPresent);
        }
        let guard = PresentGuard(&self.0.presenting);
        let navigator = self
            .0
            .navigator
            .upgrade()
            .ok_or(RestorableRouteFutureError::NavigatorDisposed)?;
        let route = (self.0.on_present)(&navigator, arguments)?;
        self.attach(&navigator, route)?;
        drop(guard);
        self.0.changes.notify();
        Ok(())
    }

    fn attach(
        &self,
        navigator: &Navigator,
        route: RouteId,
    ) -> Result<(), RestorableRouteFutureError> {
        let scope_id = navigator
            .route_for_id(route)
            .and_then(|route| route.restoration_scope_id())
            .ok_or(RestorableRouteFutureError::NotRestorable)?;
        let lifetime = navigator
            .lifetime_of(route)
            .ok_or(RestorableRouteFutureError::NotRestorable)?;
        let result = lifetime
            .claim_result::<T>()
            .ok_or(RestorableRouteFutureError::ResultClaimed)?;
        let restoration_changes = scope_id.subscribe({
            let state = Rc::downgrade(&self.0);
            move || {
                if let Some(state) = state.upgrade() {
                    state.sync_id();
                }
            }
        });
        let completion = lifetime.on_ended({
            let state = Rc::downgrade(&self.0);
            move || {
                let Some(state) = state.upgrade() else { return };
                // Navigator destruction is not a user pop and must not erase
                // the saved link needed by the next mounted owner.
                let Some(_navigator) = state.navigator.upgrade() else {
                    return;
                };
                let retired = state.active.borrow_mut().take();
                drop(retired);
                let mut panic = None;
                deliver_isolated(&mut panic, || state.sync_id());
                deliver_isolated(&mut panic, || state.changes.notify());
                deliver_isolated(&mut panic, || (state.on_complete)(result.take().flatten()));
                resume_isolated(panic);
            }
        });
        *self.0.active.borrow_mut() = Some(Presentation {
            route,
            scope_id,
            _restoration_changes: restoration_changes,
            _completion: completion,
        });
        self.0.sync_id();
        Ok(())
    }

    /// Returns the route while it is being presented.
    #[must_use]
    pub fn route(&self) -> Option<Route> {
        let _ = self.0.changes.track();
        let route = self.0.active.borrow().as_ref()?.route;
        self.0.navigator.upgrade()?.route_for_id(route)
    }

    /// Whether the route result is still pending.
    #[must_use]
    pub fn is_present(&self) -> bool {
        let _ = self.0.changes.track();
        self.0.active.borrow().is_some()
    }

    /// Whether the pending route currently has a persistent restoration ID.
    #[must_use]
    pub fn enabled(&self) -> bool {
        let _ = self.0.changes.track();
        self.0
            .active
            .borrow()
            .as_ref()
            .is_some_and(|active| active.scope_id.get().is_some())
    }
}

impl<T> FutureState<T> {
    fn sync_id(&self) {
        let Some(scope) = &self.scope else { return };
        let id = self
            .active
            .borrow()
            .as_ref()
            .and_then(|active| active.scope_id.get());
        if let Some(id) = id {
            scope.set_json(&self.key, Value::String(id.as_str().into()));
        } else {
            scope.remove(&self.key);
        }
    }
}
