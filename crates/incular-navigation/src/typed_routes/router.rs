//! Shows the page of a typed route and keeps the ones below it mounted.

use super::{
    Routes,
    pages::{Content, Pages, Shared, Value, Waiter, waiter},
    parents, report,
    shell::{RouterTabs, Shell, Tabs},
};
use crate::{Navigator, PopResult, RouteTransition};
use incular_core::{RestorationKey, hot_reload, reactivity::DependencySource};
use incular_widgets::{
    BuildContext, HostRouteInformationProvider, RouteInformation, RouteInformationListener,
    RouteInformationParser, RouteInformationProvider, RouteInformationReportingType,
    RouteInformationSubscription, Router, RouterConfig, RouterDelegate, RouterDelegateListener,
    RouterDelegateSubscription, RouterError, Widget, internal::shared_environment_scope,
};
use serde_json::{Value as Json, json};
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

/// Where a saved route keeps the pages of tabs that are not on show, by the
/// path that each tab starts with.
const TABS: &str = "tabs";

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
    shared: Rc<Shared<R>>,
    /// The pages around the shell, and the shell itself. All pages without one.
    pages: Rc<Pages<R>>,
    shell: RefCell<Option<Rc<Shell<R>>>>,
    tabs: RefCell<Option<Rc<Tabs<R>>>>,
    /// Saved pages of tabs, for the next shell that opens.
    saved: RefCell<Parked<R>>,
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
        let shared = Shared::new(Rc::new(build));
        let state = Rc::new(State {
            redirect: RefCell::default(),
            address: Address::new(),
            restoration_id: RefCell::default(),
            pages: Pages::new(&shared),
            shared,
            shell: RefCell::default(),
            tabs: RefCell::default(),
            saved: RefCell::default(),
            changes: DependencySource::default(),
            listeners: RefCell::default(),
        });
        // The navigator closes a page first.
        let weak = Rc::downgrade(&state);
        let closed = move || {
            if let Some(state) = weak.upgrade() {
                if state.pages.shell().is_none() {
                    state.close_shell();
                }
                state.address.moved(RouteInformationReportingType::None);
                state.changed();
            }
        };
        *state.shared.closed.borrow_mut() = Some(Rc::new(closed));
        state.show(state.with_parents(initial), None);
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
        *self.state.shared.transition.borrow_mut() = Some(Rc::new(transition));
        self.state.reopen(self.state.routes());
        self
    }

    /// Puts the routes of `tabs` in a shell, such as a bar with the tabs, where
    /// each tab keeps its pages while another one shows. Every tab has the route
    /// that it starts with.
    ///
    /// `tab_of` says where a route belongs. A route without a tab covers the
    /// shell. `shell` builds the shell around [`RouterTabs::pages`].
    ///
    /// ```ignore
    /// router.shell(
    ///     [(Tab::Notes, AppRoute::Notes), (Tab::Settings, AppRoute::Settings)],
    ///     |route| match route {
    ///         AppRoute::Notes | AppRoute::Note { .. } => Some(Tab::Notes),
    ///         AppRoute::Settings => Some(Tab::Settings),
    ///         AppRoute::SignIn => None,
    ///     },
    ///     |tabs, context| Column::new([tabs.pages(), bar(tabs, context)]).into(),
    /// )
    /// ```
    ///
    /// [`Self::go`] shows the tab of its route, [`Self::push`] stays in the
    /// one on show. Call it before the router is in the tree.
    #[must_use]
    pub fn shell<T: Clone + PartialEq + 'static>(
        self,
        tabs: impl IntoIterator<Item = (T, R)>,
        tab_of: impl Fn(&R) -> Option<T> + 'static,
        shell: impl Fn(&RouterTabs<R, T>, &BuildContext<'_>) -> Widget + 'static,
    ) -> Self {
        let shell = Shell::new(tabs, tab_of, shell);
        *self.state.shell.borrow_mut() = Some(Rc::new(shell));
        let route = self.state.current();
        self.state.reopen(self.state.with_parents(route));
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
        let stack = self.state.with_parents(route);
        self.state
            .navigate(stack, RouteInformationReportingType::None);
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
        let mut stack = self.state.routes();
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

    /// Asks the redirect again, for example after signing out. In tabs that are
    /// not on show, pages that it would redirect close.
    pub fn refresh(&self) {
        self.state.refresh();
    }

    /// The route on show. Builders that read it build again when it changes.
    #[must_use]
    pub fn current(&self) -> R {
        self.track();
        self.state.current()
    }

    /// The open routes, the one on show last. Tracked like [`Self::current`].
    #[must_use]
    pub fn stack(&self) -> Vec<R> {
        self.track();
        self.state.routes()
    }

    /// Whether [`Self::pop`] would close a page. Tracked like [`Self::current`].
    #[must_use]
    pub fn can_pop(&self) -> bool {
        self.track();
        self.state.len() > 1
    }

    /// Lets a builder follow what is open.
    pub(super) fn track(&self) {
        let _ = self.state.changes.track();
    }

    /// For [`RouterTabs::go`].
    pub(super) fn go_tab(&self, tab: usize) {
        let state = &self.state;
        let shell = state.shell.borrow().clone();
        let tabs = state.tabs.borrow().clone();
        let (Some(shell), Some(tabs)) = (shell, tabs) else {
            return;
        };
        let parked = tabs.parked().into_iter().find(|(parked, _)| *parked == tab);
        let routes = parked.map_or_else(|| vec![shell.first(tab)], |(_, routes)| routes);
        let mut stack = state.routes();
        if let Some((start, ..)) = shell.part_of(&stack) {
            stack.truncate(start);
        }
        stack.extend(routes);
        state.navigate(stack, RouteInformationReportingType::None);
    }
}

