//! `#[derive(Routes)]` and `AppRouter`: paths as an enum, and the pages for it.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use incular::widgets::{
    RouteInformationListener, RouteInformationProvider, RouteInformationReportingType as Reporting,
    RouteInformationSubscription, RouterError,
};
use incular::{prelude::*, widgets::internal::connect_host_history};
use incular_config::Constraints;
use incular_core::RestorationBackend;

#[derive(Clone, Debug, PartialEq, Routes)]
enum AppRoute {
    // First, so that the order does not decide.
    #[route("/{..path}")]
    NotFound { path: String },
    #[route("/")]
    Home,
    #[route("/notes")]
    Notes,
    #[route("/notes/{id}?{tab}&page={page_number}&{tag}#{section}")]
    Note {
        id: u64,
        tab: Option<Tab>,
        page_number: Option<u32>,
        tag: Vec<String>,
        section: Option<String>,
    },
    #[route("/notes/new")]
    NewNote,
    #[route("/find/{0}?{1}")]
    Find(String, bool),
    #[route("/projects/{project}/{..page}?{draft}")]
    Project {
        project: String,
        page: ProjectRoute,
        draft: Option<bool>,
    },
    #[route("/type/{type}")]
    Raw { r#type: i8 },
}

#[derive(Clone, Debug, PartialEq, Routes)]
enum ProjectRoute {
    #[route("/")]
    Overview,
    #[route("/files/{..path}?{line}")]
    File { path: String, line: Option<u32> },
}

#[derive(Clone, Copy, Debug, PartialEq, RouteParam)]
enum Tab {
    Edit,
    LastChanges,
}

fn note(id: u64) -> AppRoute {
    AppRoute::Note {
        id,
        tab: None,
        page_number: None,
        tag: Vec::new(),
        section: None,
    }
}

fn read(path: &str) -> AppRoute {
    AppRoute::from_path(path).expect("a route")
}

fn not_found(path: &str) -> AppRoute {
    AppRoute::NotFound { path: path.into() }
}

#[test]
fn routes_print_paths_that_read_back() {
    let project = |page, draft| AppRoute::Project {
        project: "a b".into(),
        page,
        draft,
    };
    let file = |path: &str, line| ProjectRoute::File {
        path: path.into(),
        line,
    };
    for (route, path) in [
        (AppRoute::Home, "/"),
        (AppRoute::Notes, "/notes"),
        (AppRoute::NewNote, "/notes/new"),
        (note(3), "/notes/3"),
        (
            AppRoute::Note {
                id: 3,
                tab: Some(Tab::LastChanges),
                page_number: Some(2),
                tag: vec!["a&b".into(), "c=d+e".into()],
                section: Some("the end".into()),
            },
            "/notes/3?tab=last-changes&page=2&tag=a%26b&tag=c%3Dd%2Be#the%20end",
        ),
        (
            AppRoute::Find("50% of a/b? ü#".into(), true),
            "/find/50%25%20of%20a%2Fb%3F%20%C3%BC%23?1=true",
        ),
        (project(ProjectRoute::Overview, None), "/projects/a%20b"),
        (
            project(file("src/my file.rs", Some(7)), Some(true)),
            "/projects/a%20b/files/src/my%20file.rs?draft=true&line=7",
        ),
        (AppRoute::Raw { r#type: -1 }, "/type/-1"),
        (not_found("some/where"), "/some/where"),
    ] {
        assert_eq!(route.to_path(), path);
        assert_eq!(read(path), route, "{path}");
        assert_eq!(RouteInformation::from(route).location(), path);
    }
}

#[test]
fn the_closest_route_reads_a_path() {
    assert_eq!(read("/notes/"), AppRoute::Notes);
    assert_eq!(read("notes/3"), note(3));
    assert_eq!(read("/notes/three"), not_found("notes/three"));
    assert_eq!(read("/notes/3/x"), not_found("notes/3/x"));
    assert_eq!(read("/projects/x/y"), not_found("projects/x/y"));
    // Optional values that do not fit are left out, others are needed.
    assert_eq!(read("/notes/3?tab=none&page=x&other=1"), note(3));
    assert_eq!(read("/find/x"), not_found("find/x"));
    assert_eq!(
        read("/find/a+b?1=false"),
        AppRoute::Find("a+b".into(), false)
    );
}

#[test]
fn errors_name_the_routes_there_are() {
    let error = ProjectRoute::from_path("/fils/a").expect_err("a typo");
    assert_eq!(error.given(), "/fils/a");
    assert_eq!(
        error.to_string(),
        r#""/fils/a" is none of "/", "/files/{..path}?{line}""#
    );
    // Not UTF-8.
    assert!(AppRoute::from_path("/%ff").is_err());
    let error = "history".parse::<Tab>().expect_err("no tab");
    assert_eq!(
        error.to_string(),
        r#""history" is none of "edit", "last-changes""#
    );
}

#[test]
fn links_lead_to_routes() {
    let from =
        |uri: &str| AppRoute::from_information(&RouteInformation::from_uri(uri)).expect("a route");
    assert_eq!(from("https://example.com/notes/3"), note(3));
    assert_eq!(from("https://example.com"), AppRoute::Home);
    // As the browser build shows them.
    assert_eq!(from("https://example.com/#/notes/3"), note(3));
    assert_eq!(
        from("https://example.com/app.html#/notes?x=1"),
        AppRoute::Notes
    );
    assert_eq!(from("app://notes/3"), note(3));
    assert_eq!(from("app:///notes/3"), note(3));
    assert_eq!(from("app:notes"), AppRoute::Notes);
    // Escapes stay whole until the route is read.
    assert_eq!(
        from("app://find/a%2Fb%26?1=true"),
        AppRoute::Find("a/b&".into(), true)
    );
}

fn locations(provider: &MemoryRouteInformationProvider) -> Vec<(String, Reporting)> {
    let reports = provider.reports().into_iter();
    reports
        .map(|(route, reporting)| (route.location().to_owned(), reporting))
        .collect()
}

type Log = Rc<RefCell<Vec<String>>>;

struct App {
    runtime: Runtime,
    router: AppRouter<AppRoute>,
    provider: MemoryRouteInformationProvider,
    /// What was mounted (`+`) and unmounted (`-`), by path.
    log: Log,
}

struct Mounted(String, Log);

impl Drop for Mounted {
    fn drop(&mut self) {
        self.1.borrow_mut().push(format!("-{}", self.0));
    }
}

fn logging_router(log: &Log) -> AppRouter<AppRoute> {
    let log = log.clone();
    AppRouter::new(AppRoute::Home, move |route, _| {
        let (path, log) = (route.to_path(), log.clone());
        let mounted: Rc<RefCell<Option<Mounted>>> = Rc::default();
        StatefulBuilder::new(move |_, _| {
            mounted.borrow_mut().get_or_insert_with(|| {
                log.borrow_mut().push(format!("+{path}"));
                Mounted(path.clone(), log.clone())
            });
            SizedBox::expand().into()
        })
        .into()
    })
}

impl App {
    fn new(start: &str) -> Self {
        let log = Log::default();
        Self::with(start, logging_router(&log), log)
    }

    fn with(start: &str, router: AppRouter<AppRoute>, log: Log) -> Self {
        let provider = MemoryRouteInformationProvider::new(start);
        let router = router.provider(provider.clone());
        let app = WidgetsApp::empty().router_widget(router.clone());
        let mut app = Self {
            runtime: Runtime::new(app.into()).expect("mounts"),
            router,
            provider,
            log,
        };
        app.frame();
        app
    }

    fn frame(&mut self) {
        self.runtime
            .run_frame(Constraints::tight(Size::new(320., 240.)))
            .expect("a frame");
    }

    fn paths(&self) -> Vec<String> {
        self.router.stack().iter().map(AppRoute::to_path).collect()
    }

    fn location(&self) -> String {
        self.provider.value().location().to_owned()
    }

    /// The reports since the last call.
    fn reports(&self) -> Vec<(String, Reporting)> {
        let reports = locations(&self.provider);
        self.provider.clear_reports();
        reports
    }
}

#[test]
fn a_link_opens_its_route_over_the_routes_above_it() {
    let mut app = App::new("/notes/3?tab=edit");
    assert_eq!(app.paths(), ["/", "/notes", "/notes/3?tab=edit"]);
    // As a link does that comes later.
    app.provider
        .set_platform_route_information(RouteInformation::from_uri("app://projects/x"));
    app.frame();
    assert_eq!(app.paths(), ["/", "/projects/x"]);
    assert_eq!(app.location(), "/projects/x");
    // `/notes/new` is a route, `/notes/new/x` is not and has it above.
    app.router.go(not_found("notes/new/x"));
    assert_eq!(app.paths(), ["/", "/notes", "/notes/new", "/notes/new/x"]);
}

#[test]
fn the_first_route_shows_unless_a_link_names_another() {
    let log = Log::default();
    let router = logging_router(&log);
    router.go(AppRoute::Notes);
    let app = App::with("/", router.clone(), log.clone());
    assert_eq!(app.paths(), ["/", "/notes"]);
    assert_eq!(app.location(), "/notes");
    drop(app);
    let app = App::with("/%ff", logging_router(&log), log);
    assert_eq!(app.paths(), ["/"]);
}

#[test]
fn pages_stay_mounted_below_others() {
    let mut app = App::new("/");
    app.router.push(note(1));
    app.frame();
    app.router.push(note(2));
    app.frame();
    assert_eq!(app.paths(), ["/", "/notes/1", "/notes/2"]);
    assert_eq!(app.location(), "/notes/2");
    assert_eq!(*app.log.borrow(), ["+/", "+/notes/1", "+/notes/2"]);

    assert!(app.router.pop());
    app.frame();
    assert_eq!(app.location(), "/notes/1");
    assert_eq!(app.log.borrow()[3..], ["-/notes/2"]);

    app.router.go(AppRoute::Home);
    app.frame();
    assert_eq!(app.log.borrow()[4..], ["-/notes/1"]);
    assert!(!app.router.pop());
    assert!(!app.router.can_pop());

    app.router.replace(AppRoute::Notes);
    app.frame();
    assert_eq!(app.paths(), ["/notes"]);
    let (_, reporting) = app.provider.reports().pop().expect("reports");
    assert_eq!(reporting, Reporting::Neglect);
}

#[test]
fn the_systems_back_closes_the_page() {
    let mut app = App::new("/notes/3");
    assert!(app.runtime.framework_handles_back());
    assert!(app.runtime.handle_back_button());
    app.frame();
    assert_eq!(app.paths(), ["/", "/notes"]);
    assert_eq!(app.location(), "/notes");
    assert!(app.runtime.handle_back_button());
    app.frame();
    assert!(!app.runtime.framework_handles_back());
    assert!(!app.runtime.handle_back_button());
}

#[test]
fn history_brings_back_the_pages_below() {
    let mut app = App::new("/");
    app.router.push(AppRoute::NewNote);
    app.router.push(note(3));
    app.frame();
    let entry = app.provider.value();
    app.router.go(AppRoute::Home);
    app.frame();
    assert_eq!(app.provider.value().state(), None);
    // The browser goes back to the entry.
    app.provider.set_value(entry);
    app.frame();
    assert_eq!(app.paths(), ["/", "/notes/new", "/notes/3"]);
}

#[test]
fn a_redirect_guards_every_way_in() {
    let signed_in = Rc::new(Cell::new(false));
    let log = Log::default();
    let router = logging_router(&log).redirect({
        let signed_in = signed_in.clone();
        move |route| {
            let private = !matches!(route, AppRoute::Find(..));
            (private && !signed_in.get()).then(|| AppRoute::Find("sign-in".into(), true))
        }
    });
    let mut app = App::with("/notes/3", router, log);
    let sign_in = ["/find/sign-in?1=true"];
    assert_eq!(app.paths(), sign_in);
    assert_eq!(app.location(), sign_in[0]);
    assert_eq!(*app.log.borrow(), ["+/find/sign-in?1=true"]);

    signed_in.set(true);
    app.router.go(note(3));
    app.frame();
    assert_eq!(app.paths(), ["/", "/notes", "/notes/3"]);
    signed_in.set(false);
    app.router.refresh();
    app.frame();
    assert_eq!(app.paths(), sign_in);
}

#[test]
fn builders_follow_the_route_they_read() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let router = AppRouter::new(AppRoute::Home, {
        let seen = seen.clone();
        move |route, context| {
            if *route != AppRoute::Home {
                return SizedBox::expand().into();
            }
            let router = AppRouter::<AppRoute>::of(context);
            seen.borrow_mut().push(router.current());
            SizedBox::expand().into()
        }
    });
    let mut app = App::with("/", router, Log::default());
    app.router.push(AppRoute::Notes);
    app.frame();
    app.frame();
    assert_eq!(*seen.borrow(), [AppRoute::Home, AppRoute::Notes]);
}

#[test]
fn a_changed_query_keeps_the_page() {
    let builds = Rc::new(RefCell::new(Vec::new()));
    let router = AppRouter::new(AppRoute::Home, {
        let builds = builds.clone();
        move |route, _| {
            builds.borrow_mut().push(route.to_path());
            let page = Widget::from(SizedBox::expand());
            match route {
                AppRoute::Note { id, .. } => page.with_key(format!("note {id}").as_str()),
                _ => page,
            }
        }
    });
    let mut app = App::with("/notes/3", router, Log::default());
    let page = |app: &App| app.runtime.tree().element_with_key(&"note 3".into());
    let mounted = page(&app);
    assert!(mounted.is_some());
    builds.borrow_mut().clear();
    for _ in 0..2 {
        app.router.go(read("/notes/3?tab=edit"));
        app.frame();
        assert_eq!(*builds.borrow(), ["/notes/3?tab=edit"]);
        assert_eq!(page(&app), mounted);
    }
}

#[test]
fn a_dropped_app_drops_its_pages() {
    let log = Log::default();
    let app = App::with("/notes/3", logging_router(&log), log.clone());
    log.borrow_mut().clear();
    drop(app);
    let mut log = log.borrow().clone();
    log.sort();
    assert_eq!(log, ["-/", "-/notes", "-/notes/3"]);
}

/// A page's address and history, as `incular-web` connects them.
#[test]
fn the_first_router_follows_the_host() {
    let mount = |router: &AppRouter<AppRoute>| {
        Runtime::new(WidgetsApp::empty().router_widget(router.clone()).into()).expect("mounts")
    };
    let frame = |runtime: &mut Runtime| {
        runtime
            .run_frame(Constraints::tight(Size::new(320., 240.)))
            .expect("a frame");
    };
    let page = MemoryRouteInformationProvider::new("/notes/3");
    let router = logging_router(&Log::default());
    let mut runtime = mount(&router);
    connect_host_history({
        let page = page.clone();
        move || Rc::new(page.clone())
    });
    frame(&mut runtime);
    assert_eq!(router.current(), note(3));
    assert_eq!(locations(&page), [("/notes/3".into(), Reporting::Neglect)]);

    let second = logging_router(&Log::default());
    let mut other = mount(&second);
    frame(&mut other);
    assert_eq!(second.current(), AppRoute::Home);
    assert_eq!(page.report_count(), 1);

    router.push(AppRoute::Notes);
    frame(&mut runtime);
    assert_eq!(locations(&page)[1], ("/notes".into(), Reporting::Navigate));
    page.set_value("/notes/new");
    frame(&mut runtime);
    assert_eq!(router.current(), AppRoute::NewNote);
}

#[test]
fn only_the_app_adds_history_entries() {
    let signed_in = Rc::new(Cell::new(false));
    let log = Log::default();
    let sign_in = || AppRoute::Find("sign-in".into(), true);
    let router = logging_router(&log).redirect({
        let signed_in = signed_in.clone();
        move |route| {
            if matches!(route, AppRoute::Find(..)) == signed_in.get() {
                Some(if signed_in.get() {
                    AppRoute::Home
                } else {
                    sign_in()
                })
            } else {
                // Leads to itself, which is no redirect.
                Some(route.clone())
            }
        }
    });
    let mut app = App::with("/", router, log);
    let sign_in = sign_in().to_path();
    assert_eq!(app.reports(), [(sign_in.clone(), Reporting::Neglect)]);
    signed_in.set(true);
    app.router.go(note(3));
    app.frame();
    assert_eq!(app.paths(), ["/", "/notes", "/notes/3"]);
    assert_eq!(app.reports(), [("/notes/3".into(), Reporting::None)]);

    // The browser's Back, to entries that show another address.
    for (entry, shown) in [
        (sign_in.as_str(), "/"),
        (sign_in.as_str(), "/"),
        ("/notes/", "/notes"),
        ("/notes/3?utm=x", "/notes/3"),
    ] {
        app.provider.set_value(entry);
        app.frame();
        assert_eq!(
            app.reports(),
            [(shown.into(), Reporting::Neglect)],
            "{entry}"
        );
    }
    // The app goes on before the entry is corrected.
    app.provider.set_value(sign_in.as_str());
    app.router.go(AppRoute::NewNote);
    app.frame();
    assert_eq!(app.reports(), [("/notes/new".into(), Reporting::None)]);
}

#[test]
fn each_push_adds_an_entry() {
    let mut app = App::new("/");
    app.reports();
    for _ in 0..2 {
        app.router.push(note(3));
        app.frame();
        assert_eq!(app.reports(), [("/notes/3".into(), Reporting::Navigate)]);
    }
    assert_eq!(app.paths(), ["/", "/notes/3", "/notes/3"]);

    app.router.push(AppRoute::NewNote);
    app.router.replace(note(4));
    app.frame();
    assert_eq!(app.reports(), [("/notes/4".into(), Reporting::Navigate)]);
    app.router.go(AppRoute::Home);
    app.router.replace(AppRoute::Notes);
    app.frame();
    assert_eq!(app.reports(), [("/notes".into(), Reporting::None)]);
    // Nothing moved, so the next one still replaces.
    app.router.go(AppRoute::Notes);
    app.router.go(AppRoute::Notes);
    app.frame();
    app.reports();
    app.router.go(AppRoute::Notes);
    app.router.replace(note(5));
    app.frame();
    assert_eq!(app.reports(), [("/notes/5".into(), Reporting::Neglect)]);
}

fn mount(widget: impl Into<Widget>) -> Runtime {
    let mut runtime = Runtime::new(WidgetsApp::empty().home(widget).into()).expect("mounts");
    frame(&mut runtime);
    runtime
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(320., 240.)))
        .expect("a frame");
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
fn a_link_goes_before_saved_pages() {
    let saved = Rc::new(Saved::default());
    let id = || RestorationKey::new("pages").expect("a key");
    // Returns what is open, after `then`.
    let run = |first: AppRoute, start: &str, then: &dyn Fn(&AppRouter<AppRoute>)| {
        let router = AppRouter::new(first, |_, _| SizedBox::expand().into())
            .provider(MemoryRouteInformationProvider::new(start))
            .restoration_id(id());
        let mut runtime = mount(UnmanagedRestorationScope::with_scope(
            RestorationScope::root(saved.clone()),
            Widget::from(router.clone()),
        ));
        then(&router);
        frame(&mut runtime);
        router.current().to_path()
    };
    let stay = |_: &AppRouter<AppRoute>| {};
    // The first route is saved, not the `/` that named none.
    assert_eq!(run(AppRoute::Notes, "/", &stay), "/notes");
    assert_eq!(run(AppRoute::NewNote, "/", &stay), "/notes");
    assert_eq!(
        run(AppRoute::Home, "/", &|router| router.push(note(3))),
        "/notes/3"
    );
    assert_eq!(run(AppRoute::Home, "/", &stay), "/notes/3");
    assert_eq!(run(AppRoute::Home, "/projects/x", &stay), "/projects/x");
    // What the link opened is saved in turn.
    assert_eq!(run(AppRoute::Home, "/", &stay), "/projects/x");
}

/// A browser's address, where `#/` names a route and no fragment does not.
#[derive(Clone)]
struct Page(MemoryRouteInformationProvider);

impl RouteInformationProvider for Page {
    fn value(&self) -> RouteInformation {
        self.0.value()
    }

