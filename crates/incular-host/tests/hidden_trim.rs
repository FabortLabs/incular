//! A window's caches go once per stretch out of sight, never for a short one.

use incular_core::time::Instant;
use incular_host::{HiddenTrim, HiddenTrimStep};
use std::time::Duration;

const DELAY: Duration = Duration::from_secs(30);

#[test]
fn a_hidden_window_trims_once_after_the_delay() {
    let start = Instant::now();
    let mut trim = HiddenTrim::default();
    assert_eq!(trim.poll(false, start), HiddenTrimStep::Visible);
    assert_eq!(trim.poll(true, start), HiddenTrimStep::Wait(start + DELAY));
    let almost = start + DELAY - Duration::from_millis(1);
    assert_eq!(trim.poll(true, almost), HiddenTrimStep::Wait(start + DELAY));
    // A busy renderer leaves it due, without a deadline that would spin.
    assert_eq!(trim.poll(true, start + DELAY), HiddenTrimStep::Due);
    assert_eq!(trim.poll(true, start + DELAY * 2), HiddenTrimStep::Due);
    trim.note_trimmed();
    assert_eq!(trim.poll(true, start + DELAY * 9), HiddenTrimStep::Trimmed);
}

#[test]
fn being_seen_starts_the_delay_over() {
    let start = Instant::now();
    let mut trim = HiddenTrim::default();
    // Rapid minimize and restore never reaches the delay.
    for step in 0..100 {
        let now = start + Duration::from_secs(step);
        let expected = if step % 2 == 0 {
            HiddenTrimStep::Wait(now + DELAY)
        } else {
            HiddenTrimStep::Visible
        };
        assert_eq!(trim.poll(step % 2 == 0, now), expected);
    }
    let hidden = start + Duration::from_secs(200);
    trim.poll(true, hidden);
    trim.poll(true, hidden + DELAY);
    trim.note_trimmed();
    trim.poll(false, hidden + DELAY);
    let again = hidden + DELAY * 2;
    assert_eq!(trim.poll(true, again), HiddenTrimStep::Wait(again + DELAY));
}
