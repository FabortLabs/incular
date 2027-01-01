//! The application's Flutter lifecycle: what its listeners hear, what its
//! windows do meanwhile, and who decides whether it exits.

use std::{
    cell::{Cell, RefCell},
    future::{poll_fn, ready},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Poll, Waker},
};

use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_platform::{
    AppExitResponse, AppLifecycleListenerOptions, AppLifecycleObservers,
    AppLifecycleState as State, PlatformEvent, PlatformLifecycle, WindowEvent, WindowId,
    WindowOptions,
};
use incular_runtime::{Application, ApplicationLifecycle, LastWindowPolicy, RuntimeWake};
use incular_widgets::{Focus, FocusNode, SizedBox, Widget};

fn root() -> Widget {
    Widget::box_(Size::new(1.0, 1.0), Color::WHITE)
}

fn application() -> Application {
    Application::new(|_| root()).expect("application")
}

fn frame(application: &mut Application, window: WindowId) {
    application
        .run_window_frame_at(
            window,
            Constraints::tight(Size::new(100.0, 100.0)),
            Instant::now(),
        )
        .expect("frame");
}

fn native(application: &Application, window: WindowId) -> ApplicationLifecycle {
    application
        .window_diagnostics(window)
        .expect("window")
        .application_lifecycle
}

/// What the user does to close a window.
fn close(application: &mut Application, window: WindowId) {
    application.handle_window_event(WindowEvent::platform(window, PlatformEvent::CloseRequested));
}

#[test]
fn listeners_hear_every_state_on_the_way() {
    let mut application = application();
    let lifecycle = application.app_lifecycle();
    assert_eq!(lifecycle.state(), None);

    let heard = Rc::new(RefCell::new(Vec::new()));
    let note = |name: &'static str| -> Option<Box<dyn FnMut()>> {
        let heard = heard.clone();
        Some(Box::new(move || heard.borrow_mut().push(name)))
    };
    let mut listener = lifecycle.listen(AppLifecycleListenerOptions {
        on_inactive: note("inactive"),
        on_resume: note("resume"),
        on_hide: note("hide"),
        on_show: note("show"),
        on_pause: note("pause"),
        on_restart: note("restart"),
        on_detach: note("detach"),
        ..AppLifecycleListenerOptions::default()
    });
    for (state, expected) in [
        (State::Resumed, &["resume"][..]),
        (State::Resumed, &[]),
        (State::Hidden, &["inactive", "hide"]),
        (State::Resumed, &["show", "resume"]),
        (State::Paused, &["inactive", "hide", "pause"]),
        (State::Inactive, &["restart", "show"]),
    ] {
        application.handle_app_lifecycle(state);
        assert_eq!(heard.take(), expected, "{state:?}");
        assert_eq!(lifecycle.state(), Some(state));
    }
    assert!(listener.dispose());
    application.handle_app_lifecycle(State::Resumed);
    assert!(heard.take().is_empty());

    drop(application);
    assert_eq!(lifecycle.state(), None, "the handle keeps nothing alive");
}

#[test]
fn widgets_reach_the_applications_lifecycle() {
    let handle: Rc<RefCell<Option<AppLifecycleObservers>>> = Rc::default();
    let mut application = Application::new({
        let handle = handle.clone();
        move |context| {
            *handle.borrow_mut() = context.app_lifecycle();
            root()
        }
    })
    .expect("application");
    let window = application.primary_window();
    frame(&mut application, window);
    application.handle_app_lifecycle(State::Inactive);
    let state = handle.borrow().as_ref().map(AppLifecycleObservers::state);
    assert_eq!(state, Some(Some(State::Inactive)));
}

#[test]
fn hidden_applications_stop_their_frames_and_new_windows_join_in() {
    let mut application = application();
    let first = application.primary_window();
    application.handle_app_lifecycle(State::Resumed);
    frame(&mut application, first);
    application.handle_app_lifecycle(State::Hidden);
    let second = application
        .open_window(WindowOptions::new("Second"), root())
        .expect("second window")
        .id();
    for window in [first, second] {
        assert_eq!(native(&application, window), ApplicationLifecycle::Inactive);
        assert!(!application.frame_requested(window), "nobody would see it");
    }
    application.handle_app_lifecycle(State::Inactive);
    for window in [first, second] {
        assert!(application.frame_requested(window), "visible again");
    }
}

/// Flutter reports nothing when the computer sleeps, but we save restoration
/// data and stop working until it wakes.
#[test]
fn sleeping_leaves_the_flutter_state_alone() {
    let mut application = application();
    let window = application.primary_window();
    let changes = Rc::new(Cell::new(0));
    application.handle_app_lifecycle(State::Resumed);
    let _subscription = application.app_lifecycle().observe({
        let changes = changes.clone();
        move |_| changes.set(changes.get() + 1)
    });
    application.handle_application_lifecycle(PlatformLifecycle::Suspended);
    assert_eq!(
        native(&application, window),
        ApplicationLifecycle::Suspended
    );
    assert_eq!(changes.get(), 0);

    // Someone else's window was in front when the computer woke.
    application.handle_app_lifecycle(State::Inactive);
    assert_eq!(
        native(&application, window),
        ApplicationLifecycle::Suspended
    );
    application.handle_application_lifecycle(PlatformLifecycle::Resumed);
    assert_eq!(native(&application, window), ApplicationLifecycle::Inactive);
    assert_eq!(changes.get(), 1);

    // Nothing said that it woke, but the user is back.
    application.handle_application_lifecycle(PlatformLifecycle::Suspended);
    application.handle_app_lifecycle(State::Resumed);
    assert_eq!(native(&application, window), ApplicationLifecycle::Active);
}