    fn names_route(&self) -> bool {
        true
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
        reporting: Reporting,
    ) -> Result<(), RouterError> {
        self.0
            .router_reports_new_route_information(information, reporting)
    }
}

#[test]
fn a_reload_at_the_root_stays_there() {
    let page = Page(MemoryRouteInformationProvider::root());
    connect_host_history({
        let page = page.clone();
        move || Rc::new(page.clone())
    });
    let router = AppRouter::new(AppRoute::Notes, |_, _| SizedBox::expand().into());
    let mut runtime = mount(router.clone());
    assert_eq!(router.current(), AppRoute::Home);
    // Mounted anew, it keeps what the app opened meanwhile.
    router.go(note(3));
    frame(&mut runtime);
    drop(runtime);
    router.go(AppRoute::NewNote);
    let _runtime = mount(router.clone());
    assert_eq!(router.current(), AppRoute::NewNote);
}

#[test]
fn a_router_in_a_page_leaves_the_address_alone() {
    let page = MemoryRouteInformationProvider::new("/notes/3");
    connect_host_history({
        let page = page.clone();
        move || Rc::new(page.clone())
    });
    let paths = MemoryRouteInformationProvider::new("/projects/x");
    for own_provider in [false, true] {
        page.clear_reports();
        // Made first, but it mounts inside the other one.
        let inner = AppRouter::new(AppRoute::Home, |_, _| SizedBox::expand().into());
        let outer = AppRouter::new(AppRoute::Home, {
            let inner = inner.clone();
            move |_, _| inner.clone().into()
        });
        let outer = if own_provider {
            outer.provider(paths.clone())
        } else {
            outer
        };
        let mut runtime = mount(outer.clone());
        inner.go(AppRoute::Notes);
        frame(&mut runtime);
        assert_eq!(inner.current(), AppRoute::Notes);
        if own_provider {
            assert_eq!(outer.current().to_path(), "/projects/x");
            assert_eq!(page.report_count(), 0);
        } else {
            assert_eq!(outer.current(), note(3));
            assert_eq!(locations(&page), [("/notes/3".into(), Reporting::Neglect)]);
        }
    }
}

#[test]
#[should_panic(expected = "no AppRouter<")]
fn a_missing_router_says_what_to_do() {
    let router = AppRouter::new(AppRoute::Home, |_, context| {
        let _missing = AppRouter::<ProjectRoute>::of(context);
        SizedBox::expand().into()
    });
    App::with("/", router, Log::default());
}