impl<R: Routes> State<R> {
    /// The open routes from the bottom up.
    fn routes(&self) -> Vec<R> {
        let mut routes = self.pages.routes();
        if let (Some(place), Some(tabs)) = (self.pages.shell(), &*self.tabs.borrow()) {
            routes.splice(place..place, tabs.current().routes());
        }
        routes
    }

    fn len(&self) -> usize {
        let shell = self.pages.shell().and(self.tabs.borrow().clone());
        let in_shell = shell.map(|tabs| tabs.current().len());
        self.pages.len() - usize::from(in_shell.is_some()) + in_shell.unwrap_or_default()
    }

    fn current(&self) -> R {
        self.top(Pages::current).expect("a page is always open")
    }

    /// The pages that hold the one on show.
    fn top<T>(&self, act: impl FnOnce(&Pages<R>) -> T) -> T {
        let tabs = self.tabs.borrow().clone();
        match tabs.filter(|_| self.pages.shows_shell()) {
            Some(tabs) => act(tabs.current()),
            None => act(&self.pages),
        }
    }

    /// The navigator with a dialog, or another route that is not the router's,
    /// above the page on show.
    fn covered(&self) -> Option<Navigator> {
        let covered = |pages: &Pages<R>| pages.is_covered().then(|| pages.navigator().clone());
        covered(&self.pages).or_else(|| self.top(covered))
    }

    /// `route` over those its path starts with. A shell has those of one tab.
    fn with_parents(&self, route: R) -> Vec<R> {
        let mut stack = parents(&route);
        stack.push(route);
        if let Some(shell) = &*self.shell.borrow()
            && let Some(tab) = stack.iter().rev().find_map(|route| shell.tab_of(route))
        {
            stack.retain(|route| shell.tab_of(route).is_none_or(|other| other == tab));
        }
        stack
    }

    /// Shows `stack` with new pages, before they are in a tree.
    fn reopen(&self, stack: Vec<R>) {
        self.forget();
        self.show(stack, None);
    }

    fn forget(&self) {
        self.close_shell();
        self.pages.show(Vec::new(), None);
    }

    /// Shows what a link or saved state starts with, or what is open already.
    fn start(&self, stack: Option<Vec<R>>) {
        let stack = stack.filter(|stack| !stack.is_empty());
        if stack.is_some() && self.tabs.borrow().is_some() {
            // Nobody has seen the first route, so its tab is not open.
            self.forget();
        }
        self.follow(stack);
    }

    /// The shell on its way out keeps its pages, and a new one starts over.
    fn close_shell(&self) {
        let tabs = self.tabs.take();
        if let Some(tabs) = tabs {
            tabs.give_up();
        }
    }

