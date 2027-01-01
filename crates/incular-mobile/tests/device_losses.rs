//! A GPU device that keeps getting lost is not made again with every frame.

use incular_core::time::{Duration, Instant};
use incular_mobile::DeviceLosses;

#[test]
fn a_loss_now_and_then_is_repaired_at_once() {
    let mut losses = DeviceLosses::default();
    let start = Instant::now();
    assert_eq!(losses.note(start), None);
    assert_eq!(losses.note(start + Duration::from_secs(10)), None);
    assert_eq!(losses.note(start + Duration::from_secs(3_600)), None);
}

#[test]
fn a_device_that_does_not_last_is_replaced_ever_more_slowly() {
    let mut losses = DeviceLosses::default();
    let mut now = Instant::now();
    assert_eq!(losses.note(now), None);
    let mut delays = Vec::new();
    for _ in 0..9 {
        now += Duration::from_millis(16);
        delays.extend(losses.note(now).map(|delay| delay.as_millis()));
        now += Duration::from_millis(*delays.last().unwrap() as u64);
    }
    assert_eq!(
        delays,
        [100, 200, 400, 800, 1_600, 3_200, 6_400, 6_400, 6_400]
    );

    // One that worked for a while is trusted again.
    now += Duration::from_secs(10);
    assert_eq!(losses.note(now), None);
    assert_eq!(losses.note(now), Some(Duration::from_millis(100)));
}
