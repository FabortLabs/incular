//! `Query`: server data that is loaded once, shared, kept and refreshed.

use std::{
    cell::{Cell, RefCell},
    future::Future,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use futures_channel::oneshot;
use incular::{
    foundation::{FlutterError, FlutterErrorDetails},
    network::{self, Kind, Status},
    platform::AppLifecycleState,
    prelude::*,
    widgets::{BuildContext as WidgetContext, Builder},
};

type Todos = Vec<String>;
type Reply<T> = Result<T, String>;
type Request<T> = (String, oneshot::Sender<Reply<T>>);

/// Answers when the test says so. A request counts once a loader is called.
struct Server<T>(Arc<Mutex<Requests<T>>>);

/// The names since the last look, and the requests without an answer.
type Requests<T> = (Vec<String>, Vec<Request<T>>);

impl<T> Clone for Server<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Send + 'static> Server<T> {
    fn new() -> Self {
        Self(Arc::default())
    }

    fn call(&self, name: &str) -> impl Future<Output = Reply<T>> + Send + use<T> {
        let (name, (sender, receiver)) = (name.to_owned(), oneshot::channel());
        let mut state = self.0.lock().unwrap();
        state.0.push(name.clone());
        state.1.push((name, sender));
        async move { receiver.await.expect("the test answers") }
    }

    /// The requests since the last look.
    fn calls(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap().0)
    }

    /// Answers the latest request: a replaced one ends a little later.
    fn answer(&self, name: &str, reply: Reply<T>) {
        let mut state = self.0.lock().unwrap();
        let index = state
            .1
            .iter()
            .rposition(|(pending, sender)| pending == name && !sender.is_canceled())
            .unwrap_or_else(|| panic!("nobody waits for {name}"));
        assert!(state.1.remove(index).1.send(reply).is_ok());
    }

    /// Whether someone still waits for an answer.
    fn is_waiting(&self, name: &str) -> bool {
        let state = self.0.lock().unwrap();
        state
            .1
            .iter()
            .any(|(pending, sender)| pending == name && !sender.is_canceled())
    }
}

impl Server<Todos> {
    fn todos(&self) -> Query<Todos, String> {
        let server = self.clone();
        Query::new("todos", move || server.call("todos")).retries(0)
    }

    fn page(&self, page: u32) -> Query<Todos, String> {
        let server = self.clone();
        Query::new(("todos", page), move || {
            server.call(&format!("page {page}"))
        })
        .retries(0)
    }
}

fn todos<const N: usize>(names: [&str; N]) -> Todos {
    names.map(str::to_owned).to_vec()
}

/// What a builder saw: the data or a word for its absence.
fn text(handle: &QueryHandle<Todos, String>) -> String {
    match handle.state() {
        QueryState::Loading => "loading".into(),
        QueryState::Ready(todos) => todos.join(","),
        QueryState::Error(error) => format!("failed: {error}"),
    }
}

/// Counts builds of a widget, and keeps what the last one saw.
#[derive(Clone, Default)]
struct Probe(Rc<(Cell<u32>, RefCell<String>)>);

impl Probe {
    fn builder(&self, read: impl Fn(&WidgetContext<'_>) -> String + 'static) -> Widget {
        let probe = self.clone();
        Builder::new(move |context| {
            probe.0.0.set(probe.0.0.get() + 1);
            let seen = read(context);
            probe.0.1.replace(seen);
            SizedBox::new().into()
        })
        .into()
    }

    /// Watches `query` and shows its state.
    fn watch(&self, query: Query<Todos, String>) -> Widget {
        self.builder(move |context| text(&query.watch(context)))
    }

    fn builds(&self) -> u32 {
        self.0.0.get()
    }

    fn seen(&self) -> String {
        self.0.1.borrow().clone()
    }
}

struct App(Application);

impl App {
    fn new(cache: &QueryCache, root: impl Fn() -> Vec<Widget> + 'static) -> Self {
        let cache = cache.clone();
        let app = Application::new(move |_| cache.provide(Column::new(root())));
        let mut app = Self(app.expect("application"));
        app.frames();
        app
    }

    /// Enough frames for a change made in a build to reach other builders.
    fn frames(&mut self) {
        for _ in 0..3 {
            self.0.process_runtime_work();
            let window = self.0.primary_window();
            let view = Constraints::tight(Size::new(100., 100.));
            self.0
                .run_window_frame_at(window, view, Instant::now())
                .expect("frame");
        }
    }

