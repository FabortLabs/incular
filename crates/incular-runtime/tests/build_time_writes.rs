//! A signal written while a builder runs does not close the application.
//! Like Flutter's `setState` during build, the write is reported; the value
//! changes at once and its dependents rebuild in the next frame.

use incular_config::Constraints;
use incular_core::{FlutterError, Size};
use incular_runtime::{Application, Memo, Signal};
use incular_widgets::{Builder, SizedBox, Widget};
use std::{cell::Cell, rc::Rc, time::Instant};

fn frame(app: &mut Application) {
    let id = app.primary_window();
    app.run_window_frame_at(
        id,
        Constraints::tight(Size::new(100., 100.)),
        Instant::now(),
    )
    .expect("frame");
}

#[test]
fn a_write_during_build_is_deferred_instead_of_panicking() {
    let route = Signal::new(0_u32);
    let tooltip = Signal::new(true);
    let seen = Rc::new(Cell::new(true));
    let mut app = Application::new({
        let (route, tooltip, seen) = (route.clone(), tooltip.clone(), seen.clone());
        move |_| {
            // A stray write: hide the tooltip when the route changes.
            if route.get() == 1 {
                tooltip.set(false);
            }
            seen.set(tooltip.get());
            Widget::from(SizedBox::new().width(10.).height(10.))
        }
    })
    .expect("application");
    frame(&mut app);
    assert!(seen.get());
    route.set(1);
    frame(&mut app);
    assert!(!tooltip.get_untracked(), "the write applies at once");
    frame(&mut app);
    assert!(!seen.get(), "dependents see the write by the next frame");
    let id = app.primary_window();
    assert!(
        app.run_window_frame_at(
            id,
            Constraints::tight(Size::new(100., 100.)),
            Instant::now()
        )
        .is_ok(),
        "the application keeps running"
    );
}

/// An application with one builder below its root. Counts the errors that
/// replaced the builder's widget.
fn nested(build: impl Fn() + 'static, errors: &Rc<Cell<usize>>) -> Application {
    let build = Rc::new(build);
    let mut app = Application::new(move |_| {
        let build = build.clone();
        Builder::new(move |_| {
            build();
            SizedBox::new().into()
        })
        .into()
    })
    .expect("application");
    let errors = errors.clone();
    FlutterError::with_error_handler(move |_| errors.set(errors.get() + 1), || frame(&mut app));
    app
}

#[test]
fn a_write_in_a_nested_builder_applies_and_rebuilds_its_readers() {
    let page = Signal::new(3_u32);
    let (seen, errors) = (Rc::new(Cell::new(0)), Rc::default());
    let mut app = nested(
        {
            let (page, seen) = (page.clone(), seen.clone());
            move || {
                seen.set(page.get());
                page.update_if_changed(|page| *page = (*page).min(1));
            }
        },
        &errors,
    );
    assert_eq!((page.get_untracked(), seen.get()), (1, 3));
    assert_eq!(
        errors.get(),
        1,
        "only the hint is reported, and the builder keeps its widget"
    );
    assert!(app.frame_requested(app.primary_window()));
    frame(&mut app);
    assert_eq!(seen.get(), 1);
}

#[test]
fn a_write_in_a_memo_of_a_nested_builder_is_rejected() {
    let source = Signal::new(0_u32);
    let memo = Memo::new({
        let source = source.clone();
        move || source.set(1)
    });
    let errors = Rc::default();
    let _app = nested(
        move || {
            memo.get();
        },
        &errors,
    );
    assert_eq!((source.get(), errors.get()), (0, 1));
}

#[test]
#[should_panic(expected = "a signal was read inside its own `update`")]
fn reading_a_signal_inside_its_own_update_names_the_mistake() {
    let signal = Signal::new(1_u32);
    signal.update(|value| *value = signal.get() + 1);
}
