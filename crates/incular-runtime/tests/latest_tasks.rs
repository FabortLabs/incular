//! Only the newest job of a key gets a result, and few jobs run at a time.
//!
//! Jobs block on channels, so each test decides in which order they end.

use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};

use incular_core::{Color, Size};
use incular_platform::WindowOptions;
use incular_runtime::{
    Application, BuildContext, LatestTasks, LatestTasksError, Runtime, RuntimeWake, TaskFailure,
};
use incular_widgets::Widget;

#[derive(Default)]
struct Wakes(AtomicU64);

impl RuntimeWake for Wakes {
    fn wake(&self) {
        self.0.fetch_add(1, Ordering::AcqRel);
    }
}

struct App {
    runtime: Runtime,
    tasks: LatestTasks<&'static str>,
    wakes: Arc<Wakes>,
    /// Results in the order they reached the UI thread.
    shown: Rc<RefCell<Vec<u32>>>,
    /// Jobs in the order they started.
    started: Arc<Mutex<Vec<u32>>>,
}

/// Lets one blocking job end.
struct Gate(mpsc::Sender<()>);

impl Gate {
    fn open(self) {
        self.0.send(()).expect("the job waits");
    }
}

impl App {
    fn new(tasks: LatestTasks<&'static str>) -> Self {
        let mounted = tasks.clone();
        let mut runtime = Application::new(move |_| {
            assert!(mounted.mount());
            Widget::box_(Size::new(1., 1.), Color::WHITE)
        })
        .expect("application")
        .into_runtime();
        let wakes = Arc::new(Wakes::default());
        runtime.set_wake_handler(wakes.clone());
        Self {
            runtime,
            tasks,
            wakes,
            shown: Rc::default(),
            started: Arc::default(),
        }
    }

    /// Asks for a job that waits for its gate and then answers `id`.
    fn ask(&self, key: &'static str, id: u32) -> Gate {
        let (sender, gate) = mpsc::channel();
        let (shown, started) = (self.shown.clone(), self.started.clone());
        self.tasks
            .run_blocking(
                key,
                move |_| {
                    started.lock().unwrap().push(id);
                    // A gate that is dropped opens too.
                    let _ = gate.recv();
                    id
                },
                move |id, _| shown.borrow_mut().push(id.expect("answer")),
            )
            .expect("accepted");
        Gate(sender)
    }