    #[track_caller]
    fn until(&mut self, done: impl Fn() -> bool) {
        let start = Instant::now();
        loop {
            self.frames();
            if done() {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "timed out");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[track_caller]
    fn until_seen(&mut self, probe: &Probe, text: &str) {
        let start = Instant::now();
        while probe.seen() != text {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "expected {text:?}, saw {:?}",
                probe.seen()
            );
            std::thread::sleep(Duration::from_millis(1));
            self.frames();
        }
    }
}

#[test]
fn builders_share_one_load_and_equal_data_does_not_rebuild_them() {
    let (server, cache) = (Server::new(), QueryCache::new());
    let (first, second) = (Probe::default(), Probe::default());
    let mut app = App::new(&cache, {
        let (server, first, second) = (server.clone(), first.clone(), second.clone());
        move || vec![first.watch(server.todos()), second.watch(server.todos())]
    });
    assert_eq!(
        (first.seen(), second.seen()),
        ("loading".into(), "loading".into())
    );
    assert_eq!(server.calls(), ["todos"]);

    server.answer("todos", Ok(todos(["tea"])));
    app.until_seen(&first, "tea");
    assert_eq!(second.seen(), "tea");
    assert_eq!((first.builds(), second.builds()), (2, 2));

    let handle = cache.entry(&server.todos());
    handle.refetch();
    assert!(handle.is_fetching());
    server.answer("todos", Ok(todos(["tea"])));
    app.until(|| !handle.is_fetching());
    assert_eq!((first.builds(), second.builds()), (2, 2));

    handle.refetch();
    server.answer("todos", Ok(todos(["milk"])));
    app.until_seen(&second, "milk");
    assert_eq!((first.builds(), second.builds()), (3, 3));
}

#[test]
fn data_stays_when_loading_it_again_fails() {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    let mut app = App::new(&cache, {
        let (server, probe) = (server.clone(), probe.clone());
        move || {
            let query = server.todos();
            vec![probe.builder(move |context| {
                let todos = query.watch(context);
                format!(
                    "{} {:?}",
                    text(&todos),
                    todos.error().map(|error| error.to_string())
                )
            })]
        }
    });
    server.answer("todos", Ok(todos(["tea"])));
    app.until_seen(&probe, "tea None");
    cache.entry(&server.todos()).refetch();
    server.answer("todos", Err("offline".into()));
    app.until_seen(&probe, "tea Some(\"offline\")");
    cache.entry(&server.todos()).refetch();
    server.answer("todos", Ok(todos(["tea"])));
    app.until_seen(&probe, "tea None");
}

#[test]
fn a_failed_load_is_retried_with_a_growing_delay_and_then_reported() {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    let query = {
        let retry = |error: &String| error != "not found";
        let query = server.todos().retries(2).retry_if(retry);
        query.retry_delay(Duration::from_millis(20))
    };
    let mut app = App::new(&cache, {
        let (query, probe) = (query.clone(), probe.clone());
        move || vec![probe.watch(query.clone())]
    });
    let start = Instant::now();
    for _ in 0..2 {
        server.answer("todos", Err("offline".into()));
        app.until(|| server.is_waiting("todos"));
        assert_eq!(probe.seen(), "loading");
    }
    assert!(start.elapsed() >= Duration::from_millis(20 + 40));
    server.answer("todos", Err("offline".into()));
    app.until_seen(&probe, "failed: offline");
    assert_eq!(server.calls().len(), 3);

    // Building again does not load again, but the button does.
    app.frames();
    assert!(server.calls().is_empty());
    cache.entry(&query).refetch();
    app.until_seen(&probe, "loading");
    server.answer("todos", Err("not found".into()));
    app.until_seen(&probe, "failed: not found");
    assert_eq!(server.calls().len(), 1);
}

#[test]
fn a_panic_is_an_error_that_is_not_retried() {
    let (cache, probe, calls) = (QueryCache::new(), Probe::default(), Rc::new(Cell::new(0)));
    let query = Query::<Todos, String>::new("todos", {
        let calls = calls.clone();
        move || {
            calls.set(calls.get() + 1);
            async { panic!("expected by the test") }
        }
    });
    let mut app = App::new(&cache, {
        let (query, probe) = (query.clone(), probe.clone());
        move || vec![probe.watch(query.clone())]
    });
    app.until_seen(&probe, "failed: the operation panicked");
    let error = cache.entry(&query).error();
    assert!(matches!(error, Some(QueryError::Panicked)));
    assert_eq!(calls.get(), 1);
}

/// `extra` signals are read too: a builder that reads many keeps them in
/// another way.
fn a_rebuild_is_no_reason_to_load(extra: usize) {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    let tick = Signal::new(0);
    let more = (0..extra).map(Signal::new).collect::<Vec<_>>();
    let shown = Signal::new(false);
    let mut app = App::new(&cache, {
        let (server, probe) = (server.clone(), probe.clone());
        let (tick, shown) = (tick.clone(), shown.clone());
        move || {
            let query = server.todos().stale_after(Duration::ZERO);
            let (tick, more, again) = (tick.clone(), more.clone(), query.clone());
            let first = probe.builder(move |context| {
                for signal in &more {
                    signal.get();
                }
                let todos = query.watch(context);
                format!("{} {} {}", text(&todos), todos.is_fetching(), tick.get())
            });
            let second = shown.get().then(|| Probe::default().watch(again));
            std::iter::once(first).chain(second).collect()
        }
    });
    server.answer("todos", Ok(todos(["tea"])));
    app.until_seen(&probe, "tea false 0");
    assert_eq!(server.calls().len(), 1);
    for count in 1..4 {
        tick.set(count);
        app.until_seen(&probe, &format!("tea false {count}"));
    }
    assert!(server.calls().is_empty(), "{extra} more signals");

    shown.set(true);
    app.until_seen(&probe, "tea true 3");
    assert_eq!(server.calls().len(), 1);
    server.answer("todos", Ok(todos(["tea"])));
    app.until_seen(&probe, "tea false 3");
    assert!(server.calls().is_empty());
}

#[test]
fn a_new_watcher_loads_stale_data_and_a_rebuild_does_not() {
    a_rebuild_is_no_reason_to_load(0);
}

#[test]
fn a_rebuild_of_a_builder_that_reads_much_does_not_load_either() {
    a_rebuild_is_no_reason_to_load(50);
}

#[test]
fn fresh_data_is_shown_to_a_new_watcher_without_a_load() {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    let page = Signal::new(1);
    let mut app = App::new(&cache, {
        let (server, probe, page) = (server.clone(), probe.clone(), page.clone());
        move || {
            let (server, page) = (server.clone(), page.clone());
            vec![probe.builder(move |context| text(&server.page(page.get()).watch(context)))]
        }
    });
    server.answer("page 1", Ok(todos(["one"])));
    app.until_seen(&probe, "one");
    page.set(2);
    app.until_seen(&probe, "loading");
    server.answer("page 2", Ok(todos(["two"])));
    app.until_seen(&probe, "two");
    page.set(1);
    app.until_seen(&probe, "one");
    assert_eq!(server.calls(), ["page 1", "page 2"]);
}

#[test]
fn invalidate_loads_what_is_watched_now_and_the_rest_when_it_is() {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    let page = Signal::new(1);
    let mut app = App::new(&cache, {
        let (server, probe, page) = (server.clone(), probe.clone(), page.clone());
        move || {
            let (server, page) = (server.clone(), page.clone());
            vec![probe.builder(move |context| text(&server.page(page.get()).watch(context)))]
        }
    });
    server.answer("page 1", Ok(todos(["one"])));
    app.until_seen(&probe, "one");
    page.set(12);
    app.until(|| server.is_waiting("page 12"));
    server.answer("page 12", Ok(todos(["twelve"])));
    app.until_seen(&probe, "twelve");
    server.calls();

    cache.invalidate("todo");
    cache.invalidate(("todos", 2));
    assert!(
        server.calls().is_empty(),
        "part of a name or number is no prefix"
    );
    cache.invalidate(("todos", 1));
    assert!(server.calls().is_empty(), "nobody watches page 1");
    cache.invalidate("todos");
    assert_eq!(server.calls(), ["page 12"]);
    // A load that started before the change may bring the old state.
    cache.invalidate("todos");
    assert_eq!(server.calls(), ["page 12"]);
    server.answer("page 12", Ok(todos(["dozen"])));
    app.until_seen(&probe, "dozen");

    page.set(1);
    app.until_seen(&probe, "one");
    assert_eq!(server.calls(), ["page 1"]);
    server.answer("page 1", Ok(todos(["uno"])));
    app.until_seen(&probe, "uno");
}

#[test]
fn returning_to_the_app_loads_stale_data_that_is_watched() {
    for (stale_after, loads) in [(Duration::ZERO, 1), (Duration::MAX, 0)] {
        let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
        let page = Signal::new(1);
        let mut app = App::new(&cache, {
            let (server, probe, page) = (server.clone(), probe.clone(), page.clone());
            move || {
                let (server, page) = (server.clone(), page.clone());
                vec![probe.builder(move |context| {
                    let query = server.page(page.get()).stale_after(stale_after);
                    text(&query.watch(context))
                })]
            }
        });
        app.0.handle_app_lifecycle(AppLifecycleState::Resumed);
        server.answer("page 1", Ok(todos(["one"])));
        app.until_seen(&probe, "one");
        page.set(2);
        app.until_seen(&probe, "loading");
        server.answer("page 2", Ok(todos(["two"])));
        app.until_seen(&probe, "two");
        assert_eq!(server.calls().len(), 2);

        app.0.handle_app_lifecycle(AppLifecycleState::Paused);
        assert!(server.calls().is_empty());
        app.0.handle_app_lifecycle(AppLifecycleState::Resumed);
        assert_eq!(server.calls(), vec!["page 2"; loads]);
        if loads == 1 {
            server.answer("page 2", Ok(todos(["zwei"])));
            app.until_seen(&probe, "zwei");
        }
        // Hosts repeat the state they are in.
        app.0.handle_app_lifecycle(AppLifecycleState::Resumed);
        assert!(server.calls().is_empty());
    }
}

#[test]
fn a_network_that_is_back_loads_what_is_stale_or_failed() {
    let wifi = Status::online(Some(Kind::Wifi), None);
    let network = network::fake_status(wifi);
    let (server, cache) = (Server::new(), QueryCache::new());
    let (fresh, failed) = (Probe::default(), Probe::default());
    let mut app = App::new(&cache, {
        let (server, fresh, failed) = (server.clone(), fresh.clone(), failed.clone());
        move || {
            // Longer than this test takes.
            let page = server.page(1).retry_delay(Duration::from_hours(1));
            vec![fresh.watch(server.todos()), failed.watch(page)]
        }
    });
    server.answer("todos", Ok(todos(["tea"])));
    app.until_seen(&fresh, "tea");
    for _ in 0..2 {
        network.set(Status::offline());
        server.answer("page 1", Err("offline".into()));
        app.until_seen(&failed, "failed: offline");
        server.calls();
        app.frames();
        assert!(server.calls().is_empty());
        network.set(wifi);
        app.until(|| server.is_waiting("page 1"));
        assert_eq!(server.calls(), ["page 1"], "the other one is not stale");
    }
    server.answer("page 1", Ok(todos(["one"])));
    app.until_seen(&failed, "one");
    // Another kind of network brings nothing new.
    network.set(Status::online(Some(Kind::Mobile), None));
    app.frames();
    assert!(server.calls().is_empty());
}

#[test]
fn the_previous_page_stays_until_the_next_one_is_there() {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    let page = Signal::new(1);
    let mut app = App::new(&cache, {
        let (server, probe, page) = (server.clone(), probe.clone(), page.clone());
        move || {
            let (server, page) = (server.clone(), page.clone());
            vec![probe.builder(move |context| {
                let todos = server.page(page.get()).keep_previous().watch(context);
                format!("{} {}", text(&todos), todos.is_previous())
            })]
        }
    });
    assert_eq!(probe.seen(), "loading false");
    server.answer("page 1", Ok(todos(["one"])));
    app.until_seen(&probe, "one false");
    // Two turns at once: the first page still stands in for the third.
    page.set(2);
    app.until_seen(&probe, "one true");
    page.set(3);
    app.frames();
    assert_eq!(probe.seen(), "one true");
    server.answer("page 3", Ok(todos(["three"])));
    app.until_seen(&probe, "three false");
    page.set(4);
    app.until_seen(&probe, "three true");
    server.answer("page 4", Err("offline".into()));
    app.until_seen(&probe, "failed: offline false");
}

#[test]
fn a_paged_list_grows_and_loads_again_as_a_whole() {
    type Items = (Vec<u32>, Option<u32>);
    let (server, cache, probe) = (Server::<Items>::new(), QueryCache::new(), Probe::default());
    let query = {
        let server = server.clone();
        let load = move |cursor: Option<u32>| server.call(&format!("{cursor:?}"));
        Query::paged("feed", load).retries(0)
    };
    let mut app = App::new(&cache, {
        let (query, probe) = (query.clone(), probe.clone());
        move || {
            let query = query.clone();
            vec![
                probe.builder(move |context| match query.watch(context).data() {
                    Some(items) => format!(
                        "{:?} {}",
                        items.iter().collect::<Vec<_>>(),
                        items.has_more()
                    ),
                    None => "loading".into(),
                }),
            ]
        }
    });
    let feed = cache.entry(&query);
    feed.load_more();
    app.until(|| server.is_waiting("None"));
    server.answer("None", Ok((vec![1, 2], Some(3))));
    app.until_seen(&probe, "[1, 2] true");
    feed.load_more();
    feed.load_more();
    assert_eq!(server.calls(), ["None", "Some(3)"]);
    server.answer("Some(3)", Err("offline".into()));
    app.until(|| feed.error().is_some());
    assert_eq!(probe.seen(), "[1, 2] true");
    feed.retry();
    server.answer("Some(3)", Ok((vec![3], None)));
    app.until_seen(&probe, "[1, 2, 3] false");
    let items = feed.data().unwrap();
    assert_eq!(
        (items.len(), items.get(2), items.get(3)),
        (3, Some(&3), None)
    );
    server.calls();
    feed.load_more();
    assert!(server.calls().is_empty(), "there is no more");

    feed.refetch();
    app.until(|| server.is_waiting("None"));
    server.answer("None", Ok((vec![0, 1], Some(2))));
    app.until(|| server.is_waiting("Some(2)"));
    assert_eq!(probe.seen(), "[1, 2, 3] false");
    server.answer("Some(2)", Ok((vec![2], Some(3))));
    app.until_seen(&probe, "[0, 1, 2] true");

    feed.update(|items| {
        items
            .pages_mut()
            .for_each(|page| page.retain(|item| *item != 1))
    });
    app.until_seen(&probe, "[0, 2] true");
}

#[test]
fn a_change_shows_at_once_and_only_a_refused_one_disappears() {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    let saves = Server::<()>::new();
    let mut app = App::new(&cache, {
        let (server, probe) = (server.clone(), probe.clone());
        move || vec![probe.watch(server.todos())]
    });
    server.answer("todos", Ok(todos(["tea"])));
    app.until_seen(&probe, "tea");
    let results = Rc::new(RefCell::new(Vec::new()));
    let list = cache.entry(&server.todos());
    // A load from before the change must not undo it.
    list.refetch();
    for name in ["milk", "jam"] {
        let results = results.clone();
        list.optimistic(
            move |todos| todos.push(name.into()),
            saves.call(name),
            move |result| {
                let result = result.map_err(|error| error.to_string());
                results.borrow_mut().push((name, result));
            },
        );
    }
    app.until_seen(&probe, "tea,milk,jam");
    app.until(|| !server.is_waiting("todos"));
    server.calls();

    saves.answer("milk", Err("too much".into()));
    app.until_seen(&probe, "tea,jam");
    cache.invalidate("todos");
    assert!(server.calls().is_empty(), "jam is not saved yet");
    saves.answer("jam", Ok(()));
    app.until(|| server.is_waiting("todos"));
    assert_eq!(probe.seen(), "tea,jam");
    assert_eq!(server.calls().len(), 1);
    server.answer("todos", Ok(todos(["tea", "Jam"])));
    app.until_seen(&probe, "tea,Jam");
    assert_eq!(
        *results.borrow(),
        [("milk", Err("too much".to_owned())), ("jam", Ok(()))]
    );
}

#[test]
fn set_and_update_change_the_cache_without_a_load() {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    let mut app = App::new(&cache, {
        let (server, probe) = (server.clone(), probe.clone());
        move || vec![probe.watch(server.todos())]
    });
    let list = cache.entry(&server.todos());
    assert!(!list.update(|todos| todos.clear()), "nothing is loaded yet");
    list.set(todos(["tea"]));
    app.until_seen(&probe, "tea");
    assert!(!list.is_fetching());
    app.until(|| !server.is_waiting("todos"));
    assert!(list.update(|todos| todos.push("milk".into())));
    app.until_seen(&probe, "tea,milk");
    assert_eq!(server.calls().len(), 1);
}

#[test]
fn clear_forgets_everything() {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    let mut app = App::new(&cache, {
        let (server, probe) = (server.clone(), probe.clone());
        move || vec![probe.watch(server.todos())]
    });
    server.answer("todos", Ok(todos(["secret"])));
    app.until_seen(&probe, "secret");
    cache.entry(&server.page(1)).set(todos(["other"]));
    assert_eq!(format!("{cache:?}"), "QueryCache(2 entries)");
    cache.clear();
    assert_eq!(format!("{cache:?}"), "QueryCache(1 entries)");
    app.until_seen(&probe, "loading");
    server.answer("todos", Ok(todos(["public"])));
    app.until_seen(&probe, "public");
}

#[test]
fn data_nobody_uses_is_dropped_after_a_while() {
    let (server, cache) = (Server::new(), QueryCache::new());
    let short = |page| server.page(page).keep_for(Duration::ZERO);
    let held = cache.entry(&short(1));
    held.set(todos(["one"]));
    cache.entry(&short(2)).set(todos(["two"]));
    cache.entry(&server.page(3)).set(todos(["three"]));
    assert_eq!(format!("{cache:?}"), "QueryCache(3 entries)");
    // Time counts from the first look that finds the data unused.
    let _ = cache.entry(&short(4));
    let _ = cache.entry(&short(5));
    assert!(cache.entry(&short(2)).data().is_none());
    assert!(cache.entry(&server.page(3)).data().is_some());
    assert_eq!(cache.entry(&short(1)).data(), held.data());
}

#[test]
fn a_load_before_the_first_build_starts_with_it() {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    cache.entry(&server.todos()).load();
    let mut app = App::new(&cache, {
        let (server, probe) = (server.clone(), probe.clone());
        move || vec![probe.watch(server.todos())]
    });
    assert_eq!(server.calls().len(), 1);
    server.answer("todos", Ok(todos(["tea"])));
    app.until_seen(&probe, "tea");
}

#[test]
fn loads_end_with_the_cache_and_a_cache_outlives_an_application() {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    let build = {
        let (server, probe) = (server.clone(), probe.clone());
        move || vec![probe.watch(server.todos())]
    };
    let app = App::new(&cache, build.clone());
    assert!(server.is_waiting("todos"));
    drop(app);
    cache.entry(&server.todos()).refetch();

    server.calls();
    let mut app = App::new(&cache, build);
    assert_eq!(server.calls().len(), 1);
    server.answer("todos", Ok(todos(["tea"])));
    app.until_seen(&probe, "tea");

    let other = QueryCache::new();
    let _ = App::new(&other, {
        let server = server.clone();
        move || vec![Probe::default().watch(server.page(9))]
    });
    drop(other);
    let start = Instant::now();
    while server.is_waiting("page 9") {
        assert!(start.elapsed() < Duration::from_secs(10), "still loading");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn equal_keys_of_different_types_do_not_mix() {
    let cache = QueryCache::new();
    let names = Query::<_, String>::new(("item", 1), || async { Ok(String::new()) });
    let counts = Query::<_, String>::new(("item", 1), || async { Ok(0) });
    cache.entry(&names).set("tea".into());
    cache.entry(&counts).set(3);
    assert_eq!(
        cache.entry(&names).data().as_deref().map(String::as_str),
        Some("tea")
    );
    assert_eq!(cache.entry(&counts).data().as_deref(), Some(&3));
}

#[test]
fn a_missing_provider_is_named() {
    let seen = Rc::new(RefCell::new(None));
    let mut app = App(Application::new({
        let seen = seen.clone();
        move |_| {
            let seen = seen.clone();
            Builder::new(move |context| {
                let missing = QueryCache::maybe_of(context).is_none();
                let panic = catch_unwind(AssertUnwindSafe(|| QueryCache::of(context)));
                let message = panic.unwrap_err().downcast::<&str>().map(|text| *text);
                seen.replace(Some((missing, message.unwrap_or_default().to_owned())));
                SizedBox::new().into()
            })
            .into()
        }
    })
    .unwrap());
    app.frames();
    let (missing, message) = seen.take().unwrap();
    assert!(
        missing && message.contains("cache.provide(child)"),
        "{message}"
    );
}

/// Watches the page that `page` says, and tells whose data it shows.
fn watch_page(
    server: &Server<Todos>,
    probe: &Probe,
    page: &Signal<u32>,
    describe: impl Fn(Query<Todos, String>) -> Query<Todos, String> + 'static,
) -> Widget {
    let (server, page) = (server.clone(), page.clone());
    probe.builder(move |context| {
        let todos = describe(server.page(page.get())).watch(context);
        format!("{} {}", text(&todos), todos.is_previous())
    })
}

#[test]
fn clear_loads_with_the_next_build_and_not_for_a_screen_that_goes() {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    let user = Signal::new("ann");
    let mut app = App::new(&cache, {
        let (server, probe, user) = (server.clone(), probe.clone(), user.clone());
        move || {
            let (name, server) = (user.get(), server.clone());
            let query = Query::new("todos", move || server.call(name)).retries(0);
            (!name.is_empty())
                .then(|| probe.watch(query))
                .into_iter()
                .collect()
        }
    });
    server.answer("ann", Ok(todos(["secret"])));
    app.until_seen(&probe, "secret");
    server.calls();

    cache.clear();
    user.set("");
    app.frames();
    assert!(server.calls().is_empty(), "nobody is signed in");
    user.set("bob");
    app.until_seen(&probe, "loading");
    assert_eq!(server.calls(), ["bob"]);

    // A screen that stays loads with its new loader.
    cache.clear();
    user.set("eve");
    app.frames();
    assert_eq!(server.calls(), ["eve"]);
}

#[test]
fn a_new_watcher_retries_a_failure_and_a_view_of_the_error_does_not() {
    for delay in [Duration::ZERO, Duration::from_secs(3600)] {
        let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
        let shown = Signal::new(true);
        let query = server.todos().stale_after(Duration::MAX);
        let query = query.retry_delay(delay);
        let mut app = App::new(&cache, {
            let (query, probe, shown) = (query.clone(), probe.clone(), shown.clone());
            move || {
                let screen = shown.get().then(|| probe.watch(query.clone()));
                screen.into_iter().collect()
            }
        });
        server.answer("todos", Err("offline".into()));
        app.until_seen(&probe, "failed: offline");
        app.frames();
        assert_eq!(server.calls().len(), 1);
        shown.set(false);
        app.frames();
        shown.set(true);
        app.frames();
        let is_due = delay.is_zero();
        assert_eq!(server.calls().len(), usize::from(is_due));
        assert_eq!(cache.entry(&query).is_fetching(), is_due);
    }
}

#[test]
fn a_failed_load_makes_nothing_fresh() {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    let query = server.todos().stale_after(Duration::MAX);
    let query = query.retry_delay(Duration::ZERO);
    let mut app = App::new(&cache, {
        let (query, probe) = (query.clone(), probe.clone());
        move || vec![probe.watch(query.clone())]
    });
    let list = cache.entry(&query);
    let fail = |app: &mut App| {
        server.answer("todos", Err("offline".into()));
        app.until(|| !list.is_fetching());
        assert_eq!(server.calls().len(), 1);
        app.frames();
        assert!(server.calls().is_empty(), "a rebuild is no reason to try");
    };
    fail(&mut app);
    list.load();
    fail(&mut app);
    app.0.handle_app_lifecycle(AppLifecycleState::Paused);
    app.0.handle_app_lifecycle(AppLifecycleState::Resumed);
    server.answer("todos", Ok(todos(["tea"])));
    app.until_seen(&probe, "tea");
    server.calls();

    list.load();
    assert!(server.calls().is_empty(), "the data is fresh");
    cache.invalidate("todos");
    fail(&mut app);
    list.load();
    assert_eq!(server.calls().len(), 1, "it is still out of date");
}

#[test]
fn only_the_builder_that_asked_sees_the_previous_page() {
    let (server, cache) = (Server::new(), QueryCache::new());
    let (list, detail) = (Probe::default(), Probe::default());
    let page = Signal::new(1);
    let mut app = App::new(&cache, {
        let (server, list, detail) = (server.clone(), list.clone(), detail.clone());
        let page = page.clone();
        move || {
            vec![
                watch_page(&server, &list, &page, Query::keep_previous),
                watch_page(&server, &detail, &page, |query| query),
            ]
        }
    });
    server.answer("page 1", Ok(todos(["one"])));
    app.until_seen(&detail, "one false");
    page.set(2);
    app.until_seen(&list, "one true");
    assert_eq!(detail.seen(), "loading false");
    assert!(cache.entry(&server.page(2)).data().is_none());
    server.answer("page 2", Ok(todos(["two"])));
    app.until_seen(&list, "two false");
    assert_eq!(detail.seen(), "two false");
}

#[test]
fn several_previous_pages_are_told_apart_by_their_place() {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    let pages = Signal::new(vec![1, 2]);
    cache.entry(&server.page(1)).set(todos(["one"]));
    let mut app = App::new(&cache, {
        let (server, probe, pages) = (server.clone(), probe.clone(), pages.clone());
        move || {
            let (server, pages) = (server.clone(), pages.clone());
            vec![probe.builder(move |context| {
                let pages = pages.get().into_iter();
                let seen =
                    pages.map(|page| text(&server.page(page).keep_previous().watch(context)));
                seen.collect::<Vec<_>>().join(" ")
            })]
        }
    });
    assert_eq!(probe.seen(), "one loading", "page 1 is no page before 2");
    server.answer("page 2", Ok(todos(["two"])));
    app.until_seen(&probe, "one two");
    pages.set(vec![1, 2, 3]);
    app.until_seen(&probe, "one two loading");
    pages.set(vec![1, 4]);
    app.until_seen(&probe, "one two");
    pages.set(vec![5, 1]);
    app.until_seen(&probe, "one one");
    pages.set(vec![5, 1, 6]);
    app.until_seen(&probe, "one one loading");
}

#[test]
fn changes_apply_in_order_whichever_is_saved_first() {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    let saves = Server::<()>::new();
    let mut app = App::new(&cache, {
        let (server, probe) = (server.clone(), probe.clone());
        move || vec![probe.watch(server.todos())]
    });
    server.answer("todos", Ok(todos(["tea"])));
    app.until_seen(&probe, "tea");
    server.calls();
    let list = cache.entry(&server.todos());
    let ended = Rc::new(Cell::new(0));
    for name in ["milk", "jam", "rice"] {
        let ended = ended.clone();
        list.optimistic(
            move |todos| todos[0] = name.into(),
            saves.call(name),
            move |_| ended.set(ended.get() + 1),
        );
    }
    app.until_seen(&probe, "rice");
    saves.answer("jam", Ok(()));
    app.until(|| ended.get() == 1);
    assert_eq!(probe.seen(), "rice");
    saves.answer("rice", Err("refused".into()));
    app.until_seen(&probe, "jam");
    assert!(server.calls().is_empty(), "milk is not saved yet");
    saves.answer("milk", Ok(()));
    app.until(|| server.is_waiting("todos"));
    assert_eq!(probe.seen(), "jam");
}

#[test]
fn a_change_that_panics_does_not_stop_the_query() {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    let saves = Server::<()>::new();
    let mut app = App::new(&cache, {
        let (server, probe) = (server.clone(), probe.clone());
        move || vec![probe.watch(server.todos())]
    });
    server.answer("todos", Ok(todos(["tea"])));
    app.until_seen(&probe, "tea");
    let list = cache.entry(&server.todos());
    let ended = Rc::new(RefCell::new(Vec::new()));
    let done = |name| {
        let ended = ended.clone();
        move |result: Result<(), _>| ended.borrow_mut().push((name, result.is_ok()))
    };
    list.optimistic(
        |todos| todos.push("milk".into()),
        saves.call("add"),
        done("add"),
    );
    // Refers to an item that is gone once `add` is refused.
    list.optimistic(|todos| todos[1].push('!'), saves.call("mark"), done("mark"));
    app.until_seen(&probe, "tea,milk!");
    saves.answer("add", Err("refused".into()));
    app.until_seen(&probe, "tea");
    assert_eq!(*ended.borrow(), [("add", false)]);
    server.calls();
    saves.answer("mark", Ok(()));
    app.until(|| server.is_waiting("todos"));
    assert_eq!(*ended.borrow(), [("add", false), ("mark", true)]);
    server.answer("todos", Ok(todos(["tea", "jam"])));
    app.until_seen(&probe, "tea,jam");
}

#[test]
fn a_change_whose_application_closed_does_not_stop_the_query() {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    let saves = Server::<()>::new();
    let build = {
        let (server, probe) = (server.clone(), probe.clone());
        move || vec![probe.watch(server.todos())]
    };
    let mut app = App::new(&cache, build.clone());
    server.answer("todos", Ok(todos(["tea"])));
    app.until_seen(&probe, "tea");
    let list = cache.entry(&server.todos());
    list.optimistic(|todos| todos.clear(), saves.call("clear"), |_| ());
    app.until_seen(&probe, "");
    drop(app);
    server.calls();

    let mut app = App::new(&cache, build);
    app.until_seen(&probe, "tea");
    assert_eq!(server.calls().len(), 1);
    server.answer("todos", Ok(todos(["milk"])));
    app.until_seen(&probe, "milk");
}

#[test]
fn a_change_before_the_first_answer_leaves_the_load_alone() {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    let saves = Server::<()>::new();
    let mut app = App::new(&cache, {
        let (server, probe) = (server.clone(), probe.clone());
        move || vec![probe.watch(server.todos())]
    });
    let list = cache.entry(&server.todos());
    list.optimistic(
        |todos| todos.push("milk".into()),
        saves.call("milk"),
        |_| (),
    );
    server.answer("todos", Ok(todos(["tea"])));
    app.until_seen(&probe, "tea,milk");
    assert_eq!(server.calls().len(), 1);
    saves.answer("milk", Ok(()));
    app.until(|| server.is_waiting("todos"));
}

#[test]
fn a_loader_that_panics_later_fails_the_query() {
    let (cache, probe, calls) = (QueryCache::new(), Probe::default(), Rc::new(Cell::new(0)));
    let query = Query::<Todos, String>::new("todos", {
        let calls = calls.clone();
        move || {
            calls.set(calls.get() + 1);
            assert!(calls.get() == 1, "expected by the test");
            async { Err("offline".to_owned()) }
        }
    });
    let query = query.retry_delay(Duration::ZERO);
    let mut app = App::new(&cache, {
        let (query, probe) = (query.clone(), probe.clone());
        move || vec![probe.watch(query.clone())]
    });
    app.until_seen(&probe, "failed: the operation panicked");
    assert!(!cache.entry(&query).is_fetching());
    app.frames();
    assert_eq!(calls.get(), 2);

    let picky = Query::<Todos, String>::new("picky", || async { Err("offline".to_owned()) });
    let picky = picky.retry_if(|_| panic!("expected by the test"));
    let handle = cache.entry(&picky);
    handle.load();
    app.until(|| !handle.is_fetching());
    assert!(matches!(handle.error(), Some(QueryError::Failed(_))));
}

type Items = (Vec<u32>, Option<u32>);

fn feed(server: &Server<Items>) -> Query<QueryPages<u32, u32>, String> {
    let server = server.clone();
    let load = move |cursor: Option<u32>| server.call(&format!("{cursor:?}"));
    Query::paged("feed", load).retries(0)
}

/// An endless list with a footer: its last row asks for more, in layout.
fn endless(server: &Server<Items>, probe: &Probe) -> Widget {
    let (query, probe) = (feed(server), probe.clone());
    Builder::new(move |context| {
        let feed = query.watch(context);
        let seen = format!(
            "{} {} {:?}",
            feed.data().map_or(0, |items| items.len()),
            feed.is_loading_more(),
            feed.load_more_error().map(|error| error.to_string())
        );
        probe.0.1.replace(seen);
        let count = feed.data().map_or(0, |items| items.len());
        let list = ListView::builder(count, move |index| {
            if index + 1 == count {
                feed.load_more();
            }
            SizedBox::new().height(10.)
        });
        let list = SizedBox::new().height(80.).child(list);
        Directionality::new(TextDirection::Ltr, list).into()
    })
    .into()
}

#[test]
fn a_row_at_the_end_of_a_list_does_not_ask_for_a_failed_page_for_ever() {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    let mut app = App::new(&cache, {
        let (server, probe) = (server.clone(), probe.clone());
        move || vec![endless(&server, &probe)]
    });
    app.until(|| server.is_waiting("None"));
    server.answer("None", Ok((vec![1, 2], Some(3))));
    app.until_seen(&probe, "2 true None");
    server.answer("Some(3)", Err("offline".into()));
    app.until_seen(&probe, "2 false Some(\"offline\")");
    server.calls();
    app.frames();
    app.frames();
    assert!(server.calls().is_empty());

    let list = cache.entry(&feed(&server));
    list.retry();
    assert!(list.is_loading_more());
    assert_eq!(server.calls(), ["Some(3)"], "the list does not load again");
    server.answer("Some(3)", Ok((vec![3], None)));
    app.until_seen(&probe, "3 false None");
}

#[test]
fn a_wanted_page_follows_a_load_of_the_whole_list() {
    let (server, cache) = (Server::new(), QueryCache::new());
    let probe = Probe::default();
    let mut app = App::new(&cache, {
        let (server, probe) = (server.clone(), probe.clone());
        move || {
            let query = feed(&server);
            vec![probe.builder(move |context| {
                let items = query.watch(context).data();
                format!("{}", items.map_or(0, |items| items.len()))
            })]
        }
    });
    let list = cache.entry(&feed(&server));
    app.until(|| server.is_waiting("None"));
    server.answer("None", Ok((vec![1], Some(2))));
    app.until_seen(&probe, "1");
    server.calls();

    // It is asked for while the list loads again.
    list.refetch();
    list.load_more();
    assert!(list.is_fetching() && !list.is_loading_more());
    app.until(|| server.is_waiting("None"));
    assert_eq!(server.calls(), ["None"]);
    server.answer("None", Ok((vec![1], Some(2))));
    app.until(|| list.is_loading_more());
    assert_eq!(server.calls(), ["Some(2)"]);

    // The list loads again while the page is on its way.
    cache.invalidate("feed");
    app.until(|| server.is_waiting("None"));
    assert_eq!(server.calls(), ["None"]);
    server.answer("None", Ok((vec![1], Some(2))));
    app.until(|| list.is_loading_more());
    server.answer("Some(2)", Ok((vec![2], Some(3))));
    app.until_seen(&probe, "2");
    app.until(|| !list.is_fetching());
    assert_eq!(server.calls(), ["Some(2)"]);
}

#[test]
fn a_further_page_does_not_make_the_list_fresh() {
    let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
    let query = feed(&server).stale_after(Duration::from_millis(50));
    let mut app = App::new(&cache, {
        let (query, probe) = (query.clone(), probe.clone());
        move || {
            let query = query.clone();
            vec![probe.builder(move |context| {
                let items = query.watch(context).data();
                format!("{}", items.map_or(0, |items| items.len()))
            })]
        }
    });
    let list = cache.entry(&query);
    list.set(QueryPages::new(vec![1, 2], Some(3)));
    app.until_seen(&probe, "2");
    std::thread::sleep(Duration::from_millis(60));
    list.load_more();
    server.answer("Some(3)", Ok((vec![3], None)));
    app.until_seen(&probe, "3");
    assert!(!list.is_fetching());
    list.load();
    assert!(list.is_fetching());
}

#[test]
fn a_handle_uses_the_loader_it_was_given_if_nobody_watches() {
    let (server, cache) = (Server::<Todos>::new(), QueryCache::new());
    let _app = App::new(&cache, Vec::new);
    let query = |token: &'static str| {
        let server = server.clone();
        Query::new("todos", move || server.call(token)).retries(0)
    };
    let held = cache.entry(&query("old"));
    cache.entry(&query("new")).refetch();
    assert_eq!(server.calls(), ["new"]);
    assert!(held.is_fetching());
}

#[cfg(debug_assertions)]
#[test]
fn a_builder_that_reads_what_nobody_watches_is_told() {
    let reports = Rc::new(RefCell::new(Vec::new()));
    let report = {
        let reports = reports.clone();
        move |details: &FlutterErrorDetails| {
            let summary = details.summary();
            reports.borrow_mut().push(summary.as_str().to_owned());
        }
    };
    FlutterError::with_error_handler(report, || {
        let (server, cache, probe) = (Server::new(), QueryCache::new(), Probe::default());
        let tick = Signal::new(0);
        let mut app = App::new(&cache, {
            let (server, probe, tick) = (server.clone(), probe.clone(), tick.clone());
            move || {
                let (server, tick) = (server.clone(), tick.clone());
                vec![probe.builder(move |context| {
                    tick.get();
                    text(&QueryCache::of(context).entry(&server.todos()))
                })]
            }
        });
        tick.set(1);
        app.frames();
        assert_eq!((probe.builds(), probe.seen()), (2, "loading".into()));
    });
    let reports = reports.borrow();
    assert!(
        reports.len() == 1 && reports[0].contains("query.watch(context)"),
        "{reports:?}"
    );
}
