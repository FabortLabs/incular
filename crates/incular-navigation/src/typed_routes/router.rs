//! Shows the page of a typed route and keeps the ones below it mounted.

use super::{
    Routes,
    pages::{Listener, Pages, Value, Waiter, waiter},
    parents, report,
};
use crate::{PageKey, PopDecision, PopResult, RouteId, RouteTransition};
use incular_core::{RestorationKey, hot_reload, reactivity::DependencySource};
use incular_widgets::{
    BuildContext, HostRouteInformationProvider, RouteInformation, RouteInformationListener,
    RouteInformationParser, RouteInformationProvider, RouteInformationReportingType,
    RouteInformationSubscription, Router, RouterConfig, RouterDelegate, RouterDelegateListener,
    RouterDelegateSubscription, RouterError, Widget, internal::shared_environment_scope,
};
use serde_json::json;
use std::{
    cell::{Cell, OnceCell, RefCell},
    fmt,
    rc::{Rc, Weak},
};

type Redirect<R> = Rc<dyn Fn(&R) -> Option<R>>;

/// How often a redirect may lead to another one.
const REDIRECTS: usize = 8;

/// Where a saved route keeps the ones below it, if they are not its parents.
const BELOW: &str = "below";

/// Shows the page of a route, over the pages Back returns to.
///
/// ```ignore
/// let router = AppRouter::new(AppRoute::Home, |route, cx| match route {
///     AppRoute::Home => home(cx),
///     AppRoute::Note { id, .. } => note(*id, cx),
///     AppRoute::NotFound { path } => Text::new(format!("No page {path}")).into(),
/// });
/// router.go(AppRoute::Note { id: 3, tab: None });
/// ```
///
/// Put it in the tree as a widget, for example with
/// [`WidgetsApp::router_widget`](incular_widgets::WidgetsApp::router_widget).
/// Pages reach it with [`Self::of`]. Clones are handles to the same router.
///
/// Links that open the app, the system's Back, and in a browser the address
/// bar and history all work without further code. Pages move in and out as
/// [`Self::transition`] says, and stay mounted, with their state, while others
/// cover them. The [`Navigator`](crate::Navigator) that shows them is there for
/// dialogs, and a [`Hero`](incular_widgets::Hero) flies from page to page.
pub struct AppRouter<R: Routes> {
    state: Rc<State<R>>,
    /// Not in the state, which the view owns.
    view: Rc<OnceCell<Widget>>,
}

struct State<R: Routes> {
    redirect: RefCell<Option<Redirect<R>>>,
    address: Address,
    restoration_id: RefCell<Option<RestorationKey>>,
    pages: Pages<R>,
    changes: DependencySource,
    listeners: RefCell<Vec<Weak<dyn Fn()>>>,
}

/// The platform's side: where links come from and the history goes.
struct Address {
    provider: RefCell<Rc<dyn RouteInformationProvider>>,
    /// Holds the browser's address for this router, whatever its provider.
    host: HostRouteInformationProvider,
    /// How the next report changes the history. `None` until something changes.
    step: Cell<Option<RouteInformationReportingType>>,
    reported: RefCell<Option<RouteInformation>>,
    /// A link or address chose the route to start with.
    is_linked: Cell<bool>,
}

impl Address {
    fn new() -> Self {
        let host = HostRouteInformationProvider::new();
        Self {
            provider: RefCell::new(Rc::new(host.clone())),
            host,
            step: Cell::default(),
            reported: RefCell::default(),
            is_linked: Cell::default(),
        }
    }

    fn provider(&self) -> Rc<dyn RouteInformationProvider> {
        self.provider.borrow().clone()
    }

    /// The route that the platform names and the router did not report itself.
    fn link(&self) -> Option<RouteInformation> {
        let provider = self.provider();
        let route = provider.names_route().then(|| provider.value());
        route.filter(|route| self.reported.borrow().as_ref() != Some(route))
    }

    /// The app went elsewhere. One frame makes one report, so the step that
    /// adds an entry counts.
    fn moved(&self, step: RouteInformationReportingType) {
        use RouteInformationReportingType as Step;
        self.step.set(Some(match (self.step.get(), step) {
            (Some(Step::Navigate), _) | (_, Step::Navigate) => Step::Navigate,
            (Some(Step::None), _) | (_, Step::None) => Step::None,
            (_, Step::Neglect) => Step::Neglect,
        }));
    }
}