    /// Handles completions until `done` holds.
    fn until(&mut self, done: impl Fn(&Self) -> bool) {
        for _ in 0..5_000 {
            self.runtime.process_runtime_work();
            if done(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("the jobs did not get there: {:?}", self.tasks);
    }

    fn until_started(&mut self, ids: &[u32]) {
        self.until(|app| *app.started.lock().unwrap() == ids);
    }

    fn until_idle(&mut self) {
        self.until(|app| app.tasks.running() == 0);
        assert_eq!(self.tasks.waiting(), 0);
    }
}

#[test]
fn only_the_newest_answer_arrives_and_only_once() {
    let mut app = App::new(LatestTasks::new(4));
    let a = app.ask("query", 1);
    app.until_started(&[1]);
    let b = app.ask("query", 2);
    let c = app.ask("query", 3);
    assert_eq!((app.tasks.running(), app.tasks.waiting()), (1, 1));

    // B was replaced before its turn. A could not be interrupted.
    c.open();
    drop(b);
    a.open();
    app.until_idle();
    assert_eq!(*app.started.lock().unwrap(), [1, 3]);
    assert_eq!(*app.shown.borrow(), [3]);
}

#[test]
fn a_replaced_future_is_dropped_at_its_next_await() {
    let mut app = App::new(LatestTasks::new(4));
    let running = Arc::new(());
    let (held, shown) = (running.clone(), app.shown.clone());
    app.tasks
        .run(
            "query",
            async move {
                let _held = held;
                std::future::pending::<u32>().await
            },
            move |_, _| shown.borrow_mut().push(1),
        )
        .unwrap();
    let shown = app.shown.clone();
    app.tasks
        .run("query", async { 2 }, move |id: Result<u32, _>, _| {
            shown.borrow_mut().push(id.unwrap())
        })
        .unwrap();
    app.until_idle();
    assert_eq!(Arc::strong_count(&running), 1);
    assert_eq!(*app.shown.borrow(), [2]);
}

#[test]
fn replaced_work_sees_that_it_was_cancelled() {
    let mut app = App::new(LatestTasks::new(1));
    let (stopped, saw_it) = mpsc::channel();
    let started = app.started.clone();
    app.tasks
        .run_blocking(
            "query",
            move |job| {
                started.lock().unwrap().push(1);
                while !job.is_cancelled() {
                    std::thread::yield_now();
                }
                stopped.send(()).unwrap();
            },
            |_, _| unreachable!("replaced"),
        )
        .unwrap();
    app.until_started(&[1]);
    app.ask("query", 2).open();
    saw_it
        .recv_timeout(Duration::from_secs(5))
        .expect("the job stopped by itself");
    app.until_idle();
    assert_eq!(*app.shown.borrow(), [2]);
}

#[test]
fn waiting_keys_take_turns_and_keep_their_place() {
    let mut app = App::new(LatestTasks::new(1));
    let busy = app.ask("busy", 1);
    app.until_started(&[1]);
    drop(app.ask("first", 10));
    drop(app.ask("second", 20));
    // The busy key asks again and again, and the first key changes its mind.
    drop(app.ask("busy", 2));
    drop(app.ask("busy", 3));
    drop(app.ask("first", 11));
    assert_eq!((app.tasks.running(), app.tasks.waiting()), (1, 3));

    busy.open();
    app.until_idle();
    assert_eq!(*app.started.lock().unwrap(), [1, 11, 20, 3]);
    assert_eq!(*app.shown.borrow(), [11, 20, 3]);
}

#[test]
fn a_full_queue_refuses_new_keys_and_keeps_the_old_job() {
    let mut app = App::new(LatestTasks::new(1).max_waiting(1));
    let running = app.ask("a", 1);
    app.until_started(&[1]);
    drop(app.ask("b", 2));
    let refused = |key| {
        app.tasks
            .run_blocking(key, |_| (), |_, _| unreachable!("refused"))
    };
    assert_eq!(refused("c"), Err(LatestTasksError::Full));
    // Also for the key that runs: its answer is then still wanted.
    assert_eq!(refused("a"), Err(LatestTasksError::Full));
    // A key that waits already takes no further room.
    drop(app.ask("b", 3));

    running.open();
    app.until_idle();
    assert_eq!(*app.shown.borrow(), [1, 3]);
}

#[test]
fn cancelling_a_key_leaves_the_others_and_frees_the_key() {
    let mut app = App::new(LatestTasks::new(1));
    let running = app.ask("a", 1);
    app.until_started(&[1]);
    drop(app.ask("b", 2));
    drop(app.ask("c", 3));
    assert!(app.tasks.cancel(&"a"));
    assert!(!app.tasks.cancel(&"a"));
    assert!(app.tasks.cancel(&"b"));
    assert!(!app.tasks.cancel(&"nothing"));
    drop(app.ask("a", 4));

    running.open();
    app.until_idle();
    assert_eq!(*app.shown.borrow(), [3, 4]);
}

#[test]
fn nothing_runs_or_answers_after_its_owner_is_gone() {
    let mut app = App::new(LatestTasks::new(1));
    let waiting = Arc::new(());
    let running = app.ask("a", 1);
    app.until_started(&[1]);
    let held = waiting.clone();
    app.tasks
        .run_blocking(
            "b",
            move |_| drop(held),
            |_, _| unreachable!("the owner is gone"),
        )
        .unwrap();

    app.runtime
        .tree_mut()
        .mount(Widget::box_(Size::new(2., 2.), Color::WHITE))
        .unwrap();
    app.runtime
        .run_frame(incular_config::Constraints::tight(Size::new(2., 2.)))
        .unwrap();
    assert_eq!(
        app.tasks.run("c", async {}, |_, _| {}),
        Err(LatestTasksError::NotMounted)
    );
    running.open();
    app.until_idle();
    assert_eq!(Arc::strong_count(&waiting), 1);
    assert_eq!(*app.started.lock().unwrap(), [1]);
    assert!(app.shown.borrow().is_empty());
}

#[test]
fn work_shared_by_two_windows_belongs_to_the_first_that_is_open() {
    let tasks = LatestTasks::<&'static str>::new(1);
    let root = |tasks: &LatestTasks<&'static str>| {
        let tasks = tasks.clone();
        move |_: &mut BuildContext| -> Widget {
            assert!(tasks.mount());
            Widget::box_(Size::new(1., 1.), Color::WHITE)
        }
    };
    let mut application = Application::new(root(&tasks)).expect("application");
    let first = application.primary_window();
    let second = application
        .open_window_with(WindowOptions::new("Second"), root(&tasks))
        .expect("second window")
        .id();
    let shown = Rc::new(RefCell::new(Vec::new()));
    let ask = |id: u32, gate: Option<mpsc::Receiver<()>>| {
        let shown = shown.clone();
        tasks
            .run_blocking(
                "query",
                move |_| {
                    if let Some(gate) = gate {
                        let _ = gate.recv();
                    }
                    id
                },
                move |id, _| shown.borrow_mut().push(id.expect("answer")),
            )
            .expect("accepted");
    };
    let until_idle = |application: &mut Application| {
        for _ in 0..5_000 {
            application.process_runtime_work();
            if tasks.running() == 0 {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("the jobs did not end: {tasks:?}");
    };
    // The second window mounted the tasks later and does not disturb the work.
    ask(1, None);
    until_idle(&mut application);
    assert_eq!(*shown.borrow(), [1]);

    let (open, gate) = mpsc::channel();
    ask(2, Some(gate));
    ask(3, None);
    assert!(application.close_window(first));
    // What the first window asked for is gone, and the second one goes on.
    ask(4, None);
    drop(open);
    until_idle(&mut application);
    assert_eq!(*shown.borrow(), [1, 4]);

    assert!(application.close_window(second));
    assert_eq!(
        tasks.run("query", async {}, |_, _| {}),
        Err(LatestTasksError::NotMounted)
    );
}

#[test]
fn stopping_the_application_drops_the_waiting_work() {
    let mut app = App::new(LatestTasks::new(1));
    let waiting = Arc::new(());
    let running = app.ask("a", 1);
    app.until_started(&[1]);
    let held = waiting.clone();
    app.tasks
        .run_blocking("b", move |_| drop(held), |_, _| unreachable!("stopped"))
        .unwrap();
    let App { runtime, tasks, .. } = app;
    drop(running);
    drop(runtime);
    assert_eq!((tasks.running(), tasks.waiting()), (0, 0));
    assert_eq!(Arc::strong_count(&waiting), 1);
    assert_eq!(
        tasks.run("c", async {}, |_, _| {}),
        Err(LatestTasksError::NotMounted)
    );
}

#[test]
fn a_panic_frees_the_place_of_its_job() {
    let mut app = App::new(LatestTasks::new(1));
    let failure = Rc::new(RefCell::new(None));
    let seen = failure.clone();
    app.tasks
        .run_blocking(
            "a",
            |_| panic!("the job fails on purpose"),
            move |result: Result<(), _>, _| {
                *seen.borrow_mut() = result.err();
                panic!("so does its completion");
            },
        )
        .unwrap();
    app.ask("b", 2).open();
    app.until_idle();
    assert_eq!(*failure.borrow(), Some(TaskFailure::Panicked));
    assert_eq!(*app.shown.borrow(), [2]);
}

#[test]
fn a_completion_can_ask_for_its_own_key_again() {
    let mut app = App::new(LatestTasks::new(1));
    let (tasks, shown) = (app.tasks.clone(), app.shown.clone());
    app.tasks
        .run("a", async { 1 }, move |first: Result<u32, _>, _| {
            shown.borrow_mut().push(first.unwrap());
            let shown = shown.clone();
            tasks
                .run("a", async { 2 }, move |second: Result<u32, _>, _| {
                    shown.borrow_mut().push(second.unwrap())
                })
                .unwrap();
        })
        .unwrap();
    app.until(|app| app.shown.borrow().len() == 2);
    app.until_idle();
    assert_eq!(*app.shown.borrow(), [1, 2]);
}

#[test]
fn a_job_that_is_dropped_can_ask_for_work() {
    struct AskOnDrop(LatestTasks<&'static str>, Rc<RefCell<Vec<u32>>>);
    impl Drop for AskOnDrop {
        fn drop(&mut self) {
            let shown = self.1.clone();
            self.0
                .run("other", async {}, move |_, _| shown.borrow_mut().push(9))
                .unwrap();
        }
    }
    let mut app = App::new(LatestTasks::new(1));
    let running = app.ask("a", 1);
    app.until_started(&[1]);
    let held = AskOnDrop(app.tasks.clone(), app.shown.clone());
    app.tasks
        .run("a", async {}, move |_, _| drop(held))
        .unwrap();
    app.ask("a", 3).open();
    running.open();
    app.until_idle();
    assert_eq!(*app.shown.borrow(), [9, 3]);
}

#[test]
fn a_thousand_replaced_jobs_run_two_and_wake_the_ui_twice() {
    const JOBS: u32 = 1_000;
    let mut app = App::new(LatestTasks::new(4));
    let input = Arc::new(());
    let first = app.ask("preview", 0);
    app.until_started(&[0]);
    let unrelated = Rc::new(RefCell::new(false));
    let done = unrelated.clone();
    app.runtime
        .spawner()
        .spawn_into(async {}, move |_, _| *done.borrow_mut() = true);
    app.until(|_| *unrelated.borrow());
    let wakes = app.wakes.0.load(Ordering::Acquire);
    for id in 1..=JOBS {
        let (input, shown, started) = (input.clone(), app.shown.clone(), app.started.clone());
        app.tasks
            .run_blocking(
                "preview",
                move |_| {
                    started.lock().unwrap().push(id);
                    drop(input);
                    id
                },
                move |id, _| shown.borrow_mut().push(id.unwrap()),
            )
            .unwrap();
        // One job runs and one waits, however many were asked for.
        assert_eq!((app.tasks.running(), app.tasks.waiting()), (1, 1));
    }
    assert_eq!(Arc::strong_count(&input), 2);
    first.open();
    app.until_idle();
    assert_eq!(*app.started.lock().unwrap(), [0, JOBS]);
    assert_eq!(*app.shown.borrow(), [JOBS]);
    assert_eq!(app.wakes.0.load(Ordering::Acquire) - wakes, 2);
}
