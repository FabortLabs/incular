//! Chains of memos, computations that fail or lost their readers, and memos,
//! effects and actions that two windows share.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::Constraints;
use incular_core::{Color, FlutterError, Size};
use incular_platform::{WindowId, WindowOptions};
use incular_runtime::{
    Action, ActionDispatchError, ActionError, ActionState, Application, Effect, Memo, Signal,
    TaskFailure,
};
use incular_widgets::{Builder, Widget};

fn leaf() -> Widget {
    Widget::box_(Size::new(10., 10.), Color::WHITE)
}

fn frame(app: &mut Application, window: WindowId) {
    let size = Constraints::tight(Size::new(100., 100.));
    app.run_window_frame_at(window, size, Instant::now())
        .expect("frame");
}

/// Runs a frame and returns how many builders failed in it.
fn failures(app: &mut Application) -> usize {
    let failures = Rc::new(Cell::new(0));
    let window = app.primary_window();
    FlutterError::with_error_handler(
        {
            let failures = failures.clone();
            move |_| failures.set(failures.get() + 1)
        },
        || frame(app, window),
    );
    failures.get()
}

/// A window's content, with one builder that runs `build`.
fn content(build: &Rc<dyn Fn()>) -> Widget {
    let build = build.clone();
    Builder::new(move |_| {
        build();
        leaf()
    })
    .into()
}

fn nested(build: impl Fn() + 'static) -> Application {
    let build: Rc<dyn Fn()> = Rc::new(build);
    let mut app = Application::new(move |_| content(&build)).expect("application");
    let window = app.primary_window();
    frame(&mut app, window);
    app
}

/// Two windows with the same builder, the first one the primary window.
fn two_windows(build: impl Fn() + 'static) -> (Application, WindowId, WindowId) {
    let build: Rc<dyn Fn()> = Rc::new(build);
    let mut app = Application::new({
        let build = build.clone();
        move |_| content(&build)
    })
    .expect("application");
    let second = app
        .open_window_with(WindowOptions::default(), move |_| content(&build))
        .expect("second window")
        .id();
    let first = app.primary_window();
    frame(&mut app, first);
    frame(&mut app, second);
    (app, first, second)
}

fn counter() -> Rc<Cell<usize>> {
    Rc::default()
}

fn count(counter: &Cell<usize>) {
    counter.set(counter.get() + 1);
}

/// A memo over a memo over `source`, which counts the inner computations.
fn chain(source: &Signal<i32>, computations: &Rc<Cell<usize>>) -> Memo<i32> {
    let inner = Memo::new({
        let (source, computations) = (source.clone(), computations.clone());
        move || {
            count(&computations);
            source.get()
        }
    });
    Memo::new(move || inner.get())
}

#[test]
fn a_memo_of_a_memo_is_current_right_after_a_write() {
    let price = Signal::new(10_u32);
    let (computations, builds) = (counter(), counter());
    let tens = Memo::new({
        let price = price.clone();
        move || price.get() / 10
    });
    let total = Memo::new({
        let computations = computations.clone();
        move || {
            count(&computations);
            tens.get() + 1
        }
    });
    let mut app = nested({
        let (total, builds) = (total.clone(), builds.clone());
        move || {
            count(&builds);
            let _ = total.get();
        }
    });
    let window = app.primary_window();
    price.set(50);
    assert_eq!((total.get(), total.get_untracked()), (6, 6));
    frame(&mut app, window);
    assert_eq!((computations.get(), builds.get()), (2, 2));

    price.set(55);
    assert_eq!(total.get(), 6);
    frame(&mut app, window);
    assert_eq!(
        (computations.get(), builds.get()),
        (2, 2),
        "the inner memo came to an equal value"
    );
}

#[test]
fn an_effect_never_sees_a_signal_and_a_memo_of_it_apart() {
    let items = Signal::new(vec![1_u32, 2, 3]);
    let count = Memo::new({
        let items = items.clone();
        move || items.with(Vec::len)
    });
    let last = Memo::new(move || count.get() - 1);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let effect = Effect::new({
        let (items, seen) = (items.clone(), seen.clone());
        move || {
            let items = items.get();
            seen.borrow_mut().push(items[last.get()]);
        }
    });
    let mut app = nested(move || assert!(effect.mount()));
    let window = app.primary_window();
    frame(&mut app, window);
    items.set(vec![7]);
    frame(&mut app, window);
    assert_eq!(*seen.borrow(), vec![3, 7]);
}

#[test]
fn a_memo_its_builder_no_longer_reads_is_not_computed() {
    let selected = Signal::new(Some(0_usize));
    let computations = counter();
    let detail = Memo::new({
        let (selected, computations) = (selected.clone(), computations.clone());
        move || {
            count(&computations);
            ["a", "b"][selected.get().expect("the builder checks this")]
        }
    });
    let shown = Rc::new(Cell::new(""));
    let mut app = nested({
        let (selected, shown) = (selected.clone(), shown.clone());
        move || {
            let guarded = selected.get().is_some();
            shown.set(if guarded { detail.get() } else { "nothing" });
        }
    });
    for (selection, expected) in [(Some(1), "b"), (None, "nothing"), (Some(0), "a")] {
        selected.set(selection);
        assert_eq!(failures(&mut app), 0);
        assert_eq!(shown.get(), expected);
    }
    assert_eq!(computations.get(), 3);
}

