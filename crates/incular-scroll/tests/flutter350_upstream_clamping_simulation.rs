//! Observable tests from Flutter 3.50.0 widgets/scroll_simulation_test.dart.
//! These cases run through the f32 clamping dispatch. The double-precision
//! initial-condition (line 11) and ballistic-restart (line 65) cases live in
//! `flutter350_clamping_double_precision.rs`.

use incular_scroll::{FlingSimulation, ScrollPhysics};

const INITIAL_CONDITIONS: [(f64, f64); 9] = [
    (51.0, 2_866.915_37),
    (584.0, 2_617.294_734),
    (345.0, 1_982.785_934),
    (0.0, 1_831.366_634),
    (-156.2, 1_541.576_65),
    (4.0, 1_139.250_439),
    (4534.0, 1_073.553_798),
    (75.0, 614.209_3),
    (5469.0, 182.114_534),
];
const FLUTTER_EPSILON: f64 = 1e-10;

fn simulation(position: f64, velocity: f64) -> FlingSimulation {
    ScrollPhysics::CLAMPING
        .fling_simulation(position as f32, velocity as f32)
        .expect("nonzero in-range clamping fling above the dispatch tolerance")
}

#[test]
fn clamping_only_decelerates_and_finishes() {
    // Upstream line 29.
    let drag = simulation(0.0, 8000.0);
    let mut t = 0.0_f64;
    let mut prior = drag.dx(0.0);
    while !drag.is_done(t as f32) {
        assert!(t < 3.0, "did not stop before the upstream cutoff");
        t += 1.0 / 60.0;
        let next = drag.dx(t as f32);
        assert!(next <= prior, "speed increased at {t}: {prior} -> {next}");
        prior = next;
    }
}

#[test]
fn clamping_deceleration_remains_bounded_and_reaches_zero() {
    // Upstream line 43.
    let drag = simulation(0.0, 8000.0);
    let mut t = 0.0_f64;
    let step = 1.0 / 60.0;
    let mut prior = f64::from(drag.dx(0.0));
    loop {
        assert!(t < 3.0, "did not stop before the upstream cutoff");
        t += step;
        let next = f64::from(drag.dx(t as f32));
        assert!(
            (next - prior).abs() < step * 5130.0,
            "deceleration exceeded the upstream bound at {t}: {prior} -> {next}",
        );
        prior = next;
        if drag.is_done(t as f32) {
            break;
        }
    }
    assert!(prior.abs() <= FLUTTER_EPSILON, "terminal velocity: {prior}");
}

#[test]
fn clamping_satisfies_the_speed_based_acceleration_formula() {
    // Upstream line 101 bounds a centered finite difference with a
    // third-derivative bound at the interval's right endpoint.
    let rate = 0.78_f64.ln() / 0.9_f64.ln();
    let reference_speed = 0.015 * 9.80665 * 39.37 * 160.0 * 0.84 / 0.35;
    let reference_duration = rate * 0.35;
    let reference_deceleration = (rate - 1.0) * reference_speed / reference_duration;
    let step = 1.0 / 60.0;
    for (position, velocity) in INITIAL_CONDITIONS {
        let drag = simulation(position, velocity);
        let mut t = 0.0_f64;
        while t < 2.0 {
            let start = f64::from(drag.dx(t as f32));
            let mid = f64::from(drag.dx((t + step / 2.0) as f32));
            let end = f64::from(drag.dx((t + step) as f32));
            let acceleration = -mid.signum()
                * reference_deceleration
                * (mid.abs() / reference_speed).powf((rate - 2.0) / (rate - 1.0));
            let jerk = reference_speed / reference_duration.powi(2)
                * (rate - 1.0)
                * (rate - 2.0)
                * (end.abs() / reference_speed).powf((rate - 3.0) / (rate - 1.0));
            let error = (end - start - step * acceleration).abs();
            let allowance = jerk * step * step / 2.0;
            assert!(
                error < allowance,
                "x0={position}, v0={velocity}, t={t}: error={error}, allowance={allowance}",
            );
            t += step;
        }
    }
}
