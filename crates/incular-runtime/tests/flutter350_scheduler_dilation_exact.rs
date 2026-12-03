//! Pinned Ticker and binding-free scheduler time-dilation cases.
use incular_animation::{
    Ticker, add_debug_time_dilation_listener, debug_time_dilation, set_time_dilation, time_dilation,
};
use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::Widget;
use std::{cell::RefCell, rc::Rc, time::Duration};

#[test]
fn time_dilation_can_be_set_without_a_runtime_or_frames() {
    use incular_animation::current_system_frame_time;

    assert_eq!(current_system_frame_time(), None);
    assert_eq!(time_dilation(), 1.0);
    set_time_dilation(2.0);
    assert_eq!(time_dilation(), 2.0);
    assert_eq!(current_system_frame_time(), None);
    set_time_dilation(1.0);
}

#[test]
fn diagnostic_time_dilation_writes_report_state_without_waking_an_idle_view() {
    let size = Size::new(100., 100.);
    let mut runtime = Runtime::new(Widget::box_(size, Color::WHITE)).unwrap();
    runtime.run_frame(Constraints::tight(size)).unwrap();
    let events = Rc::new(RefCell::new(Vec::new()));
    let observed = events.clone();
    let listener = add_debug_time_dilation_listener(move || {
        // Reading the diagnostic from its own listener observes the committed
        // scheduler value, does not reenter dispatch, and does not wake a view.
        observed
            .borrow_mut()
            .push(debug_time_dilation(None).unwrap());
    });

    assert_eq!(time_dilation(), 1.0);
    assert!(!runtime.frame_requested());
    for (request, expected, emitted) in [
        (None, 1.0, 0),
        (Some(100.0), 100.0, 1),
        (None, 100.0, 1),
        (Some(1.0), 1.0, 2),
        (None, 1.0, 2),
    ] {
        assert_eq!(debug_time_dilation(request).unwrap(), expected);
        assert_eq!(time_dilation(), expected);
        assert_eq!(events.borrow().len(), emitted);
        assert!(!runtime.frame_requested());
    }
    assert_eq!(*events.borrow(), [100.0, 1.0]);

    // Flutter's numeric service reports every accepted write, even when
    // the scheduler does not need to start a new time epoch.
    assert_eq!(debug_time_dilation(Some(1.0)).unwrap(), 1.0);
    for invalid in [0.0, -1.0, f64::INFINITY, f64::NAN] {
        assert!(debug_time_dilation(Some(invalid)).is_err());
        assert_eq!(time_dilation(), 1.0);
    }
    // Direct application setters do not publish a diagnostic event.
    set_time_dilation(2.0);
    set_time_dilation(1.0);
    assert_eq!(*events.borrow(), [100.0, 1.0, 1.0]);

    drop(listener);
    assert_eq!(debug_time_dilation(Some(1.0)).unwrap(), 1.0);
    assert_eq!(*events.borrow(), [100.0, 1.0, 1.0]);
    assert!(!runtime.frame_requested());
}

fn verify_ticker(dilation: f64, expected_elapsed_ms: u64) {
    let size = Size::new(100., 100.);
    let bounds = Constraints::tight(size);
    let mut runtime = Runtime::new(Widget::box_(size, Color::WHITE)).unwrap();
    let start = Instant::now();
    runtime.run_frame_at(bounds, start).unwrap();

    set_time_dilation(dilation);
    let elapsed = Rc::new(RefCell::new(Vec::new()));
    let observed = elapsed.clone();
    let ticker = Ticker::new(move |delta| observed.borrow_mut().push(delta));
    let _future = ticker.start();

    for ms in [10, 20] {
        runtime
            .run_frame_at(bounds, start + Duration::from_millis(ms))
            .unwrap();
    }
    assert_eq!(
        elapsed.borrow().as_slice(),
        [Duration::ZERO, Duration::from_millis(expected_elapsed_ms)]
    );
    drop(ticker);
    set_time_dilation(1.0);
}

#[test]
fn ticker_is_twice_as_fast_at_half_dilation() {
    verify_ticker(0.5, 20);
}

#[test]
fn ticker_is_half_as_fast_at_double_dilation() {
    verify_ticker(2.0, 5);
}

#[test]
fn failing_dilation_observer_is_reported_without_skipping_later_observers() {
    use incular_core::FlutterError;

    let _failing = add_debug_time_dilation_listener(|| panic!("diagnostic observer failed"));
    let events = Rc::new(RefCell::new(Vec::new()));
    let observed = events.clone();
    let _working = add_debug_time_dilation_listener(move || {
        observed.borrow_mut().push(time_dilation());
    });
    let reports = Rc::new(RefCell::new(Vec::new()));
    let reported = reports.clone();

    FlutterError::with_error_handler(
        move |details| reported.borrow_mut().push(details.to_string()),
        || {
            assert_eq!(debug_time_dilation(Some(2.0)).unwrap(), 2.0);
            set_time_dilation(1.0);
        },
    );

    assert_eq!(*events.borrow(), [2.0]);
    assert_eq!(reports.borrow().len(), 1);
    assert!(reports.borrow()[0].contains("diagnostic observer failed"));
}