    /// Shows `stack` in the shell and around it. Returns whether that is a
    /// change. `waiter` waits for the page on top.
    fn open(&self, mut stack: Vec<R>, waiter: Option<Waiter>) -> bool {
        let saved = self.saved.take();
        let shell = self.shell.borrow().clone();
        let part = shell.and_then(|shell| Some((shell.part_of(&stack)?, shell)));
        let Some(((start, end, tab), shell)) = part else {
            self.close_shell();
            return self
                .pages
                .show(stack.into_iter().map(Content::Route).collect(), waiter);
        };
        let above = stack.split_off(end);
        let inside = stack.split_off(start);
        let last = inside.last().expect("a route with a tab").clone();
        let tabs = self.tabs.borrow().clone();
        let tabs = tabs.unwrap_or_else(|| {
            let tabs = shell.open(&self.shared);
            *self.tabs.borrow_mut() = Some(tabs.clone());
            tabs
        });
        let (inner, outer) = if above.is_empty() {
            (waiter, None)
        } else {
            (None, waiter)
        };
        let mut changed = tabs.show(tab, inside, inner);
        for (parked, mut routes) in saved {
            routes.retain(|route| self.redirected(route).is_none());
            changed |= parked != tab && !routes.is_empty() && tabs.fill(parked, routes, None);
        }
        let around = stack.into_iter().map(Content::Route);
        let around = around.chain([Content::Shell(last, shell.widget(&tabs))]);
        let around = around.chain(above.into_iter().map(Content::Route));
        self.pages.show(around.collect(), outer) || changed
    }

    /// Where the redirect sends `route`, unless that is to itself.
    fn redirected(&self, route: &R) -> Option<R> {
        let redirect = self.redirect.borrow().clone()?;
        redirect(route).filter(|target| target.to_path() != route.to_path())
    }

    /// Shows `stack` for the app. Returns whether that is a change.
    fn navigate(&self, stack: Vec<R>, step: RouteInformationReportingType) -> bool {
        self.navigate_for(stack, step, None)
    }

    /// [`Self::navigate`], with who waits for the page on top.
    fn navigate_for(
        &self,
        stack: Vec<R>,
        step: RouteInformationReportingType,
        waiter: Option<Waiter>,
    ) -> bool {
        let before = self.address.step.get();
        self.address.moved(step);
        let changed = self.show(stack, waiter);
        if !changed {
            self.address.step.set(before);
        }
        changed
    }

    fn push(&self, route: R, waiter: Option<Waiter>) {
        let mut stack = self.routes();
        stack.push(route);
        self.navigate_for(stack, RouteInformationReportingType::Navigate, waiter);
    }

    fn pop(&self, mut value: Option<Value>) -> bool {
        let covered = self.covered();
        let closes = || self.top(|pages| pages.can_close().then(|| pages.navigator().clone()));
        let navigator = covered.or_else(closes).or_else(|| {
            // The last page in a shell goes with it.
            (self.pages.shows_shell() && self.pages.can_close()).then(|| {
                self.top(|pages| pages.give(value.take()));
                self.pages.navigator().clone()
            })
        });
        navigator.is_some_and(|navigator| {
            matches!(
                navigator.pop_with_any_result(value),
                PopResult::Popped(_) | PopResult::HandledLocally
            )
        })
    }

    fn refresh(&self) {
        let tabs = self.tabs.borrow().clone();
        let mut closed = false;
        if let Some(tabs) = tabs {
            for (tab, mut routes) in tabs.parked() {
                let before = routes.len();
                routes.retain(|route| self.redirected(route).is_none());
                closed |= routes.len() < before && tabs.fill(tab, routes, None);
            }
        }
        let changed = self.navigate(self.routes(), RouteInformationReportingType::None);
        if closed && !changed {
            // Only what is saved with the history entry changes.
            self.address.moved(RouteInformationReportingType::Neglect);
            self.changed();
        }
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
        self.shared.turn_away(turned_away);
        let changed = self.open(stack, waiter);
        if changed {
            self.changed();
        } else {
            self.shared.answer();
        }
        changed
    }

