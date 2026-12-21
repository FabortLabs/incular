use super::*;

#[test]
fn admission_charges_flush_and_recovers_after_a_cold_spike() {
    let now = Instant::now();
    let us = Duration::from_micros;
    let mut p = Planner::default();
    assert!(!fits(now, now + us(200), p.glyph_cost()));
    assert!(fits(now, now + us(201), p.glyph_cost()));
    p.record(Work::Flush, us(500));
    assert!(!fits(now, now + us(599), p.glyph_cost()));
    assert!(fits(now, now + us(599), p.cost(Work::Image)));
    p.record(Work::Image, us(800));
    p.record(Work::Image, us(400));
    assert_eq!(p.cost(Work::Image), us(700));
    p.record(Work::Raster, Duration::from_secs(10));
    assert_eq!(p.glyph_cost(), us(2500));
    for _ in 0..64 {
        p.order();
    }
    assert!(fits(now, now + us(201), p.glyph_cost()));
    assert!(!fits(now, now, Duration::ZERO));
    p.record(Work::Trim, Duration::ZERO);
    assert!(p.cost(Work::Trim) > Duration::ZERO);
}

#[test]
fn one_unit_of_slack_per_turn_does_not_starve_any_lane() {
    let mut p = Planner::default();
    let mut firsts = Vec::new();
    let us = Duration::from_micros;
    let mut now = Instant::now();
    for _ in 0..8 {
        let end = now + us(201);
        for lane in p.order() {
            if !fits(now, end, us(200)) {
                break;
            }
            firsts.push(lane);
            now += us(200);
        }
    }
    assert_eq!(
        firsts,
        [Lane::Culled, Lane::Pictures, Lane::Images, Lane::Staging].repeat(2)
    );
}

#[test]
fn pressure_is_rechecked_between_admissions_even_without_another_submission() {
    let input = AtomicUsize::new(3);
    let queued = AtomicUsize::new(0);
    let slot = PrefetchBudget::for_surface(false)
        .yield_to(&queued)
        .yield_on_change(&input, 3);
    assert!(slot.admits(Duration::ZERO));
    queued.store(1, Ordering::Relaxed);
    assert!(!slot.admits(Duration::ZERO));
    queued.store(0, Ordering::Relaxed);
    input.fetch_add(1, Ordering::Relaxed);
    assert!(!slot.admits(Duration::ZERO));
    assert!(slot.yield_on_change(&input, 4).admits(Duration::ZERO));
}
