//! Pinned Ticker and binding-free scheduler time-dilation cases.
use incular_animation::{Ticker, set_time_dilation, time_dilation};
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
fn changing_dilation_does_not_schedule_a_frame_in_an_idle_view() {
    let size = Size::new(100., 100.);
    let mut runtime = Runtime::new(Widget::box_(size, Color::WHITE)).unwrap();
    runtime.run_frame(Constraints::tight(size)).unwrap();
    assert_eq!(time_dilation(), 1.0);
    assert!(!runtime.frame_requested());

    for dilation in [100.0, 100.0, 1.0] {
        set_time_dilation(dilation);
        assert_eq!(time_dilation(), dilation);
        assert!(!runtime.frame_requested());
    }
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
