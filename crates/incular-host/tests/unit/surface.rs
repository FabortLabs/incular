use super::*;

#[test]
fn cadence_charges_input_and_queue_time_without_banking_idle() {
    let mut clock = FrameClock::default();
    let start = Instant::now();
    let ms = Duration::from_millis;
    let us = Duration::from_micros;
    let normal = MAX_INTERVAL - MAX_INTERVAL / 8;
    assert_eq!(
        clock.schedule(start, start),
        (Some(start + normal), MAX_INTERVAL)
    );
    let next = start + ms(8);
    assert_eq!(
        clock.schedule(next, next + ms(5)),
        (Some(next + ms(7)), ms(8))
    );
    let after_idle = start + ms(500);
    clock.display_interval = Some(ms(5));
    assert_eq!(
        clock.schedule(after_idle, after_idle),
        (Some(after_idle + us(4375)), ms(5))
    );
    clock.first_input = Some(after_idle);
    let late = after_idle + ms(9);
    assert!(clock.schedule(late, late).0.unwrap() < late);
    assert_eq!(clock.schedule(late, late), (Some(late + us(3500)), ms(4)));
    clock.display_interval = None;
    let now = late + ms(400);
    assert_eq!(
        clock.schedule(now + ms(999), now),
        (Some(now + normal), MAX_INTERVAL)
    );
}
