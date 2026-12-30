//! `#[derive(Routes)]` and `AppRouter`: paths as an enum, and the pages for it.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular::{prelude::*, widgets::internal::connect_host_history};
use incular_config::Constraints;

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
    assert_eq!(from("app://notes/3"), note(3));
    assert_eq!(from("app:///notes/3"), note(3));
    assert_eq!(from("app:notes"), AppRoute::Notes);
    // Escapes stay whole until the route is read.
    assert_eq!(
        from("app://find/a%2Fb%26?1=true"),
        AppRoute::Find("a/b&".into(), true)
    );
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
    assert_eq!(reporting, RouteInformationReportingType::Neglect);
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
    let reports = |page: &MemoryRouteInformationProvider| -> Vec<_> {
        let reports = page.reports().into_iter();
        reports
            .map(|(route, reporting)| (route.location().to_owned(), reporting))
            .collect()
    };
    use RouteInformationReportingType as Reporting;
    assert_eq!(reports(&page), [("/notes/3".into(), Reporting::Neglect)]);

    let second = logging_router(&Log::default());
    let mut other = mount(&second);
    frame(&mut other);
    assert_eq!(second.current(), AppRoute::Home);
    assert_eq!(page.report_count(), 1);

    router.push(AppRoute::Notes);
    frame(&mut runtime);
    assert_eq!(reports(&page)[1], ("/notes".into(), Reporting::None));
    page.set_value("/notes/new");
    frame(&mut runtime);
    assert_eq!(router.current(), AppRoute::NewNote);
}