#[test]
fn a_failing_memo_shows_the_error_widget_until_it_computes_again() {
    for chained in [false, true] {
        let source = Signal::new(1_i32);
        let checked = Memo::new({
            let source = source.clone();
            move || {
                let value = source.get();
                assert!(value > 0, "the value is negative");
                value
            }
        });
        let memo = if chained {
            Memo::new(move || checked.get())
        } else {
            checked
        };
        let shown = Rc::new(Cell::new(0));
        let mut app = nested({
            let shown = shown.clone();
            move || {
                shown.set(0);
                shown.set(memo.get());
            }
        });
        assert_eq!(shown.get(), 1);
        for _ in 0..2 {
            source.set(-source.get().abs() - 1);
            assert_eq!(failures(&mut app), 1, "chained: {chained}");
            assert_eq!(shown.get(), 0);
        }
        // The same value as before the failure is still news to the builder.
        source.set(1);
        assert_eq!(failures(&mut app), 0);
        assert_eq!(shown.get(), 1, "chained: {chained}");
    }
}

#[test]
fn a_memo_without_readers_stops_computing_and_releases_its_sources() {
    let source = Signal::new(1_i32);
    let computations = counter();
    let memo = chain(&source, &computations);
    let open = Signal::new(true);
    let shown = Rc::new(Cell::new(0));
    let mut app = nested({
        let (open, shown) = (open.clone(), shown.clone());
        move || {
            if open.get() {
                shown.set(memo.get());
            }
        }
    });
    let window = app.primary_window();
    open.set(false);
    frame(&mut app, window);
    for value in 2..6 {
        source.set(value);
        frame(&mut app, window);
    }
    assert_eq!(computations.get(), 1);
    assert_eq!(source.dependent_count(), 0);

    open.set(true);
    frame(&mut app, window);
    assert_eq!(shown.get(), 5);
    source.set(6);
    frame(&mut app, window);
    assert_eq!((shown.get(), computations.get()), (6, 3));
}

#[test]
fn a_shared_memo_and_effect_outlive_either_window() {
    for close_second in [false, true] {
        let source = Signal::new(1_i32);
        let (computations, runs) = (counter(), counter());
        let memo = chain(&source, &computations);
        let effect = Effect::new({
            let (source, runs) = (source.clone(), runs.clone());
            move || {
                let _ = source.get();
                count(&runs);
            }
        });
        let shown = Rc::new(Cell::new(0));
        let (mut app, first, second) = two_windows({
            let (shown, effect) = (shown.clone(), effect.clone());
            move || {
                shown.set(memo.get());
                assert!(effect.mount());
            }
        });
        frame(&mut app, first);
        frame(&mut app, second);
        assert_eq!((computations.get(), runs.get()), (1, 1));

        let (closed, open) = if close_second {
            (second, first)
        } else {
            (first, second)
        };
        assert!(app.close_window(closed));
        assert!(effect.is_mounted());
        source.set(2);
        frame(&mut app, open);
        assert_eq!((shown.get(), runs.get()), (2, 2), "{close_second}");

        assert!(app.close_window(open));
        assert!(!effect.is_mounted());
        assert_eq!(source.dependent_count(), 0);
    }
}

/// Runs the application's work until the action is no longer loading.
fn settle(app: &mut Application, action: &Action<bool, u32, ()>) -> ActionState<u32, ()> {
    let deadline = Instant::now() + Duration::from_secs(10);
    while action.state().is_loading() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
        app.process_runtime_work();
    }
    action.state()
}

#[test]
fn an_action_shared_by_two_windows_works_after_one_closes() {
    let action = Action::<bool, u32, ()>::new(|completes| async move {
        if !completes {
            std::future::pending::<()>().await;
        }
        Ok(1)
    });
    let (mut app, first, second) = two_windows({
        let action = action.clone();
        move || {
            let _ = action.state();
        }
    });
    action.dispatch(false).expect("a window shows it");
    assert!(app.close_window(first));
    assert_eq!(
        settle(&mut app, &action),
        ActionState::Error(ActionError::Runtime(TaskFailure::Cancelled)),
        "the window that ran it is gone"
    );
    action.dispatch(true).expect("the other window shows it");
    assert_eq!(settle(&mut app, &action), ActionState::Ready(1));

    assert!(app.close_window(second));
    assert_eq!(action.dispatch(true), Err(ActionDispatchError::NotMounted));
}

#[test]
fn an_effect_that_never_settles_is_reported_and_stopped_for_the_frame() {
    let items = Signal::new(vec![2_u32, 1]);
    let runs = counter();
    let effect = Effect::new({
        let (items, runs) = (items.clone(), runs.clone());
        move || {
            count(&runs);
            let _ = items.get();
            items.update(|items| items.sort_unstable());
        }
    });
    let mut app = Application::new(move |_| {
        assert!(effect.mount());
        leaf()
    })
    .expect("application");
    assert_eq!(failures(&mut app), 1);
    assert_eq!(runs.get(), 100);
    assert_eq!(failures(&mut app), 0, "it does not run again by itself");
    assert_eq!(runs.get(), 100);
    items.set(vec![4, 3]);
    assert_eq!(failures(&mut app), 1);
    assert_eq!(items.get(), vec![3, 4]);
}