/// The router's provider: the platform's, with the steps that [`Address`] keeps.
struct Reports<R: Routes>(Rc<State<R>>);

impl<R: Routes> RouteInformationProvider for Reports<R> {
    fn value(&self) -> RouteInformation {
        self.0.address.provider().value()
    }

    fn names_route(&self) -> bool {
        self.0.address.provider().names_route()
    }

    fn accepts_platform_updates(&self) -> bool {
        self.0.address.provider().accepts_platform_updates()
    }

    fn set_platform_route_information(&self, information: RouteInformation) {
        self.0
            .address
            .provider()
            .set_platform_route_information(information);
    }

    fn subscribe(&self, listener: RouteInformationListener) -> RouteInformationSubscription {
        self.0.address.host.reserve();
        self.0.address.provider().subscribe(listener)
    }

    fn router_reports_new_route_information(
        &self,
        information: RouteInformation,
        reporting: RouteInformationReportingType,
    ) -> Result<(), RouterError> {
        let address = &self.0.address;
        let step = address.step.take().unwrap_or_default();
        *address.reported.borrow_mut() = Some(information.clone());
        // Pages may still choose with `Router::navigate` and `neglect`.
        let step = match reporting {
            RouteInformationReportingType::None => step,
            chosen => chosen,
        };
        address
            .provider()
            .router_reports_new_route_information(information, step)
    }
}

impl<R: Routes> AppRouter<R> {
    /// Starts at `initial`, unless a link or the browser's address names
    /// another route, or else saved state does. Create it once, outside the
    /// builders. `page` builds the page of a route, and again when
    /// state it reads changes.
    #[must_use]
    pub fn new(initial: R, page: impl Fn(&R, &BuildContext<'_>) -> Widget + 'static) -> Self {
        let build = move |route: &R, context: &BuildContext<'_>| {
            hot_reload::call(&mut || page(route, context))
        };
        let state = Rc::new(State {
            redirect: RefCell::default(),
            address: Address::new(),
            restoration_id: RefCell::default(),
            pages: Pages::new(Rc::new(build)),
            changes: DependencySource::default(),
            listeners: RefCell::default(),
        });
        let weak = Rc::downgrade(&state);
        state.pages.listen(Rc::new(weak.clone()));
        state.pages.navigator().set_pop_guard(move |route| {
            let state = weak.upgrade();
            if state.is_none_or(|state| state.can_close(route.id)) {
                PopDecision::Allow
            } else {
                PopDecision::Deny
            }
        });
        state.show(with_parents(initial), None);
        Self {
            state,
            view: Rc::default(),
        }
    }

    /// Asks `redirect` before a route is shown, for example to send people who
    /// are not signed in to a sign-in page. `None` shows the route as it is.
    /// Pages below the shown one that it would redirect are left out.
    ///
    /// Call [`Self::refresh`] when its answers change.
    #[must_use]
    pub fn redirect(self, redirect: impl Fn(&R) -> Option<R> + 'static) -> Self {
        *self.state.redirect.borrow_mut() = Some(Rc::new(redirect));
        self.refresh();
        self
    }

    /// How a page moves in over another one, and out again in reverse. `from` is
    /// the route on show before or, for a page that opens below the shown one,
    /// the route under it. Without this a page moves as
    /// [`RouteTransition::platform_default`].
    ///
    /// ```ignore
    /// router.transition(|from, to| match (from, to) {
    ///     (AppRoute::Notes, AppRoute::Note { .. }) => RouteTransition::open_upwards(),
    ///     _ => RouteTransition::None,
    /// })
    /// ```
    ///
    /// Opening several pages at once moves only the one on show. Call it before
    /// the router is in the tree.
    #[must_use]
    pub fn transition(self, transition: impl Fn(&R, &R) -> RouteTransition + 'static) -> Self {
        let pages = &self.state.pages;
        *pages.transition.borrow_mut() = Some(Rc::new(transition));
        pages.choose_transitions();
        self
    }

    /// Uses another source of links and history, for example a
    /// `BrowserRouteInformationProvider` with paths in place of `#` addresses.
    /// Call it before the router is in the tree.
    #[must_use]
    pub fn provider(self, provider: impl RouteInformationProvider) -> Self {
        *self.state.address.provider.borrow_mut() = Rc::new(provider);
        self
    }

