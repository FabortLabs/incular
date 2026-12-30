//! `Memo`, `Effect` and `Action` inside builders below the application root.

use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_runtime::{
    Action, ActionDispatchError, ActionState, Application, Effect, Memo, Runtime, RuntimeWake,
    Signal,
};
use incular_widgets::internal::Key;
use incular_widgets::{Builder, Column, Widget};

fn leaf() -> Widget {
    Widget::box_(Size::new(10., 10.), Color::WHITE)
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(100., 100.)))
        .expect("frame");
}

/// Runs an application whose root holds one nested builder.
fn nested(build: impl Fn() -> Widget + 'static) -> Runtime {
    let build = Rc::new(build);
    let mut runtime = Application::new(move |_| {
        let build = build.clone();
        Builder::new(move |_| build()).into()
    })
    .expect("application")
    .into_runtime();
    frame(&mut runtime);
    runtime
}

fn counter() -> Rc<Cell<usize>> {
    Rc::default()
}

fn count(counter: &Cell<usize>) {
    counter.set(counter.get() + 1);
}

#[test]
fn a_nested_builder_rebuilds_only_when_the_memo_result_changes() {
    let source = Signal::new(0_u32);
    let (builds, computations) = (counter(), counter());
    let memo = Memo::new({
        let (source, computations) = (source.clone(), computations.clone());
        move || {
            count(&computations);
            source.get() / 10
        }
    });
    let mut runtime = nested({
        let builds = builds.clone();
        move || {
            count(&builds);
            let _ = (memo.get(), memo.get());
            leaf()
        }
    });
    frame(&mut runtime);
    assert_eq!((computations.get(), builds.get()), (1, 1));

    source.set(5);
    frame(&mut runtime);
    assert_eq!((computations.get(), builds.get()), (2, 1));

    source.set(10);
    frame(&mut runtime);
    frame(&mut runtime);
    assert_eq!((computations.get(), builds.get()), (3, 2));
}

#[test]
fn an_effect_mounted_in_a_nested_builder_runs_and_retracks() {
    let source = Signal::new(1_u32);
    let seen = Rc::new(Cell::new(0));
    let effect = Effect::new({
        let (source, seen) = (source.clone(), seen.clone());
        move || seen.set(source.get())
    });
    let mounted = Rc::new(Cell::new(false));
    let mut runtime = nested({
        let mounted = mounted.clone();
        move || {
            mounted.set(effect.mount());
            leaf()
        }
    });
    frame(&mut runtime);
    assert!(mounted.get());
    assert_eq!(seen.get(), 1);
    source.set(2);
    frame(&mut runtime);
    assert_eq!(seen.get(), 2);
}

#[test]
fn a_memo_a_builder_creates_and_drops_leaves_its_sources_behind() {
    for at_root in [false, true] {
        let source = Signal::new(1_u32);
        let seen = Rc::new(Cell::new(0));
        let build = {
            let (source, seen) = (source.clone(), seen.clone());
            move || {
                let source = source.clone();
                let inner = Memo::new(move || source.get() * 2);
                // The inner memo ends with the computation that made it.
                let inner = Cell::new(Some(inner));
                let outer = Memo::new(move || inner.take().map_or(0, |inner| inner.get()) + 1);
                seen.set(outer.get());
                leaf()
            }
        };
        let mut runtime = if at_root {
            let mut runtime = Application::new(move |_| build())
                .expect("application")
                .into_runtime();
            frame(&mut runtime);
            runtime
        } else {
            nested(build)
        };
        assert_eq!(seen.get(), 3);
        for value in 2..5 {
            source.set(value);
            frame(&mut runtime);
            assert_eq!(seen.get(), value * 2 + 1, "at_root: {at_root}");
            assert_eq!(source.dependent_count(), 1);
        }
    }
}

