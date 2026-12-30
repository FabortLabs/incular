//! Shows the page of a typed route and keeps the ones below it mounted.

use super::{Routes, parents};
use incular_core::{
    FlutterError, FlutterErrorDetails, RestorationKey, hot_reload, reactivity::DependencySource,
};
use incular_widgets::{
    BuildContext, Builder, HostRouteInformationProvider, NavigationNotificationKind,
    NavigationNotificationSubscription, RouteInformation, RouteInformationListener,
    RouteInformationParser, RouteInformationProvider, RouteInformationReportingType,
    RouteInformationSubscription, Router, RouterConfig, RouterDelegate, RouterDelegateListener,
    RouterDelegateSubscription, RouterError, Widget, WidgetsAppController,
    internal::shared_environment_scope,
};
use serde_json::{Value, json};
use std::{
    cell::{Cell, OnceCell, RefCell},
    fmt,
    rc::{Rc, Weak},
};

type PageBuilder<R> = Rc<dyn Fn(&R, &BuildContext<'_>) -> Widget>;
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
/// bar and history all work without further code. Pages stay mounted, with
/// their state, while others cover them.
pub struct AppRouter<R: Routes> {
    state: Rc<State<R>>,
    /// Not in the state, which the view owns.
    view: Rc<OnceCell<Widget>>,
}

struct State<R: Routes> {
    build: PageBuilder<R>,
    redirect: RefCell<Option<Redirect<R>>>,
    address: Address,
    restoration_id: RefCell<Option<RestorationKey>>,
    /// The pages from the bottom up. Mounted by `pages`, in the same order.
    stack: RefCell<Vec<R>>,
    pages: WidgetsAppController,
    pops: OnceCell<NavigationNotificationSubscription>,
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
        let state = Rc::new(State {
            build: Rc::new(move |route, context| hot_reload::call(&mut || page(route, context))),
            redirect: RefCell::default(),
            address: Address::new(),
            restoration_id: RefCell::default(),
            stack: RefCell::default(),
            pages: WidgetsAppController::new(),
            pops: OnceCell::new(),
            changes: DependencySource::default(),
            listeners: RefCell::default(),
        });
        // The system's Back pops the mounted page by itself.
        let weak = Rc::downgrade(&state);
        let pops = state.pages.on_navigation_notification(move |event| {
            if event.kind == NavigationNotificationKind::BackHandled
                && let Some(state) = weak.upgrade()
            {
                let depth = state.pages.route_stack().len();
                state.stack.borrow_mut().truncate(depth);
                state.address.moved(RouteInformationReportingType::None);
                state.changed();
            }
        });
        let _ = state.pops.set(pops);
        state.show(with_parents(initial));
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
        let mut stack = self.state.stack.borrow().clone();
        stack.push(route);
        self.state
            .navigate(stack, RouteInformationReportingType::Navigate);
    }

    /// Shows `route` in place of the current page. In a browser it takes over
    /// the history entry too.
    pub fn replace(&self, route: R) {
        let mut stack = self.state.stack.borrow().clone();
        stack.pop();
        stack.push(route);
        self.state
            .navigate(stack, RouteInformationReportingType::Neglect);
    }

    /// Closes the current page, whatever a `PopScope` in it says. Returns false
    /// if it is the only one. A browser gets a new entry for the page below, as
    /// from [`Self::go`].
    pub fn pop(&self) -> bool {
        let mut stack = self.state.stack.borrow().clone();
        if stack.len() < 2 {
            return false;
        }
        stack.pop();
        self.state
            .navigate(stack, RouteInformationReportingType::None);
        true
    }

    /// Asks the redirect again, for example after signing out.
    pub fn refresh(&self) {
        let stack = self.state.stack.borrow().clone();
        self.state
            .navigate(stack, RouteInformationReportingType::None);
    }

    /// The route on show. Builders that read it build again when it changes.
    #[must_use]
    pub fn current(&self) -> R {
        let _ = self.state.changes.track();
        let stack = self.state.stack.borrow();
        stack.last().expect("the stack is never empty").clone()
    }

    /// The open routes, the one on show last. Tracked like [`Self::current`].
    #[must_use]
    pub fn stack(&self) -> Vec<R> {
        let _ = self.state.changes.track();
        self.state.stack.borrow().clone()
    }

    /// Whether [`Self::pop`] would close a page. Tracked like [`Self::current`].
    #[must_use]
    pub fn can_pop(&self) -> bool {
        let _ = self.state.changes.track();
        self.state.stack.borrow().len() > 1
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
        let before = self.address.step.get();
        self.address.moved(step);
        if !self.show(stack) {
            self.address.step.set(before);
        }
    }

    /// Shows `stack`, or what the redirect makes of it. Returns whether that is
    /// a change.
    fn show(&self, stack: Vec<R>) -> bool {
        let stack = self.admit(stack);
        let pages = stack.iter().map(|route| {
            let (build, page) = (self.build.clone(), route.clone());
            let page = Builder::new(move |context| build(&page, context));
            (RouteInformation::new(route.to_path()), page.into())
        });
        let changed = self.pages.set_stack(pages);
        let previous = self.stack.replace(stack);
        // Dropping an application's route may use the router.
        drop(previous);
        if changed {
            self.changed();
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
        let changed = stack.is_some_and(|stack| self.show(stack));
        self.address
            .step
            .set(Some(RouteInformationReportingType::Neglect));
        if !changed {
            // The router would take, and save, the route it was given.
            self.tell_router();
        }
    }
}

fn report(message: String) {
    if cfg!(debug_assertions) {
        FlutterError::report_error(&FlutterErrorDetails::new(message).library("navigation"));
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
            let pages = state.pages.clone().into_widget();
            let router = AppRouter {
                state: state.clone(),
                view: Rc::default(),
            };
            shared_environment_scope(Rc::new(router), pages)
        });
        view.clone()
    }

    fn current_configuration(&self) -> Option<Vec<R>> {
        Some(self.state.stack.borrow().clone())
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
        self.state.pages.dispatch_back()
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
        let Some(below) = below.and_then(Value::as_array) else {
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
        let stack = self.state.stack.borrow();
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