    /// Saves the open pages under this key of the surrounding restoration
    /// scope. Call it before the router is in the tree.
    #[must_use]
    pub fn restoration_id(self, id: RestorationKey) -> Self {
        *self.state.restoration_id.borrow_mut() = Some(id);
        self
    }

    /// The router above `context`, for its callbacks too.
    ///
    /// # Panics
    /// If there is none for `R`. See [`Self::maybe_of`].
    #[track_caller]
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> Self {
        Self::maybe_of(context).unwrap_or_else(|| {
            panic!(
                "no AppRouter<{}> above this builder: use the context that the router's pages get, \
                 or a clone of the router",
                std::any::type_name::<R>()
            )
        })
    }

    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<Self> {
        Some((*context.find_shared::<Self>()?).clone())
    }

    /// Goes to `route`. Back then leads to the routes its path starts with:
    /// `/` and `/notes` for `/notes/3`. Pages that are open there already keep
    /// their state.
    pub fn go(&self, route: R) {
        self.state
            .navigate(with_parents(route), RouteInformationReportingType::None);
    }

    /// Opens `route` over the current page, to which Back returns.
    pub fn push(&self, route: R) {
        self.state.push(route, None);
    }

    /// Opens `route` as [`Self::push`] does, and calls `then` with the value
    /// that its page gives to [`Self::pop_with`] once it has closed. The value
    /// is `None` if it closes in another way, such as the system's Back, or if
    /// the redirect leads elsewhere.
    ///
    /// ```ignore
    /// router.push_for_result(AppRoute::PickColor, move |picked: Option<Color>| {
    ///     if let Some(picked) = picked {
    ///         color.set(picked);
    ///     }
    /// });
    /// ```
    pub fn push_for_result<T: 'static>(&self, route: R, then: impl FnOnce(Option<T>) + 'static) {
        self.state.push(route, Some(waiter(then)));
    }

    /// Shows `route` in place of the current page. In a browser it takes over
    /// the history entry too.
    pub fn replace(&self, route: R) {
        let mut stack = self.state.pages.routes();
        stack.pop();
        stack.push(route);
        self.state
            .navigate(stack, RouteInformationReportingType::Neglect);
    }

    /// Closes what is on top: a dialog over the current page, what the page
    /// itself keeps for Back with
    /// [`Navigator::add_local_history_entry`](crate::Navigator::add_local_history_entry),
    /// or the page. A [`PopScope`](incular_widgets::PopScope) there can't keep
    /// it open, but hears of it. Returns false if nothing closes, as for the
    /// only page. A browser gets a new entry for the page below, as from
    /// [`Self::go`].
    pub fn pop(&self) -> bool {
        self.state.pop(None)
    }

    /// Closes what is on top like [`Self::pop`], and gives `value` to the
    /// [`Self::push_for_result`] that opened the page, or to who opened the
    /// dialog. A dialog that was opened for another type stays.
    pub fn pop_with<T: 'static>(&self, value: T) -> bool {
        self.state.pop(Some(Box::new(value)))
    }

    /// Asks the redirect again, for example after signing out.
    pub fn refresh(&self) {
        let stack = self.state.pages.routes();
        self.state
            .navigate(stack, RouteInformationReportingType::None);
    }

    /// The route on show. Builders that read it build again when it changes.
    #[must_use]
    pub fn current(&self) -> R {
        let _ = self.state.changes.track();
        self.state.pages.current()
    }

    /// The open routes, the one on show last. Tracked like [`Self::current`].
    #[must_use]
    pub fn stack(&self) -> Vec<R> {
        let _ = self.state.changes.track();
        self.state.pages.routes()
    }

    /// Whether [`Self::pop`] would close a page. Tracked like [`Self::current`].
    #[must_use]
    pub fn can_pop(&self) -> bool {
        let _ = self.state.changes.track();
        self.state.pages.len() > 1
    }
}

fn with_parents<R: Routes>(route: R) -> Vec<R> {
    let mut stack = parents(&route);
    stack.push(route);
    stack
}

impl<R: Routes> State<R> {
    /// Shows `stack` for the app.
    fn navigate(&self, stack: Vec<R>, step: RouteInformationReportingType) {
        self.navigate_for(stack, step, None);
    }

    /// [`Self::navigate`], with who waits for the page on top.
    fn navigate_for(
        &self,
        stack: Vec<R>,
        step: RouteInformationReportingType,
        waiter: Option<Waiter>,
    ) {
        let before = self.address.step.get();
        self.address.moved(step);
        if !self.show(stack, waiter) {
            self.address.step.set(before);
        }
    }

