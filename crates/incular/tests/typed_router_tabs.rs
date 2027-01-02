//! `AppRouter::shell`: tabs that keep their pages.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
    rc::Rc,
    time::Duration,
};

use incular::prelude::*;
use incular::time::Instant;
use incular::widgets::{
    RouteInformationListener, RouteInformationProvider, RouteInformationReportingType,
    RouteInformationSubscription, RouterError,
};
use incular_config::Constraints;
use incular_core::RestorationBackend;

#[derive(Clone, Debug, PartialEq, Routes)]
enum AppRoute {
    #[route("/")]
    Home,
    #[route("/notes")]
    Notes,
    #[route("/notes/{id}")]
    Note { id: u64 },
    #[route("/settings")]
    Settings,
    #[route("/settings/{name}")]
    Setting { name: String },
    #[route("/sign-in")]
    SignIn,
    #[route("/notes/{id}/photo")]
    Photo { id: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tab {
    Home,
    Notes,
    Settings,
}

const fn note(id: u64) -> AppRoute {
    AppRoute::Note { id }
}

fn setting(name: &str) -> AppRoute {
    AppRoute::Setting { name: name.into() }
}

fn tab_of(route: &AppRoute) -> Option<Tab> {
    match route {
        AppRoute::Home => Some(Tab::Home),
        AppRoute::Notes | AppRoute::Note { .. } => Some(Tab::Notes),
        AppRoute::Settings | AppRoute::Setting { .. } => Some(Tab::Settings),
        AppRoute::SignIn | AppRoute::Photo { .. } => None,
    }
}

type Mounts = Rc<RefCell<BTreeMap<String, i32>>>;

/// Counts how often a page has mounted, by its path.
fn page(mounts: &Mounts) -> impl Fn(&AppRoute, &PageContext<'_>) -> Widget + 'static {
    let mounts = mounts.clone();
    move |route, _| {
        let (mounts, path) = (mounts.clone(), route.to_path());
        let text = Widget::from(Text::new(path.clone()));
        text.observe_retained_mount(move |mounted| {
            if mounted {
                *mounts.borrow_mut().entry(path.clone()).or_default() += 1;
            }
        })
    }
}

type PageContext<'a> = incular::widgets::BuildContext<'a>;
type Tabs = RouterTabs<AppRoute, Tab>;

/// A router with a shell, which puts its handle into `tabs`.
fn with_shell(
    page: impl Fn(&AppRoute, &PageContext<'_>) -> Widget + 'static,
    handle: &Rc<RefCell<Option<Tabs>>>,
) -> AppRouter<AppRoute> {
    let handle = handle.clone();
    AppRouter::new(AppRoute::Home, page).shell(
        [
            (Tab::Home, AppRoute::Home),
            (Tab::Notes, AppRoute::Notes),
            (Tab::Settings, AppRoute::Settings),
        ],
        tab_of,
        move |tabs, _| {
            *handle.borrow_mut() = Some(tabs.clone());
            tabs.pages()
        },
    )
}

type Reports = Rc<RefCell<Vec<RouteInformationReportingType>>>;

/// Keeps how each report changed the history.
struct Recorded(MemoryRouteInformationProvider, Reports);

impl RouteInformationProvider for Recorded {
    fn value(&self) -> RouteInformation {
        self.0.value()
    }

    fn names_route(&self) -> bool {
        self.0.names_route()
    }

    fn set_platform_route_information(&self, information: RouteInformation) {
        self.0.set_platform_route_information(information);
    }

    fn subscribe(&self, listener: RouteInformationListener) -> RouteInformationSubscription {
        self.0.subscribe(listener)
    }

    fn router_reports_new_route_information(
        &self,
        information: RouteInformation,
        reporting: RouteInformationReportingType,
    ) -> Result<(), RouterError> {
        self.1.borrow_mut().push(reporting);
        self.0
            .router_reports_new_route_information(information, reporting)
    }
}

struct App {
    runtime: Runtime,
    router: AppRouter<AppRoute>,
    provider: MemoryRouteInformationProvider,
    reports: Reports,
    tabs: Rc<RefCell<Option<Tabs>>>,
    mounts: Mounts,
    clock: Instant,
}

impl App {
    fn new(start: &str) -> Self {
        let mounts = Mounts::default();
        Self::with(start, page(&mounts), mounts)
    }

    fn with(
        start: &str,
        page: impl Fn(&AppRoute, &PageContext<'_>) -> Widget + 'static,
        mounts: Mounts,
    ) -> Self {
        let tabs = Rc::default();
        let provider = MemoryRouteInformationProvider::new(start);
        let reports = Reports::default();
        let recorded = Recorded(provider.clone(), reports.clone());
        let router = with_shell(page, &tabs).provider(recorded);
        let app = WidgetsApp::empty()
            .checked_mode_banner(false)
            .router_widget(router.clone());
        let mut app = Self {
            runtime: Runtime::new(app.into()).expect("mounts"),
            router,
            provider,
            reports,
            tabs,
            mounts,
            clock: Instant::now(),
        };
        app.settle();
        app
    }

    fn frame(&mut self) {
        self.clock += Duration::from_millis(16);
        let view = Constraints::tight(Size::new(320., 240.));
        self.runtime
            .run_frame_at(view, self.clock)
            .expect("a frame");
    }

    fn settle(&mut self) {
        self.frame();
        for _ in 0..200 {
            if !self.runtime.frame_requested() {
                return;
            }
            self.frame();
        }
        panic!("frames without an end");
    }

    fn paths(&self) -> Vec<String> {
        self.router.stack().iter().map(AppRoute::to_path).collect()
    }

    fn tab(&self) -> Tab {
        self.tabs.borrow().as_ref().expect("a shell").current()
    }

    fn open(&mut self, tab: Tab) {
        let tabs = self.tabs.borrow().clone().expect("a shell");
        tabs.go(&tab);
        self.settle();
    }

    /// What a screen reader finds.
    fn read(&self) -> Vec<String> {
        let semantics = self.runtime.tree().semantics();
        let mut labels: Vec<_> = semantics
            .iter()
            .filter_map(|(_, node)| node.label.as_deref())
            .filter(|label| label.starts_with('/'))
            .map(str::to_owned)
            .collect();
        labels.sort();
        labels
    }
}

#[test]
fn each_tab_keeps_its_pages() {
    let mut app = App::new("/notes/3");
    assert_eq!(app.paths(), ["/notes", "/notes/3"], "only those of its tab");
    assert_eq!(app.tab(), Tab::Notes);
    app.open(Tab::Settings);
    assert_eq!(app.paths(), ["/settings"]);
    assert_eq!(app.provider.value().location(), "/settings");
    assert_eq!(app.read(), ["/settings"]);
    app.router.push(setting("color"));
    app.settle();

    app.open(Tab::Notes);
    assert_eq!(app.paths(), ["/notes", "/notes/3"]);
    assert_eq!(app.read(), ["/notes/3"]);
    app.open(Tab::Settings);
    assert_eq!(app.paths(), ["/settings", "/settings/color"]);
    assert!(app.mounts.borrow().values().all(|mounts| *mounts == 1));
    assert!(
        !app.mounts.borrow().contains_key("/"),
        "a tab mounts once it is opened"
    );

    // The open tab goes back to its first page.
    app.open(Tab::Settings);
    assert_eq!(app.paths(), ["/settings"]);
    assert_eq!(app.mounts.borrow()["/settings"], 1);
}

#[test]
fn back_stays_in_the_tab() {
    let mut app = App::new("/settings/color");
    app.open(Tab::Notes);
    app.router.push(note(3));
    app.settle();
    assert!(app.runtime.handle_back_button());
    app.settle();
    assert_eq!(app.paths(), ["/notes"]);
    assert!(!app.runtime.framework_handles_back());
    assert!(!app.router.can_pop());
    app.open(Tab::Settings);
    assert_eq!(app.paths(), ["/settings", "/settings/color"]);
}

#[test]
fn go_finds_the_tab_and_push_stays_in_it() {
    let mut app = App::new("/");
    app.router.go(setting("color"));
    app.settle();
    assert_eq!(app.tab(), Tab::Settings);
    assert_eq!(app.paths(), ["/settings", "/settings/color"]);
    app.router.push(note(3));
    app.settle();
    assert_eq!(app.tab(), Tab::Settings);
    assert_eq!(app.router.stack().len(), 3);
    app.router.go(AppRoute::Home);
    app.settle();
    assert_eq!(app.tab(), Tab::Home);
    app.open(Tab::Settings);
    assert_eq!(app.router.current(), note(3));
}

#[test]
fn a_route_without_a_tab_covers_the_shell() {
    let mut app = App::new("/notes/3/photo");
    assert_eq!(app.paths(), ["/notes", "/notes/3", "/notes/3/photo"]);
    assert_eq!(app.read(), ["/notes/3/photo"]);
    let answer = Rc::new(Cell::new(None));
    assert!(app.runtime.handle_back_button());
    app.settle();
    assert_eq!(app.read(), ["/notes/3"]);

    // A value comes back over the shell's edge.
    app.router.push_for_result(AppRoute::Photo { id: 4 }, {
        let answer = answer.clone();
        move |value: Option<u32>| answer.set(value)
    });
    app.settle();
    assert!(app.router.pop_with(5_u32));
    assert_eq!(answer.get(), Some(5));
    app.settle();
    assert_eq!(app.mounts.borrow()["/notes/3"], 1);
}

#[test]
fn a_shell_that_closed_starts_over() {
    let mut app = App::new("/notes/3");
    let signed_in = Rc::new(Cell::new(true));
    let router = app.router.clone().redirect({
        let signed_in = signed_in.clone();
        move |route| {
            let is_open = signed_in.get() || *route == AppRoute::SignIn;
            (!is_open).then_some(AppRoute::SignIn)
        }
    });
    let answer = Rc::new(Cell::new(None));
    app.router.push_for_result(note(4), {
        let answer = answer.clone();
        move |value: Option<u32>| answer.set(Some(value))
    });
    app.open(Tab::Settings);
    signed_in.set(false);
    router.refresh();
    app.settle();
    assert_eq!(app.paths(), ["/sign-in"]);
    assert_eq!(app.read(), ["/sign-in"]);
    assert_eq!(answer.get(), Some(None));
    signed_in.set(true);
    app.router.go(AppRoute::Settings);
    app.settle();
    app.open(Tab::Notes);
    assert_eq!(app.paths(), ["/notes"]);
    assert_eq!(app.mounts.borrow()["/notes"], 2);
}

#[test]
fn a_page_closes_in_a_hidden_tab_once_it_is_not_allowed() {
    let mut app = App::new("/notes/3");
    let denied: Rc<RefCell<Vec<AppRoute>>> = Rc::default();
    let router = app.router.clone().redirect({
        let denied = denied.clone();
        move |route| {
            let is_denied = denied.borrow().contains(route);
            is_denied.then_some(AppRoute::SignIn)
        }
    });
    app.settle();
    let ask = |route| {
        let answer = Rc::new(Cell::new(None));
        router.push_for_result(route, {
            let answer = answer.clone();
            move |value: Option<u32>| answer.set(Some(value))
        });
        answer
    };
    let (fourth, fifth) = (ask(note(4)), ask(note(5)));
    app.open(Tab::Settings);
    let saved = |app: &App| {
        let entry = app.provider.value();
        let tabs = entry.state().and_then(|state| state.get("tabs")?.get("/notes"));
        tabs.map(ToString::to_string).unwrap_or_default()
    };
    assert_eq!(saved(&app), r#"["/notes","/notes/3","/notes/4","/notes/5"]"#);
    app.reports.take();

    // One in the middle: those around it stay.
    denied.borrow_mut().push(note(4));
    router.refresh();
    app.settle();
    assert_eq!(app.paths(), ["/settings"], "the tab on show is allowed");
    assert_eq!(saved(&app), r#"["/notes","/notes/3","/notes/5"]"#);
    assert_eq!((fourth.get(), fifth.get()), (Some(None), None));
    assert_eq!(app.mounts.borrow()["/notes/5"], 1);

    // The whole tab.
    *denied.borrow_mut() = vec![AppRoute::Notes, note(3), note(5)];
    router.refresh();
    app.settle();
    assert_eq!(app.paths(), ["/settings"]);
    assert_eq!(saved(&app), "");
    let neglect = RouteInformationReportingType::Neglect;
    assert_eq!(app.reports.take(), [neglect; 2], "no new history entries");
    assert_eq!(fifth.get(), Some(None));
    denied.borrow_mut().clear();
    app.open(Tab::Notes);
    assert_eq!(app.paths(), ["/notes"]);
    assert_eq!(app.mounts.borrow()["/notes"], 2);
}

#[test]
fn a_value_leaves_with_the_shell() {
    let mut app = App::new("/");
    app.router.go(AppRoute::SignIn);
    app.settle();
    let answer = Rc::new(Cell::new(None));
    app.router.push_for_result(AppRoute::Notes, {
        let answer = answer.clone();
        move |value: Option<u32>| answer.set(value)
    });
    app.settle();
    let open = app.paths();
    assert_eq!(open.last().map(String::as_str), Some("/notes"));
    assert!(app.router.can_pop());
    assert!(app.router.pop_with(5_u32));
    assert_eq!(answer.get(), Some(5));
    assert_eq!(app.paths(), open[..open.len() - 1]);
}

#[test]
fn a_tab_always_has_a_page() {
    let found: Rc<RefCell<HashMap<String, Navigator>>> = Rc::default();
    let page = {
        let found = found.clone();
        move |route: &AppRoute, context: &PageContext<'_>| {
            let navigator = Navigator::maybe_of(context).expect("a navigator");
            found.borrow_mut().insert(route.to_path(), navigator);
            Text::new(route.to_path()).into()
        }
    };
    let mut app = App::with("/", page, Mounts::default());
    app.open(Tab::Notes);
    assert!(!app.router.pop());
    let navigator = found.borrow()["/notes"].clone();
    assert!(navigator.pop().is_none());
    navigator.set_pages([]).expect("no keys");
    assert_eq!(app.paths(), ["/notes"]);
    app.settle();
    assert_eq!(app.read(), ["/notes"]);
}

thread_local! {
    static CLONES: Cell<usize> = const { Cell::new(0) };
}

#[derive(Debug, PartialEq, Routes)]
enum Counted {
    #[route("/{id}")]
    Page { id: u64 },
}

impl Clone for Counted {
    fn clone(&self) -> Self {
        CLONES.set(CLONES.get() + 1);
        let Self::Page { id } = *self;
        Self::Page { id }
    }
}

#[test]
fn reading_the_route_on_show_copies_no_other() {
    let page = |id| Counted::Page { id };
    let plain = AppRouter::new(page(0), |_, _| SizedBox::shrink().into());
    let in_shell = AppRouter::new(page(0), |_, _| SizedBox::shrink().into()).shell(
        [((), page(0))],
        |_| Some(()),
        |tabs, _| tabs.pages(),
    );
    for router in [plain, in_shell] {
        for id in 1..50 {
            router.push(page(id));
        }
        CLONES.set(0);
        for _ in 0..20 {
            assert_eq!(router.current(), page(49));
            assert!(router.can_pop());
        }
        assert_eq!(CLONES.get(), 20);
    }
}

#[test]
fn a_hidden_tab_does_not_animate_or_keep_focus() {
    let nodes: Rc<RefCell<HashMap<String, FocusNode>>> = Rc::default();
    let page = {
        let nodes = nodes.clone();
        move |route: &AppRoute, _: &PageContext<'_>| {
            let mut nodes = nodes.borrow_mut();
            let node = nodes.entry(route.to_path()).or_default().clone();
            let spinner = incular::material::CircularProgressIndicator::new();
            let content: Widget = if *route == AppRoute::Notes {
                spinner.into()
            } else {
                SizedBox::expand().into()
            };
            Focus::new(content).node(node).into()
        }
    };
    let mut app = App::with("/", page, Mounts::default());
    app.router.go(AppRoute::Notes);
    for _ in 0..30 {
        app.frame();
    }
    assert!(app.runtime.frame_requested(), "it turns");
    nodes.borrow()["/notes"].request_focus();
    app.frame();
    assert!(nodes.borrow()["/notes"].has_focus());

    app.tabs
        .borrow()
        .clone()
        .expect("a shell")
        .go(&Tab::Settings);
    app.settle();
    assert!(!nodes.borrow()["/notes"].has_focus());
}

#[derive(Default)]
struct Saved(RefCell<HashMap<Vec<RestorationKey>, serde_json::Value>>);

impl RestorationBackend for Saved {
    fn read_value(&self, path: &[RestorationKey]) -> Option<serde_json::Value> {
        self.0.borrow().get(path).cloned()
    }

    fn write_value(&self, path: &[RestorationKey], value: serde_json::Value) {
        self.0.borrow_mut().insert(path.to_vec(), value);
    }

    fn remove_value(&self, path: &[RestorationKey]) {
        self.0.borrow_mut().remove(path);
    }
}

#[test]
fn every_tab_is_saved() {
    let saved = Rc::new(Saved::default());
    let run = |then: &dyn Fn(&AppRouter<AppRoute>, &Tabs)| {
        let handle = Rc::default();
        let router = with_shell(page(&Mounts::default()), &handle)
            .provider(MemoryRouteInformationProvider::new("/"))
            .restoration_id(RestorationKey::new("pages").expect("a key"));
        let root = UnmanagedRestorationScope::with_scope(
            RestorationScope::root(saved.clone()),
            Widget::from(router.clone()),
        );
        let app = WidgetsApp::empty().home(root);
        let mut runtime = Runtime::new(app.into()).expect("mounts");
        let mut frame = || {
            let view = Constraints::tight(Size::new(320., 240.));
            runtime.run_frame(view).expect("a frame");
        };
        frame();
        let tabs = handle.borrow().clone().expect("a shell");
        then(&router, &tabs);
        frame();
    };
    run(&|router, tabs| {
        router.go(note(3));
        router.push(note(5));
        tabs.go(&Tab::Settings);
    });
    run(&|router, tabs| {
        assert_eq!(router.stack(), [AppRoute::Settings]);
        tabs.go(&Tab::Notes);
        assert_eq!(router.stack(), [AppRoute::Notes, note(3), note(5)]);
    });
}

#[test]
fn history_changes_only_its_own_tab() {
    let mut app = App::new("/notes/3");
    app.open(Tab::Settings);
    let entry = app.provider.value();
    app.open(Tab::Notes);
    app.router.push(note(4));
    app.settle();
    app.provider.set_value(entry);
    app.settle();
    assert_eq!(app.paths(), ["/settings"]);
    app.open(Tab::Notes);
    assert_eq!(app.paths(), ["/notes", "/notes/3", "/notes/4"]);
}

#[test]
fn a_redirect_leads_into_a_tab() {
    let app = App::new("/");
    let router = app.router.clone().redirect(|route| {
        // An address from an older version.
        (*route == setting("colour")).then(|| setting("color"))
    });
    router.push(note(3));
    router.go(setting("colour"));
    assert_eq!(app.paths(), ["/settings", "/settings/color"]);
    assert_eq!(app.tab(), Tab::Settings);
}
