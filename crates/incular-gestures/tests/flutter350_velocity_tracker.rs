//! Flutter 3.50.0 `velocity_tracker_test.dart`: recorded releases,
//! interrupted motion, stale samples and the iOS strategy.

use std::time::Duration;

use incular_core::{Offset, time::Instant};
use incular_gestures::{VelocityTracker, VelocityTrackerKind};


#[test]
fn recorded_gestures_match_all_thirteen_flutter_release_velocities() {
    let trace = include_str!("fixtures/flutter350_velocity/trace.csv");
    let expected = [
        (219.59280094228163, 1304.701682306001),
        (355.71046950050845, 967.2112857054104),
        (12.657970884022308, -36.90447839251946),
        (714.1399654786744, -2561.534447931869),
        (-19.668121066218564, -2910.105747052462),
        (646.8690114934209, 2976.977762577527),
        (396.6988447819592, 2106.225572911095),
        (298.31594440044495, -3660.8315955215294),
        (-1.7334232785165882, -3288.13174127454),
        (384.6361280392334, -2645.6612524779835),
        (176.37900397918557, 2711.2542876273264),
        (396.9328560260098, 4280.651578291764),
        (-71.51939428321249, 3716.7385187526947),
    ];
    let start = Instant::now();
    let mut tracker = VelocityTracker::new(VelocityTrackerKind::LeastSquares);
    let mut last_sample = start;
    let mut releases = 0;
    let mut records = 0;
    for row in trace.lines().filter(|row| !row.starts_with('#')) {
        let [phase, ms, _pointer, x, y]: [&str; 5] = row
            .split(',')
            .collect::<Vec<_>>()
            .try_into()
            .expect("valid trace row");
        let time = start + Duration::from_millis(ms.parse().unwrap());
        assert!(time >= last_sample);
        records += 1;
        match phase {
            "down" | "move" => {
                tracker
                    .try_add_position(time, Offset::new(x.parse().unwrap(), y.parse().unwrap()))
                    .unwrap();
                last_sample = time;
            }
            "up" => {
                // The original replays the trace immediately: its wall
                // clock has not stopped the pointer at the release.
                let actual = tracker.estimate_at(last_sample).pixels_per_second;
                let (x, y) = expected[releases];
                for (actual, expected) in [(f64::from(actual.x), x), (f64::from(actual.y), y)] {
                    assert!(
                        ((actual - expected) / expected).abs() < 0.001,
                        "release {releases}: {actual} vs {expected}",
                    );
                }
                releases += 1;
            }
            _ => panic!("unexpected trace phase {phase}"),
        }
    }
    assert_eq!(releases, expected.len());
    assert_eq!(records, 306);
}

#[test]
fn interrupted_motion_uses_only_the_samples_after_the_gap() {
    // Normalized timestamps from Flutter 3.50.0
    // test/gestures/velocity_tracker_data.dart interruptedVelocityEventData.
    let samples = [
        (0, 250.0, 306.0),
        (7, 250.0, 306.0),
        (23, 249.14285278320312_f64, 314.0),
        (30, 247.42857360839844, 319.4285583496094),
        (38, 245.14285278320312, 326.8571472167969),
        (45, 241.7142791748047, 339.4285583496094),
        (93, 238.57142639160156, 355.71429443359375),
        (101, 236.2857208251953, 374.28570556640625),
        (109, 235.14285278320312, 396.5714416503906),
        (117, 236.57142639160156, 421.4285583496094),
        (125, 241.14285278320312, 451.4285583496094),
    ];
    let start = Instant::now();
    let mut tracker = VelocityTracker::new(VelocityTrackerKind::LeastSquares);
    for (time, x, y) in samples {
        tracker
                    .try_add_position(
            start + Duration::from_millis(time),
            Offset::new(x as f32, y as f32),
        )
                    .unwrap();
    }
    let estimate = tracker.estimate_at(start + Duration::from_millis(140));
    for (actual, expected) in [
        (estimate.pixels_per_second.x, 649.5),
        (estimate.pixels_per_second.y, 3890.3),
    ] {
        assert!(
            ((actual - expected) / expected).abs() < 0.001,
            "{actual} vs {expected}"
        );
    }
    assert_eq!(
        estimate.offset,
        Offset::new(
            samples[10].1 as f32 - samples[6].1 as f32,
            samples[10].2 as f32 - samples[6].2 as f32,
        ),
    );
}

#[test]
fn tracker_with_no_samples_has_zero_velocity() {
    let tracker = VelocityTracker::new(VelocityTrackerKind::LeastSquares);
    assert_eq!(
        tracker.estimate_at(Instant::now()).pixels_per_second,
        Offset::ZERO
    );
}

#[test]
fn all_velocity_strategies_stop_after_samples_go_stale() {
    let start = Instant::now();
    for kind in [
        VelocityTrackerKind::LeastSquares,
        VelocityTrackerKind::IosScrollViewFling,
        VelocityTrackerKind::MacOsScrollViewFling,
    ] {
        let mut tracker = VelocityTracker::new(kind);
        for seconds in 1..=10 {
            tracker
                    .try_add_position(
                start + Duration::from_secs(seconds),
                Offset::new(0.0, -(seconds as f32)),
            )
                    .unwrap();
        }
        let estimate =
            tracker.estimate_at(start + Duration::from_secs(10) + Duration::from_millis(100));
        assert_eq!(estimate.pixels_per_second, Offset::ZERO, "{kind:?}");
    }
}

#[test]
fn ios_consistent_motion_gives_consistent_velocity() {
    let start = Instant::now();
    let mut tracker = VelocityTracker::new(VelocityTrackerKind::IosScrollViewFling);
    for seconds in 1..=10 {
        let time = start + Duration::from_secs(seconds);
        tracker
                    .try_add_position(time, Offset::new(0.0, -(seconds as f32)))
                    .unwrap();
        let velocity = tracker.estimate_at(time).pixels_per_second;
        if seconds >= 4 {
            assert_eq!(velocity, Offset::new(0.0, -1.0));
        }
    }
}
