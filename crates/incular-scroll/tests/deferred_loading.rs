//! Flutter's `ScrollPhysics.recommendDeferredLoading` and
//! `ScrollPosition.recommendDeferredLoading` (scroll-008): a position
//! recommends deferring expensive work while its activity velocity plus the
//! distance of a jump in the current frame exceeds the longest side of the
//! view in physical pixels.

use std::time::Instant;

use incular_scroll::{ActivityOrigin, ScrollController, ScrollPhysics};

#[test]
fn physics_defer_above_the_longest_physical_side() {
    for physics in [ScrollPhysics::CLAMPING, ScrollPhysics::BOUNCING] {
        assert!(!physics.recommend_deferred_loading(2000., 2000.));
        assert!(physics.recommend_deferred_loading(2000.5, 2000.));
        assert!(physics.recommend_deferred_loading(-2400., 2000.));
        assert!(!physics.recommend_deferred_loading(0., 2000.));
    }
}

#[test]
fn the_activity_velocity_lapses_with_its_activity() {
    let controller = ScrollController::new();
    assert_eq!(controller.activity_velocity(), 0.);
    assert!(!controller.recommend_deferred_loading(1000.));

    let activity = controller.start_owned_activity(ActivityOrigin::Animation);
    assert!(activity.set_velocity(-3000.));
    assert_eq!(controller.activity_velocity(), -3000.);
    assert!(controller.recommend_deferred_loading(1000.));
    assert!(!controller.recommend_deferred_loading(4000.));

    // A takeover starts with no velocity, and the stale token cannot set one.
    let takeover = controller.start_owned_activity(ActivityOrigin::Drag);
    assert_eq!(controller.activity_velocity(), 0.);
    assert!(!activity.set_velocity(5000.));
    assert_eq!(controller.activity_velocity(), 0.);

    assert!(takeover.set_velocity(2500.));
    assert!(takeover.finish());
    assert_eq!(controller.activity_velocity(), 0.);
    assert!(!controller.recommend_deferred_loading(1000.));
}

#[test]
fn a_jump_counts_as_velocity_until_the_frame_ends() {
    let controller = ScrollController::new();
    controller.update_extents(10_000., 100.).expect("extents");
    assert!(controller.jump_to(5000.));
    assert!(controller.recommend_deferred_loading(2000.));
    assert!(!controller.recommend_deferred_loading(6000.));
    // Flutter clears `_impliedVelocity` in a post-frame callback.
    incular_animation::scheduler::end_frame(Instant::now());
    assert!(!controller.recommend_deferred_loading(2000.));

    // A short jump stays below the threshold.
    assert!(controller.jump_to(4900.));
    assert!(!controller.recommend_deferred_loading(2000.));
    incular_animation::scheduler::end_frame(Instant::now());
}

#[test]
fn custom_composition_preserves_the_nearest_override_and_the_root_threshold() {
    use std::cell::Cell;

    use incular_scroll::ScrollMetrics;

    thread_local! {
        static CALLED: Cell<Option<(char, f32)>> = const { Cell::new(None) };
    }

    fn record(rule: char, velocity: f32, metrics: ScrollMetrics, side: f32) {
        assert_eq!(metrics.pixels, 40.);
        assert_eq!(metrics.min_scroll_extent, 0.);
        assert_eq!(metrics.max_scroll_extent, 200.);
        assert_eq!(metrics.viewport_dimension, 100.);
        assert_eq!(metrics.device_pixel_ratio, 2.);
        assert_eq!(side, 900.);
        CALLED.with(|called| assert_eq!(called.replace(Some((rule, velocity))), None));
    }

    let a = ScrollPhysics::custom("a");
    let b =
        ScrollPhysics::custom("b").with_deferred_loading_heuristic(|velocity, metrics, side| {
            record('b', velocity, metrics, side);
            true
        });
    let c = ScrollPhysics::custom("c");
    let d =
        ScrollPhysics::custom("d").with_deferred_loading_heuristic(|velocity, metrics, side| {
            record('d', velocity, metrics, side);
            false
        });
    let e =
        ScrollPhysics::custom("e").with_deferred_loading_heuristic(|velocity, metrics, side| {
            record('e', velocity, metrics, side);
            true
        });
    let local =
        ScrollPhysics::custom("a").with_deferred_loading_heuristic(|velocity, metrics, side| {
            record('a', velocity, metrics, side);
            false
        });
    let ab = a.apply_to(b);
    let abc = ab.apply_to(c);
    let de = d.apply_to(e);
    let abcde = abc.apply_to(de);
    // Flutter's TestScrollPhysics names: composition keeps every policy in
    // order, even those that do not change the effective behavior.
    let names = |physics: ScrollPhysics| {
        physics
            .chain()
            .iter()
            .map(|kind| kind.name())
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(names(a), "a");
    assert_eq!(names(ab), "a b");
    assert_eq!(names(abc), "a b c");
    assert_eq!(names(de), "d e");
    assert_eq!(names(abcde), "a b c d e");
    assert_eq!(abcde.to_string(), "a -> b -> c -> d -> e");

    let controller = ScrollController::new().with_initial_scroll_offset(40.);
    for (physics, velocity, expected, called) in [
        (ab, 75., true, Some('b')),
        (abcde, 75., true, Some('b')),
        (a.apply_to(c).apply_to(de), 1100., false, Some('d')),
        (local.apply_to(abcde), 1100., false, Some('a')),
        (a.apply_to(c), 900., false, None),
        (a.apply_to(c), -901., true, None),
        (ab, 75., true, Some('b')),
    ] {
        controller
            .update_extents_with_physics(300., 100., physics.with_device_pixel_ratio(2.))
            .unwrap();
        let activity = controller.start_owned_activity(ActivityOrigin::Animation);
        assert!(activity.set_velocity(velocity));
        assert_eq!(controller.recommend_deferred_loading(900.), expected);
        CALLED.with(|entry| assert_eq!(entry.take(), called.map(|rule| (rule, velocity))));
        assert!(activity.finish());
    }
}
