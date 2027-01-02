//! Diagnostics follow mounted builder identity, not the source line alone.

use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::{Application, Runtime, Signal};
use incular_widgets::{Column, GestureDetector, SizedBox, Widget};
use std::sync::{Arc, Mutex};
use tracing::{
    Event, Metadata, Subscriber,
    field::{Field, Visit},
    span::{Attributes, Id, Record},
};

#[derive(Debug, Default)]
struct Warning {
    file: String,
    line: u64,
    column: u64,
    owner: String,
    message: String,
}

impl Visit for Warning {
    fn record_u64(&mut self, field: &Field, value: u64) {
        match field.name() {
            "line" => self.line = value,
            "column" => self.column = value,
            _ => {}
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "file" {
            self.file = value.to_owned();
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        match field.name() {
            "owner" => self.owner = format!("{value:?}"),
            "message" => self.message = format!("{value:?}"),
            _ => {}
        }
    }
}

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<Warning>>>);

impl Capture {
    fn take(&self) -> Vec<Warning> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

impl Subscriber for Capture {
    fn enabled(&self, meta: &Metadata<'_>) -> bool {
        meta.target() == "incular::build_warnings"
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, event: &Event<'_>) {
        if self.enabled(event.metadata()) {
            let mut warning = Warning::default();
            event.record(&mut warning);
            self.0.lock().unwrap().push(warning);
        }
    }
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
}

fn state_at_site() -> (Signal<u32>, u32) {
    let line = line!() + 1;
    (Signal::new(0), line)
}

fn retained_widget() -> Widget {
    let (state, _) = state_at_site();
    let _ = state.get();
    GestureDetector::new(SizedBox::square(20.))
        .on_tap(move || {
            state.update(|n| *n += 1);
        })
        .into()
}

fn root_with_recreated_signals(trigger: &Signal<u32>) -> Runtime {
    let trigger = trigger.clone();
    Application::new(move |_| {
        let _ = trigger.get();
        // Several state allocations at one call site in one evaluation.
        Column::new((0..2).map(|_| retained_widget())).into()
    })
    .unwrap()
    .into_runtime()
}

#[cfg(debug_assertions)]
#[test]
fn initial_root_and_rebuild_share_identity_and_report_once_with_source_location() {
    let capture = Capture::default();
    tracing::subscriber::with_default(capture.clone(), || {
        let trigger = Signal::new(0);
        let (_, expected_line) = state_at_site();
        let mut runtime = root_with_recreated_signals(&trigger);
        frame(&mut runtime);
        assert!(capture.take().is_empty(), "first build is not a mistake");
        trigger.set(1);
        frame(&mut runtime);
        let warnings = capture.take();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        let warning = &warnings[0];
        assert!(
            warning.file.ends_with("signal_creation_warnings.rs"),
            "{warning:?}"
        );
        assert_eq!(warning.line, u64::from(expected_line));
        assert!(warning.column > 0);
        assert!(warning.owner.contains("Registered"), "{warning:?}");
        assert!(
            warning.message.contains("Move state outside the builder"),
            "{warning:?}"
        );
        for revision in 2..5 {
            trigger.set(revision);
            frame(&mut runtime);
            assert!(capture.take().is_empty(), "don't spam the same site");
        }
    });
}

#[cfg(debug_assertions)]
#[test]
fn two_nested_builders_share_a_source_but_not_warning_identity_and_remount_resets_it() {
    use incular_widgets::{Builder, internal::Key};
    let capture = Capture::default();
    tracing::subscriber::with_default(capture.clone(), || {
        let trigger = Signal::new(0);
        let show_second = Signal::new(true);
        let mut runtime = Application::new({
            let (trigger, show_second) = (trigger.clone(), show_second.clone());
            move |_| {
                let children = (0..if show_second.get() { 2 } else { 1 }).map(|key| {
                    let trigger = trigger.clone();
                    Widget::from(Builder::new(move |_| {
                        let _ = trigger.get();
                        retained_widget()
                    }))
                    .with_key(Key::Value(key))
                });
                Column::new(children).into()
            }
        })
        .unwrap()
        .into_runtime();
        frame(&mut runtime);
        assert!(capture.take().is_empty());
        trigger.set(1);
        frame(&mut runtime);
        let warnings = capture.take();
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert_ne!(warnings[0].owner, warnings[1].owner);
        assert!(warnings.iter().all(|w| w.owner.contains("Nested")));
        show_second.set(false);
        frame(&mut runtime);
        assert!(capture.take().is_empty());
        show_second.set(true);
        frame(&mut runtime);
        assert!(
            capture.take().is_empty(),
            "a newly mounted builder has no previous evaluation"
        );
        trigger.set(2);
        frame(&mut runtime);
        assert_eq!(capture.take().len(), 1, "only the new mount reports again");
    });
}

#[cfg(debug_assertions)]
#[test]
fn separate_application_roots_and_replaced_registered_builders_do_not_share_history() {
    let capture = Capture::default();
    tracing::subscriber::with_default(capture.clone(), || {
        let first = Signal::new(0);
        let second = Signal::new(0);
        let mut a = root_with_recreated_signals(&first);
        let mut b = root_with_recreated_signals(&second);
        frame(&mut a);
        frame(&mut b);
        assert!(capture.take().is_empty());
        first.set(1);
        frame(&mut a);
        assert_eq!(capture.take().len(), 1);
        second.set(1);
        frame(&mut b);
        assert_eq!(capture.take().len(), 1);
        // Replacing an explicitly registered builder on a stable element is a
        // new callback lifetime. Use a matching retained widget type.
        let mut registered = Runtime::new(retained_widget()).unwrap();
        let root = registered.tree().root().unwrap();
        let install = |runtime: &mut Runtime| {
            runtime
                .register_builder(root, {
                    let first = first.clone();
                    move || {
                        let _ = first.get();
                        retained_widget()
                    }
                })
                .unwrap();
        };
        install(&mut registered);
        frame(&mut registered);
        assert!(capture.take().is_empty());
        first.set(2);
        frame(&mut registered);
        assert_eq!(capture.take().len(), 1);
        install(&mut registered);
        frame(&mut registered);
        assert!(
            capture.take().is_empty(),
            "a replacement begins a new lifetime"
        );
        first.set(3);
        frame(&mut registered);
        assert_eq!(capture.take().len(), 1);
    });
}

#[cfg(debug_assertions)]
#[test]
fn one_time_local_initialization_temporary_values_and_direct_updates_do_not_warn() {
    use incular_core::Color;
    use incular_widgets::ColoredBox;
    use std::{
        cell::{Cell, OnceCell},
        rc::Rc,
    };

    let capture = Capture::default();
    tracing::subscriber::with_default(capture.clone(), || {
        let state = Rc::new(OnceCell::new());
        let trigger = Signal::new(0);
        let color = Signal::new(Color::BLACK);
        let builds = Rc::new(Cell::new(0));
        let mut runtime = Application::new({
            let (state, trigger, color, builds) = (
                state.clone(),
                trigger.clone(),
                color.clone(),
                builds.clone(),
            );
            move |_| {
                builds.set(builds.get() + 1);
                let _ = trigger.get();
                let local = state.get_or_init(|| Signal::new(0_u32)).clone();
                let _ = local.get();
                // A temporary reactive value that never outlives this evaluation.
                let temporary = Signal::new(2_u32);
                assert_eq!(temporary.get(), 2);
                ColoredBox::bound(&color).into()
            }
        })
        .unwrap()
        .into_runtime();
        frame(&mut runtime);
        let build_count = builds.get();
        for color_value in [Color::WHITE, Color::BLACK, Color::WHITE] {
            color.set(color_value);
            frame(&mut runtime);
        }
        assert_eq!(builds.get(), build_count, "direct bindings do not rebuild");
        for revision in 1..4 {
            trigger.set(revision);
            frame(&mut runtime);
        }
        assert!(builds.get() > build_count);
        assert!(capture.take().is_empty());
    });
}

#[cfg(debug_assertions)]
#[test]
fn dependency_effects_and_memo_evaluations_are_not_builders() {
    use incular_runtime::Memo;
    use incular_widgets::DependencyEffect;
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    let capture = Capture::default();
    tracing::subscriber::with_default(capture.clone(), || {
        let trigger = Signal::new(0);
        let memo_state = Rc::new(RefCell::new(None));
        let effect_state = Rc::new(RefCell::new(None));
        let memo_runs = Rc::new(Cell::new(0));
        let effect_runs = Rc::new(Cell::new(0));
        let memo = Memo::new({
            let (trigger, memo_state, memo_runs) =
                (trigger.clone(), memo_state.clone(), memo_runs.clone());
            move || {
                memo_runs.set(memo_runs.get() + 1);
                let revision = trigger.get();
                *memo_state.borrow_mut() = Some(Signal::new(revision));
                revision
            }
        });
        let mut runtime = Application::new({
            let (trigger, effect_state, effect_runs) =
                (trigger.clone(), effect_state.clone(), effect_runs.clone());
            move |_| {
                let _ = memo.get();
                let (trigger, effect_state, effect_runs) =
                    (trigger.clone(), effect_state.clone(), effect_runs.clone());
                DependencyEffect::new(SizedBox::square(20.), move |_| {
                    effect_runs.set(effect_runs.get() + 1);
                    let revision = trigger.get();
                    *effect_state.borrow_mut() = Some(Signal::new(revision));
                })
                .into()
            }
        })
        .unwrap()
        .into_runtime();
        frame(&mut runtime);
        for revision in 1..3 {
            trigger.set(revision);
            frame(&mut runtime);
            frame(&mut runtime);
        }
        assert!(memo_runs.get() >= 3);
        assert!(effect_runs.get() >= 3);
        assert!(capture.take().is_empty());
    });
}

#[cfg(not(debug_assertions))]
#[test]
fn release_recreated_signals_have_no_build_diagnostics() {
    let capture = Capture::default();
    tracing::subscriber::with_default(capture.clone(), || {
        let trigger = Signal::new(0);
        let mut runtime = root_with_recreated_signals(&trigger);
        frame(&mut runtime);
        for revision in 1..4 {
            trigger.set(revision);
            frame(&mut runtime);
        }
        assert!(capture.take().is_empty());
    });
}