    fn push(&self, route: R, waiter: Option<Waiter>) {
        let mut stack = self.pages.routes();
        stack.push(route);
        self.navigate_for(stack, RouteInformationReportingType::Navigate, waiter);
    }

    fn pop(&self, value: Option<Value>) -> bool {
        let navigator = self.pages.navigator();
        let top = navigator.with_routes(|routes| routes.next_back().map(|route| route.id));
        top.is_some_and(|top| self.can_close(top))
            && matches!(
                navigator.pop_with_any_result(value),
                PopResult::Popped(_) | PopResult::HandledLocally
            )
    }

    /// Whether the navigator can close something at its top route without
    /// closing the only page.
    fn can_close(&self, top: RouteId) -> bool {
        self.pages.len() > 1
            || self.pages.is_covered()
            || self.pages.navigator().will_handle_pop_internally(top)
    }

    /// Shows `stack`, or what the redirect makes of it. Returns whether that is
    /// a change. `waiter` only waits for the page that it asked for.
    fn show(&self, stack: Vec<R>, waiter: Option<Waiter>) -> bool {
        let asked = waiter.is_some().then(|| stack.last().map(R::to_path));
        let stack = self.admit(stack);
        let is_admitted = asked.is_none_or(|asked| asked == stack.last().map(R::to_path));
        let (waiter, turned_away) = if is_admitted {
            (waiter, None)
        } else {
            (None, waiter)
        };
        self.pages.turn_away(turned_away);
        let changed = self.pages.show(stack, waiter);
        if changed {
            self.changed();
        } else {
            self.pages.answer();
        }
        changed
    }

    fn admit(&self, mut stack: Vec<R>) -> Vec<R> {
        let Some(redirect) = self.redirect.borrow().clone() else {
            return stack;
        };
        // A route that leads to itself stays.
        let target_of =
            |route: &R| redirect(route).filter(|target| target.to_path() != route.to_path());
        let mut route = stack.pop().expect("a stack to show has a route");
        let mut redirected = 0;
        while let Some(target) = target_of(&route) {
            route = target;
            redirected += 1;
            if redirected == REDIRECTS {
                report(format!(
                    "The router's redirect does not come to an end. It is at {:?} after \
                     {REDIRECTS} redirects.",
                    route.to_path()
                ));
                break;
            }
        }
        stack.retain(|below| target_of(below).is_none());
        stack.push(route);
        stack
    }

    fn changed(&self) {
        self.tell_router();
        self.changes.notify();
        self.pages.answer();
    }

    fn tell_router(&self) {
        let listeners: Vec<_> = {
            let mut listeners = self.listeners.borrow_mut();
            listeners.retain(|listener| listener.strong_count() > 0);
            listeners.iter().filter_map(Weak::upgrade).collect()
        };
        for listener in listeners {
            listener();
        }
    }

    /// Shows the platform's `stack`, whose entry it already has. `None` keeps
    /// what is on show.
    fn follow(&self, stack: Option<Vec<R>>) {
        let changed = stack.is_some_and(|stack| self.show(stack, None));
        self.address
            .step
            .set(Some(RouteInformationReportingType::Neglect));
        if !changed {
            // The router would take, and save, the route it was given.
            self.tell_router();
        }
    }
}

impl<R: Routes> Listener for Weak<State<R>> {
    fn left(&self, page: &PageKey) -> bool {
        let Some(state) = self.upgrade() else {
            return false;
        };
        let Some(route) = state.pages.remove(page) else {
            return false;
        };
        state.address.moved(RouteInformationReportingType::None);
        if state.pages.len() == 0 {
            // Something took the last page out of the navigator.
            state.pages.show(vec![route], None);
        }
        true
    }

    fn closed(&self) {
        if let Some(state) = self.upgrade() {
            state.changed();
        }
    }
}

/// Gives the platform's routes to the router, and its own back.
struct Delegate<R: Routes> {
    state: Rc<State<R>>,
    view: OnceCell<Widget>,
}

impl<R: Routes> RouterDelegate<Vec<R>> for Delegate<R> {
    fn build(&self) -> Widget {
        let view = self.view.get_or_init(|| {
            let state = self.state.clone();
            let pages = state.pages.widget();
            let router = AppRouter {
                state: state.clone(),
                view: Rc::default(),
            };
            shared_environment_scope(Rc::new(router), pages)
        });
        view.clone()
    }