    fn admit(&self, mut stack: Vec<R>) -> Vec<R> {
        if self.redirect.borrow().is_none() {
            return stack;
        }
        let mut route = stack.pop().expect("a stack to show has a route");
        let mut redirected = 0;
        while let Some(target) = self.redirected(&route) {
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
        stack.retain(|below| self.redirected(below).is_none());
        stack.push(route);
        stack
    }

    fn changed(&self) {
        self.tell_router();
        self.changes.notify();
        self.shared.answer();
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

/// Gives the platform's routes to the router, and its own back.
struct Delegate<R: Routes> {
    state: Rc<State<R>>,
    view: OnceCell<Widget>,
}

impl<R: Routes> RouterDelegate<Open<R>> for Delegate<R> {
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

    fn current_configuration(&self) -> Option<Open<R>> {
        let tabs = self.state.tabs.borrow().clone();
        Some(Open {
            stack: self.state.routes(),
            parked: tabs.map(|tabs| tabs.parked()).unwrap_or_default(),
        })
    }

    fn set_new_route_path(&self, open: Open<R>) -> Result<(), RouterError> {
        // The other tabs stay as they are, not as they were.
        self.state
            .follow(Some(open.stack).filter(|stack| !stack.is_empty()));
        Ok(())
    }

    fn set_initial_route_path(&self, open: Open<R>) -> Result<(), RouterError> {
        let address = &self.state.address;
        let is_linked = address.link().is_some();
        address.is_linked.set(address.is_linked.get() || is_linked);
        self.state.start(is_linked.then_some(open.stack));
        Ok(())
    }

    fn set_restored_route_path(&self, open: Open<R>) -> Result<(), RouterError> {
        let address = &self.state.address;
        let link = address.link();
        let link = link.and_then(|link| self.parser().parse_route_information(&link).ok());
        address
            .is_linked
            .set(address.is_linked.get() || link.is_some());
        let open = link.or_else(|| (!address.is_linked.get()).then_some(open));
        let mut open = open.unwrap_or_default();
        *self.state.saved.borrow_mut() = std::mem::take(&mut open.parked);
        self.state.start(Some(open.stack));
        Ok(())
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

/// The routes of tabs that are not on show, by the tab's place.
type Parked<R> = Vec<(usize, Vec<R>)>;

/// What is open, with the routes up to the one on show. None of them stands for
/// a start that names none.
struct Open<R> {
    stack: Vec<R>,
    parked: Parked<R>,
}

impl<R> Default for Open<R> {
    fn default() -> Self {
        Self {
            stack: Vec::new(),
            parked: Vec::new(),
        }
    }
}

struct Parser<R: Routes>(Rc<State<R>>);

/// A saved route may be gone from a newer version of the app.
fn known_routes<R: Routes>(paths: &Json) -> Option<Vec<R>> {
    let paths = paths.as_array()?.iter();
    Some(
        paths
            .filter_map(|path| R::from_path(path.as_str()?).ok())
            .collect(),
    )
}

fn paths_of<R: Routes>(routes: &[R]) -> Vec<String> {
    routes.iter().map(R::to_path).collect()
}

impl<R: Routes> RouteInformationParser<Open<R>> for Parser<R> {
    fn parse_route_information(
        &self,
        information: &RouteInformation,
    ) -> Result<Open<R>, RouterError> {
        let route = match R::from_information(information) {
            Ok(route) => route,
            Err(_)
                if *information == RouteInformation::default()
                    && self.0.address.link().is_none() =>
            {
                return Ok(Open::default());
            }
            Err(error) => {
                report(format!("No route opens: {error}"));
                return Err(RouterError::Parse(error.to_string()));
            }
        };
        let saved = |name| information.state().and_then(|state| state.get(name));
        let stack = match saved(BELOW).and_then(known_routes) {
            Some(mut stack) => {
                stack.push(route);
                stack
            }
            None => self.0.with_parents(route),
        };
        let shell = self.0.shell.borrow().clone();
        let tabs = saved(TABS).and_then(Json::as_object);
        let parked = shell.zip(tabs).map(|(shell, tabs)| {
            let tabs = tabs.iter();
            tabs.filter_map(|(path, routes)| Some((shell.tab_at(path)?, known_routes(routes)?)))
                .collect()
        });
        Ok(Open {
            stack,
            parked: parked.unwrap_or_default(),
        })
    }

    fn restore_route_information(&self, open: &Open<R>) -> Result<RouteInformation, RouterError> {
        let (route, below) = open
            .stack
            .split_last()
            .ok_or_else(|| RouterError::Parse("there is no route".into()))?;
        let mut state = serde_json::Map::new();
        let mut parents = self.0.with_parents(route.clone());
        parents.pop();
        let below = paths_of(below);
        if below != paths_of(&parents) {
            state.insert(BELOW.into(), json!(below));
        }
        if let Some(shell) = &*self.0.shell.borrow()
            && !open.parked.is_empty()
        {
            let parked = open.parked.iter();
            let tabs: serde_json::Map<_, _> = parked
                .map(|(tab, routes)| (shell.first(*tab).to_path(), json!(paths_of(routes))))
                .collect();
            state.insert(TABS.into(), tabs.into());
        }
        let state = (!state.is_empty()).then_some(Json::Object(state));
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
        let stack = self.state.routes();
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
