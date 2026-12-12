use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_animation::{
    Ticker,
    scheduler::{begin_frame, end_frame, transient_callback_count},
};
use incular_core::time::Instant;

fn frame(now: Instant) {
    begin_frame(now);
    end_frame(now);
}

fn recorded_ticker() -> (Ticker, Rc<RefCell<Vec<Duration>>>) {
    let elapsed = Rc::new(RefCell::new(Vec::new()));
    let ticker = Ticker::new({
        let elapsed = elapsed.clone();
        move |time| elapsed.borrow_mut().push(time)
    });
    (ticker, elapsed)
}

#[cfg(debug_assertions)]
#[test]
fn taking_over_into_an_active_ticker_rejects_before_touching_either_run() {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    let (destination, dst_log) = recorded_ticker();
    let (donor, src_log) = recorded_ticker();
    let first = destination.start();
    let second = donor.start();
    let now = Instant::now();
    frame(now);
    frame(now + Duration::from_millis(16));
    assert_eq!(transient_callback_count(), 2);

    let rejected = catch_unwind(AssertUnwindSafe(|| destination.absorb_ticker(&donor)));
    let active = (destination.is_active(), donor.is_active());
    let callbacks = transient_callback_count();
    frame(now + Duration::from_millis(32));
    destination.stop();
    donor.stop();
    let completes = (first.is_complete(), second.is_complete());

    // If a displaced future is lost, the test reports it instead of awaiting
    // it indefinitely. Collect the outcomes before asserting the rejection.
    assert_eq!(
        (rejected.is_err(), active, callbacks, completes),
        (true, (true, true), 2, (true, true))
    );
    let expected = [0, 16, 32].map(Duration::from_millis);
    assert_eq!(*dst_log.borrow(), expected);
    assert_eq!(*src_log.borrow(), expected);
    assert_eq!(transient_callback_count(), 0);
}

#[test]
fn taking_over_into_an_idle_ticker_preserves_the_clock_and_original_future() {
    let (destination, dst_log) = recorded_ticker();
    let (donor, src_log) = recorded_ticker();
    let original = donor.start();
    let now = Instant::now();
    frame(now);
    frame(now + Duration::from_millis(16));
    assert_eq!(
        *src_log.borrow(),
        [Duration::ZERO, Duration::from_millis(16)]
    );

    destination.absorb_ticker(&donor);
    assert!(!donor.is_active());
    assert!(destination.is_active());
    assert!(!original.is_complete());
    assert_eq!(transient_callback_count(), 1);
    frame(now + Duration::from_millis(32));
    assert_eq!(
        *src_log.borrow(),
        [Duration::ZERO, Duration::from_millis(16)]
    );
    assert_eq!(*dst_log.borrow(), [Duration::from_millis(32)]);
    destination.stop();
    assert!(original.is_complete());
    assert_eq!(transient_callback_count(), 0);
}

#[test]
fn the_checked_entry_point_reports_an_active_destination_without_panicking() {
    use incular_animation::TickerAbsorbError;

    let destination = Ticker::new(|_| {});
    let donor = Ticker::new(|_| {});
    let first = destination.start();
    let second = donor.start();
    assert_eq!(
        destination.try_absorb_ticker(&donor),
        Err(TickerAbsorbError)
    );
    assert!(destination.is_active() && donor.is_active());
    destination.stop();
    donor.stop();
    assert!(first.is_complete() && second.is_complete());
}