    fn current_configuration(&self) -> Option<Vec<R>> {
        Some(self.state.pages.routes())
    }

    fn set_new_route_path(&self, stack: Vec<R>) -> Result<(), RouterError> {
        self.state
            .follow(Some(stack).filter(|stack| !stack.is_empty()));
        Ok(())
    }

    fn set_initial_route_path(&self, stack: Vec<R>) -> Result<(), RouterError> {
        let address = &self.state.address;
        let is_linked = address.link().is_some();
        address.is_linked.set(address.is_linked.get() || is_linked);
        self.state.follow(is_linked.then_some(stack));
        Ok(())
    }

    fn set_restored_route_path(&self, stack: Vec<R>) -> Result<(), RouterError> {
        let address = &self.state.address;
        let link = address.link();
        let link = link.and_then(|link| self.parser().parse_route_information(&link).ok());
        address
            .is_linked
            .set(address.is_linked.get() || link.is_some());
        let stack = link.or_else(|| (!address.is_linked.get()).then_some(stack));
        self.set_new_route_path(stack.unwrap_or_default())
    }

    fn pop_route(&self) -> bool {
        self.state.pages.navigator().handle_mounted_pop_route()
    }

    fn subscribe(&self, listener: RouterDelegateListener) -> RouterDelegateSubscription {
        self.state
            .listeners
            .borrow_mut()
            .push(Rc::downgrade(&listener));
        RouterDelegateSubscription::new(listener)
    }
}

impl<R: Routes> Delegate<R> {
    fn parser(&self) -> Parser<R> {
        Parser(self.state.clone())
    }
}

struct Parser<R: Routes>(Rc<State<R>>);

/// A stack without routes stands for a start that names none.
impl<R: Routes> RouteInformationParser<Vec<R>> for Parser<R> {
    fn parse_route_information(
        &self,
        information: &RouteInformation,
    ) -> Result<Vec<R>, RouterError> {
        let route = match R::from_information(information) {
            Ok(route) => route,
            Err(_)
                if *information == RouteInformation::default()
                    && self.0.address.link().is_none() =>
            {
                return Ok(Vec::new());
            }
            Err(error) => {
                report(format!("No route opens: {error}"));
                return Err(RouterError::Parse(error.to_string()));
            }
        };
        let below = information.state().and_then(|state| state.get(BELOW));
        let Some(below) = below.and_then(serde_json::Value::as_array) else {
            return Ok(with_parents(route));
        };
        // A saved route may be gone from a newer version of the app.
        let mut stack: Vec<R> = below
            .iter()
            .filter_map(|path| R::from_path(path.as_str()?).ok())
            .collect();
        stack.push(route);
        Ok(stack)
    }

    fn restore_route_information(&self, stack: &Vec<R>) -> Result<RouteInformation, RouterError> {
        let paths = |routes: &[R]| routes.iter().map(R::to_path).collect::<Vec<_>>();
        let (route, below) = stack
            .split_last()
            .ok_or_else(|| RouterError::Parse("there is no route".into()))?;
        let below = paths(below);
        let state = (below != paths(&parents(route))).then(|| json!({ BELOW: below }));
        Ok(RouteInformation::with_state(route.to_path(), state))
    }
}

impl<R: Routes> Clone for AppRouter<R> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
            view: self.view.clone(),
        }
    }
}

impl<R: Routes> fmt::Debug for AppRouter<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let stack = self.state.pages.routes();
        f.debug_tuple("AppRouter")
            .field(&stack.iter().map(R::to_path).collect::<Vec<_>>())
            .finish()
    }
}

impl<R: Routes> From<AppRouter<R>> for Widget {
    fn from(router: AppRouter<R>) -> Self {
        // The same widget each time, so a rebuild does not start over.
        let view = router.view.get_or_init(|| {
            let state = router.state.clone();
            let restoration_id = state.restoration_id.borrow().clone();
            let delegate = Delegate {
                state: state.clone(),
                view: OnceCell::new(),
            };
            let config = RouterConfig::try_from_parts(
                Rc::new(delegate),
                Some(Rc::new(Reports(state.clone()))),
                Some(Rc::new(Parser(state))),
            )
            .expect("a provider with a parser");
            let router = Router::from_config(config);
            match restoration_id {
                Some(id) => router.restoration_id(id),
                None => router,
            }
            .into_widget()
        });
        view.clone()
    }
}