#[test]
fn leaving_a_desktop_application_parks_its_keyboard_focus() {
    let node = FocusNode::new();
    let mut application = Application::new({
        let node = node.clone();
        move |_| Focus::new(SizedBox::shrink()).node(node.clone()).into()
    })
    .expect("application");
    let window = application.primary_window();
    application.handle_app_lifecycle(State::Resumed);
    node.request_focus();
    frame(&mut application, window);
    assert!(node.has_primary_focus());
    application.handle_app_lifecycle(State::Hidden);
    assert!(!node.has_primary_focus());
    application.handle_app_lifecycle(State::Inactive);
    assert!(!node.has_primary_focus());
    application.handle_app_lifecycle(State::Resumed);
    assert!(node.has_primary_focus());
}

#[test]
fn the_last_window_closes_only_if_the_application_agrees() {
    let mut application = application();
    let first = application.primary_window();
    let second = application
        .open_window(WindowOptions::new("Second"), root())
        .expect("second window")
        .id();
    let asked = Rc::new(Cell::new(0));
    let answer = Rc::new(Cell::new(AppExitResponse::Cancel));
    application.on_app_lifecycle(AppLifecycleListenerOptions {
        on_exit_requested: Some(Box::new({
            let (asked, answer) = (asked.clone(), answer.clone());
            move || {
                asked.set(asked.get() + 1);
                Box::pin(ready(answer.get()))
            }
        })),
        ..AppLifecycleListenerOptions::default()
    });

    close(&mut application, second);
    assert_eq!(asked.get(), 0, "the application goes on");
    assert!(!application.contains_window(second));

    close(&mut application, first);
    assert_eq!(asked.get(), 1);
    assert!(application.contains_window(first) && !application.should_exit());

    answer.set(AppExitResponse::Exit);
    close(&mut application, first);
    assert_eq!(asked.get(), 2);
    assert!(!application.contains_window(first) && application.should_exit());
}

#[test]
fn applications_that_outlive_their_windows_are_not_asked() {
    let mut application = application();
    application.set_last_window_policy(LastWindowPolicy::KeepRunning);
    let _observer = application
        .app_lifecycle()
        .exit_observers()
        .add_observer(|| -> std::future::Ready<AppExitResponse> { panic!("nothing exits") });
    let window = application.primary_window();
    close(&mut application, window);
    assert!(!application.contains_window(window) && !application.should_exit());
}

struct Wakes(AtomicUsize);

impl RuntimeWake for Wakes {
    fn wake(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

/// An application may first ask the user whether to save.
#[test]
fn an_exit_can_wait_for_the_users_answer() {
    for quit in [false, true] {
        let mut application = application();
        let wakes = Arc::new(Wakes(AtomicUsize::new(0)));
        application.set_wake_handler(wakes.clone());
        let window = application.primary_window();
        let asked = Rc::new(Cell::new(0));
        let answer = Rc::new(Cell::new(None));
        let waiting: Rc<RefCell<Option<Waker>>> = Rc::default();
        let _observer = application.app_lifecycle().exit_observers().add_observer({
            let (asked, answer, waiting) = (asked.clone(), answer.clone(), waiting.clone());
            move || {
                asked.set(asked.get() + 1);
                let (answer, waiting) = (answer.clone(), waiting.clone());
                poll_fn(move |context| match answer.take() {
                    Some(answer) => Poll::Ready(answer),
                    None => {
                        *waiting.borrow_mut() = Some(context.waker().clone());
                        Poll::Pending
                    }
                })
            }
        });
        let leave = |application: &mut Application| {
            if quit {
                application.request_exit();
            } else {
                close(application, window);
            }
        };
        for (attempt, decision) in [AppExitResponse::Cancel, AppExitResponse::Exit]
            .into_iter()
            .enumerate()
        {
            leave(&mut application);
            leave(&mut application);
            assert_eq!(asked.get(), attempt + 1, "one question at a time");
            application.process_runtime_work();
            assert!(!application.should_exit());

            answer.set(Some(decision));
            let before = wakes.0.load(Ordering::Relaxed);
            waiting.take().expect("still waiting").wake();
            assert!(wakes.0.load(Ordering::Relaxed) > before, "the host wakes");
            application.process_runtime_work();
            assert_eq!(
                application.should_exit(),
                decision == AppExitResponse::Exit,
                "quit: {quit}"
            );
        }
    }
}

#[test]
fn device_visibility_follows_real_application_and_system_states() {
    use incular_platform::device::visibility::{observe_app_visibility, set_app_visible};
    use std::sync::Mutex;
    set_app_visible(false);
    let events = Arc::new(Mutex::new(Vec::new()));
    let received = events.clone();
    let _observer =
        observe_app_visibility(move |state| received.lock().unwrap().push(state.visible));
    let mut app = application();
    app.handle_app_lifecycle(State::Resumed);
    app.handle_app_lifecycle(State::Inactive); // still visible
    app.handle_app_lifecycle(State::Paused); // actual target, not synthetic intermediate states
    app.handle_app_lifecycle(State::Resumed);
    app.handle_application_lifecycle(PlatformLifecycle::Suspended);
    app.handle_application_lifecycle(PlatformLifecycle::Resumed);
    app.handle_app_lifecycle(State::Hidden);
    app.handle_app_lifecycle(State::Resumed);
    app.shutdown();
    assert_eq!(
        *events.lock().unwrap(),
        [false, true, false, true, false, true, false, true, false]
    );
}