#[test]
fn a_memo_shared_by_the_root_and_a_nested_builder_is_computed_once() {
    let source = Signal::new(1_u32);
    let computations = counter();
    let memo = Memo::new({
        let (source, computations) = (source.clone(), computations.clone());
        move || {
            count(&computations);
            source.get()
        }
    });
    let seen = Rc::new(Cell::new((0, 0)));
    let mut runtime = Application::new({
        let seen = seen.clone();
        move |_| {
            seen.set((memo.get(), seen.get().1));
            let (memo, seen) = (memo.clone(), seen.clone());
            Builder::new(move |_| {
                seen.set((seen.get().0, memo.get()));
                leaf()
            })
            .into()
        }
    })
    .expect("application")
    .into_runtime();
    frame(&mut runtime);
    source.set(7);
    frame(&mut runtime);
    assert_eq!(seen.get(), (7, 7));
    assert_eq!(computations.get(), 2);
}

/// A column with one builder that mounts `effect` for each key in `keys`.
fn mounting(keys: &Signal<Vec<u64>>, effect: &Effect) -> Runtime {
    let (keys, effect) = (keys.clone(), effect.clone());
    let mut runtime = Application::new(move |_| {
        let builders = keys.get().into_iter().map(|key| {
            let effect = effect.clone();
            Widget::from(Builder::new(move |_| {
                assert!(effect.mount());
                leaf()
            }))
            .with_key(Key::Value(key))
        });
        Column::new(builders.collect::<Vec<_>>()).into()
    })
    .expect("application")
    .into_runtime();
    frame(&mut runtime);
    frame(&mut runtime);
    runtime
}

#[test]
fn an_effect_ends_with_the_last_nested_builder_that_mounted_it() {
    let source = Signal::new(0_u32);
    let runs = counter();
    let effect = Effect::new({
        let (source, runs) = (source.clone(), runs.clone());
        move || {
            let _ = source.get();
            count(&runs);
        }
    });
    let keys = Signal::new(vec![1, 2]);
    let mut runtime = mounting(&keys, &effect);
    assert_eq!(runs.get(), 1, "two builders mount one effect");

    for remaining in [vec![2], vec![2, 1], vec![1]] {
        keys.set(remaining);
        frame(&mut runtime);
        assert!(effect.is_mounted());
        assert_eq!(source.dependent_count(), 1);
    }
    assert_eq!(runs.get(), 1);
    source.set(1);
    frame(&mut runtime);
    assert_eq!(runs.get(), 2);

    keys.set(vec![]);
    frame(&mut runtime);
    assert!(!effect.is_mounted());
    assert_eq!(source.dependent_count(), 0);

    keys.set(vec![4]);
    frame(&mut runtime);
    frame(&mut runtime);
    assert!(effect.is_mounted());
    assert_eq!(runs.get(), 3);
}

#[test]
fn an_effect_mounted_by_an_effect_ends_with_its_builder() {
    let inner = Effect::new(|| {});
    let outer = Effect::new({
        let inner = inner.clone();
        move || assert!(inner.mount())
    });
    let keys = Signal::new(vec![1]);
    let mut runtime = mounting(&keys, &outer);
    assert!(inner.is_mounted());
    keys.set(vec![]);
    frame(&mut runtime);
    assert!(!outer.is_mounted() && !inner.is_mounted());
}

#[test]
fn an_action_read_in_a_nested_builder_can_be_dispatched() {
    let action = Action::<u32, u32, ()>::new(|input| async move { Ok(input) });
    assert_eq!(action.dispatch(1), Err(ActionDispatchError::NotMounted));
    let runtime = nested({
        let action = action.clone();
        move || {
            let _ = action.state();
            leaf()
        }
    });
    assert_eq!(action.dispatch(1), Ok(()));
    assert!(matches!(action.state(), ActionState::Loading));
    drop(runtime);
}

#[derive(Default)]
struct Wakes(AtomicUsize);

impl RuntimeWake for Wakes {
    fn wake(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn a_change_behind_a_nested_memo_asks_the_host_for_a_frame() {
    let source = Signal::new(0_u32);
    let memo = Memo::new({
        let source = source.clone();
        move || source.get()
    });
    let mut runtime = nested(move || {
        let _ = memo.get();
        leaf()
    });
    let wakes = Arc::new(Wakes::default());
    runtime.set_wake_handler(wakes.clone());
    frame(&mut runtime);
    let before = wakes.0.load(Ordering::Relaxed);
    assert!(!runtime.frame_requested());
    source.set(1);
    assert!(runtime.frame_requested());
    assert!(wakes.0.load(Ordering::Relaxed) > before);
}
