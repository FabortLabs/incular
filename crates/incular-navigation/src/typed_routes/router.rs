//! Shows the page of a typed route and keeps the ones below it mounted.

use super::{RouteError, Routes, parents};
use incular_core::{
    FlutterError, FlutterErrorDetails, RestorationKey, hot_reload, reactivity::DependencySource,
};
use incular_widgets::{
    BuildContext, Builder, HostRouteInformationProvider, NavigationNotificationKind,
    NavigationNotificationSubscription, RouteInformation, RouteInformationParser,
    RouteInformationProvider, Router, RouterConfig, RouterDelegate, RouterDelegateListener,
    RouterDelegateSubscription, RouterError, RouterHistory, Widget, WidgetsAppController,
    internal::shared_environment_scope,
};
use serde_json::{Value, json};
use std::{
    cell::{OnceCell, RefCell},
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
    provider: RefCell<Rc<dyn RouteInformationProvider>>,
    restoration_id: RefCell<Option<RestorationKey>>,
    /// The pages from the bottom up. Mounted by `pages`, in the same order.
    stack: RefCell<Vec<R>>,
    pages: WidgetsAppController,
    pops: OnceCell<NavigationNotificationSubscription>,
    history: RefCell<Option<RouterHistory>>,
    changes: DependencySource,
    listeners: RefCell<Vec<Weak<dyn Fn()>>>,
}

impl<R: Routes> AppRouter<R> {
    /// Starts at `initial`, unless a link, the browser's address or saved state
    /// names another route. `page` builds the page of a route, and again when
    /// state it reads changes.
    #[must_use]
    pub fn new(initial: R, page: impl Fn(&R, &BuildContext<'_>) -> Widget + 'static) -> Self {
        let state = Rc::new(State {
            build: Rc::new(move |route, context| hot_reload::call(&mut || page(route, context))),
            redirect: RefCell::default(),
            provider: RefCell::new(Rc::new(HostRouteInformationProvider::new())),
            restoration_id: RefCell::default(),
            stack: RefCell::default(),
            pages: WidgetsAppController::new(),
            pops: OnceCell::new(),
            history: RefCell::default(),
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
        *self.state.provider.borrow_mut() = Rc::new(provider);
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
            std::panic::panic_any(FlutterError::new(format!(
                "There is no AppRouter<{}> above this widget.\n\
                 Use the context that the router's page builder gets.",
                std::any::type_name::<R>()
            )))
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
        self.state.show(with_parents(route));
    }

    /// Opens `route` over the current page, to which Back returns.
    pub fn push(&self, route: R) {
        let mut stack = self.state.stack.borrow().clone();
        stack.push(route);
        self.state.show(stack);
    }

    /// Shows `route` in place of the current page. In a browser it takes over
    /// the history entry too.
    pub fn replace(&self, route: R) {
        let mut stack = self.state.stack.borrow().clone();
        stack.pop();
        stack.push(route);
        let history = self.state.history.borrow().clone();
        match history {
            Some(history) => history.neglect(|| self.state.show(stack)),
            None => self.state.show(stack),
        }
    }

    /// Closes the current page, whatever a `PopScope` in it says. Returns false
    /// if it is the only one.
    pub fn pop(&self) -> bool {
        let mut stack = self.state.stack.borrow().clone();
        if stack.len() < 2 {
            return false;
        }
        stack.pop();
        self.state.show(stack);
        true
    }

    /// Asks the redirect again, for example after signing out.
    pub fn refresh(&self) {
        let stack = self.state.stack.borrow().clone();
        self.state.show(stack);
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
    /// Shows `stack`, or what the redirect makes of it.
    fn show(&self, stack: Vec<R>) {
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
    }

    fn admit(&self, mut stack: Vec<R>) -> Vec<R> {
        let Some(redirect) = self.redirect.borrow().clone() else {
            return stack;
        };
        let mut route = stack.pop().expect("a stack to show has a route");
        let mut redirected = 0;
        while let Some(target) = redirect(&route) {
            let same = target.to_path() == route.to_path();
            route = target;
            if same {
                break;
            }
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
        stack.retain(|below| redirect(below).is_none());
        stack.push(route);
        stack
    }

    fn changed(&self) {
        let listeners: Vec<_> = {
            let mut listeners = self.listeners.borrow_mut();
            listeners.retain(|listener| listener.strong_count() > 0);
            listeners.iter().filter_map(Weak::upgrade).collect()
        };
        for listener in listeners {
            listener();
        }
        self.changes.notify();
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
            let content = Builder::new(move |context| {
                *state.history.borrow_mut() = Router::<Vec<R>>::maybe_history_of(context);
                pages.clone()
            });
            shared_environment_scope(Rc::new(router), content.into())
        });
        view.clone()
    }

    fn current_configuration(&self) -> Option<Vec<R>> {
        Some(self.state.stack.borrow().clone())
    }

    fn set_new_route_path(&self, stack: Vec<R>) -> Result<(), RouterError> {
        self.state.show(stack);
        Ok(())
    }

    fn set_initial_route_path(&self, stack: Vec<R>) -> Result<(), RouterError> {
        // A host that names no route starts at `/`.
        if stack.last().is_some_and(|route| route.to_path() != "/") {
            self.state.show(stack);
        }
        Ok(())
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

struct Parser;

impl<R: Routes> RouteInformationParser<Vec<R>> for Parser {
    fn parse_route_information(
        &self,
        information: &RouteInformation,
    ) -> Result<Vec<R>, RouterError> {
        let route = R::from_information(information).map_err(|error: RouteError| {
            report(format!("No route opens: {error}"));
            RouterError::Parse(error.to_string())
        })?;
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
            let provider = state.provider.borrow().clone();
            let restoration_id = state.restoration_id.borrow().clone();
            let delegate = Delegate {
                state,
                view: OnceCell::new(),
            };
            let config = RouterConfig::try_from_parts(
                Rc::new(delegate),
                Some(provider),
                Some(Rc::new(Parser)),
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
