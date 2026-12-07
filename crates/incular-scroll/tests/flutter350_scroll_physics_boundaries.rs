use incular_config::{Axis, AxisDirection};
use incular_scroll::{BoundaryPhysics, ScrollDecelerationRate, ScrollMetrics, ScrollPhysics};

fn metrics(pixels: f32, max: f32, viewport: f32) -> ScrollMetrics {
    ScrollMetrics {
        pixels,
        min_scroll_extent: 0.,
        max_scroll_extent: max,
        viewport_dimension: viewport,
        axis: Axis::Vertical,
        axis_direction: AxisDirection::Down,
        device_pixel_ratio: 3.,
        page_viewport_fraction: None,
    }
}

#[test]
fn page_snapping_disallows_selection_edge_scroll_even_with_clamping() {
    assert!(ScrollPhysics::BOUNCING.allows_selection_edge_scrolling());
    let mut policy = ScrollPhysics::BOUNCING.page();
    assert!(!policy.allows_selection_edge_scrolling());
    policy.boundary = BoundaryPhysics::Clamping;
    assert!(!policy.allows_selection_edge_scrolling());
}

#[test]
fn pure_offsets_keep_normal_resistance_while_easing_on_both_edges() {
    let bouncing = ScrollPhysics::BOUNCING;
    for (start, proposed, expected) in [(-20., -10., -4.212), (1020., 10., 4.212)] {
        let actual = bouncing.apply_physics_to_user_offset(metrics(start, 1000., 100.), proposed);
        assert!(actual.abs() > 1. && actual.abs() < 10.);
        assert!((actual - expected).abs() < 1e-6);
    }

    let inside = metrics(300., 1000., 100.);
    assert_eq!(bouncing.apply_physics_to_user_offset(inside, 10.), 10.);
    assert_eq!(bouncing.apply_physics_to_user_offset(inside, -10.), -10.);
}

#[test]
fn friction_factor_samples_agree_for_normal_and_fast_deceleration() {
    let normal = ScrollPhysics::BOUNCING;
    let fast = ScrollPhysics::CLAMPING.bouncing_with(ScrollDecelerationRate::Fast);
    assert_eq!(normal.friction_factor(0.), 0.52);
    assert_eq!(fast.friction_factor(0.), 0.26);
    for (fraction, expected_normal, expected_fast) in [(0.4, 0.1872, 0.0936), (0.8, 0.0208, 0.0104)]
    {
        assert!((normal.friction_factor(fraction) - expected_normal).abs() < 1e-7);
        assert!((fast.friction_factor(fraction) - expected_fast).abs() < 1e-7);
    }
}

#[test]
fn redundant_clamping_call_returns_the_original_policy_position_and_proposal() {
    let clamping = ScrollPhysics::CLAMPING;
    let position = metrics(500., 1000., 0.);
    let error = clamping
        .apply_boundary_conditions(position, 500.)
        .unwrap_err();
    assert_eq!(error.physics, clamping);
    assert_eq!(error.metrics, position);
    assert_eq!(error.proposed_position, 500.);
    let message = error.to_string();
    assert!(message.contains("ClampingScrollPhysics.apply_boundary_conditions"));
    assert!(message.contains("500 equals the current position"));
    assert_eq!(
        ScrollPhysics::BOUNCING.apply_boundary_conditions(position, 500.),
        Ok(0.)
    );
}

#[test]
fn direct_clamping_boundary_rejects_only_the_signed_unusable_part() {
    let physics = ScrollPhysics::CLAMPING;
    for (before, after, rejected) in [
        (500., 430., 0.),
        (500., -16., -16.),
        (500., 1016., 16.),
        (0., -16., -16.),
        (1000., 1016., 16.),
        (-20., -23., -3.),
        (1020., 1023., 3.),
        (-20., -10., 0.),
        (1020., 1010., 0.),
        (-20., 1010., 10.),
        (1020., -10., -10.),
    ] {
        assert_eq!(
            physics.apply_boundary_conditions(metrics(before, 1000., 100.), after),
            Ok(rejected),
            "{before} -> {after}"
        );
    }
}

#[test]
fn same_resolved_physics_does_not_request_a_position_update() {
    let physics = ScrollPhysics::BOUNCING;
    assert!(!physics.should_update(&physics));
    assert!(!physics.should_update(&ScrollPhysics::clamping().bouncing()));
    assert!(physics.should_update(&ScrollPhysics::BOUNCING.always_scrollable()));
    // Range maintenance is a parameter of the policy, not another policy.
    assert!(!physics.should_update(&ScrollPhysics::BOUNCING.range_maintaining()));
}

#[test]
fn metric_aware_ballistics_use_the_view_density_for_stopping_tolerance() {
    let physics = ScrollPhysics::BOUNCING;
    let mut position = metrics(50., 0., 100.);
    position.device_pixel_ratio = 1.;
    let coarse = physics.release_for_metrics(position, 0.).unwrap();
    assert!(coarse.is_done(0.4));

    position.device_pixel_ratio = 3.;
    let fine = physics.release_for_metrics(position, 0.).unwrap();
    let ballistic = physics.ballistic_for_metrics(position, 0.).unwrap();
    assert_eq!(fine, ballistic);
    assert!(!fine.is_done(0.4));
    assert!(!fine.is_done(0.5));
    assert!(fine.is_done(0.6));
}
