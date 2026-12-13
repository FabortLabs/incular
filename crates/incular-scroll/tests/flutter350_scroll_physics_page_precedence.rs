use incular_config::{Axis, AxisDirection};
use incular_scroll::{FlingSimulationKind, ScrollMetrics, ScrollPhysics};

#[test]
fn simple_clamping_owns_ballistics_while_inheriting_the_page_edge_gate() {
    let position = position(35.);
    let page = ScrollPhysics::PAGE;
    let clamping = ScrollPhysics::CLAMPING.apply_to(page);
    let paging = page.apply_to(ScrollPhysics::CLAMPING);
    let clamp_release = clamping.release_for_metrics(position, 300.).unwrap();
    let page_release = paging.release_for_metrics(position, 300.).unwrap();
    assert_eq!(clamp_release.kind(), FlingSimulationKind::Clamping);
    assert_eq!(page_release.kind(), FlingSimulationKind::Spring);
    assert_eq!(page_release.x(10.), 100.);
    assert!(!clamping.allows_selection_edge_scrolling());
    assert!(!paging.allows_selection_edge_scrolling());
    assert!(clamping.allows_implicit_scrolling());
    assert!(!paging.allows_implicit_scrolling());
}

fn position(pixels: f32) -> ScrollMetrics {
    ScrollMetrics {
        pixels,
        min_scroll_extent: 0.,
        max_scroll_extent: 400.,
        viewport_dimension: 100.,
        axis: Axis::Vertical,
        axis_direction: AxisDirection::Down,
        device_pixel_ratio: 1.,
        page_viewport_fraction: None,
    }
}

#[test]
fn explicit_bouncing_wins_over_a_page_ancestor_without_losing_the_edge_gate() {
    let physics = ScrollPhysics::BOUNCING.apply_to(ScrollPhysics::PAGE);
    let release = physics.release_for_metrics(position(35.), 300.).unwrap();
    assert_eq!(release.kind(), FlingSimulationKind::Bouncing);
    assert!(physics.allows_implicit_scrolling());
    assert!(!physics.allows_selection_edge_scrolling());

    // A second clamping wrapper still sees the gate through bouncing.
    let layered = ScrollPhysics::CLAMPING.apply_to(physics);
    assert!(!layered.allows_selection_edge_scrolling());
    assert!(layered.should_update(&ScrollPhysics::CLAMPING.apply_to(ScrollPhysics::BOUNCING)));
}

#[test]
fn page_over_bouncing_snaps_in_range_and_defers_outward_motion_at_the_edge() {
    let physics = ScrollPhysics::PAGE.apply_to(ScrollPhysics::BOUNCING);
    let release = physics.release_for_metrics(position(35.), 300.).unwrap();
    assert_eq!(release.kind(), FlingSimulationKind::Spring);
    assert_eq!(release.x(10.), 100.);
    let edge_release = physics.release_for_metrics(position(400.), 300.).unwrap();
    assert_eq!(edge_release.kind(), FlingSimulationKind::Bouncing);
    assert_eq!(
        physics.apply_boundary_conditions(position(400.), 410.),
        Ok(0.)
    );
    assert!(!physics.allows_selection_edge_scrolling());
    assert!(!physics.allows_implicit_scrolling());
    // An explicit bouncing parent and ambient bounce resolve alike; only
    // the explicit parent is part of the composed chain.
    let ambient = ScrollPhysics::PAGE.resolve_with_ambient(|| ScrollPhysics::BOUNCING);
    assert_eq!(
        (physics.scrollability, physics.boundary, physics.snap),
        (ambient.scrollability, ambient.boundary, ambient.snap)
    );
    assert_eq!(
        physics.to_string(),
        "PageScrollPhysics -> BouncingScrollPhysics"
    );
    assert_eq!(ambient.to_string(), "PageScrollPhysics");
}

#[test]
fn scrollability_wrappers_inherit_page_release_but_own_implicit_policy() {
    for (receiver, implicit) in [
        (ScrollPhysics::ALWAYS_SCROLLABLE, true),
        (ScrollPhysics::NEVER_SCROLLABLE, false),
    ] {
        for physics in [
            receiver.apply_to(ScrollPhysics::PAGE),
            receiver.resolve_with_ambient(|| ScrollPhysics::PAGE),
        ] {
            let release = physics.release_for_metrics(position(35.), 300.).unwrap();
            assert_eq!(release.kind(), FlingSimulationKind::Spring);
            assert_eq!(release.x(10.), 100.);
            assert_eq!(physics.allows_implicit_scrolling(), implicit);
            assert!(!physics.allows_selection_edge_scrolling());
        }
    }
}

#[test]
fn page_release_uses_live_metrics_fraction_before_the_policy_default() {
    let generic = ScrollPhysics::PAGE;
    let stale_geometry = ScrollPhysics::PAGE.with_page_viewport_fraction(0.5);
    for (fraction, pixels, target) in [(0.75, 35., 75.), (1.25, 60., 137.5)] {
        let mut live = position(pixels);
        live.page_viewport_fraction = Some(fraction);
        for policy in [
            generic,
            stale_geometry,
            ScrollPhysics::ALWAYS_SCROLLABLE.apply_to(generic),
        ] {
            let release = policy.release_for_metrics(live, 300.).unwrap();
            assert_eq!(release.kind(), FlingSimulationKind::Spring);
            assert_eq!(release.final_x(), target);
        }
        let fixed = ScrollPhysics::CLAMPING.page_snapping(65.);
        assert_eq!(
            fixed.release_for_metrics(live, 300.).unwrap().final_x(),
            65.
        );
        let ordinary = ScrollPhysics::PAGE
            .release_for_metrics(position(pixels), 300.)
            .unwrap();
        assert_eq!(ordinary.final_x(), 100.);
    }
    // Callers without live page geometry keep the configured fraction.
    let fallback = stale_geometry
        .release_for_metrics(position(35.), 300.)
        .unwrap();
    assert_eq!(fallback.final_x(), 50.);
    let mut invalid = position(35.);
    invalid.page_viewport_fraction = Some(f32::NAN);
    assert_eq!(
        stale_geometry
            .release_for_metrics(invalid, 300.)
            .unwrap()
            .final_x(),
        50.
    );
}

#[test]
fn page_release_from_deep_overscroll_targets_from_the_nearest_bounded_page() {
    let physics = ScrollPhysics::PAGE.apply_to(ScrollPhysics::BOUNCING);
    for (pixels, inward_velocity, target) in [(-120., 300., 137.5), (770., -300., 637.5)] {
        let live = ScrollMetrics {
            pixels,
            min_scroll_extent: 12.5,
            max_scroll_extent: 637.5,
            page_viewport_fraction: Some(1.25),
            ..position(pixels)
        };
        let spring = physics.release_for_metrics(live, inward_velocity).unwrap();
        assert_eq!(spring.kind(), FlingSimulationKind::Spring);
        assert_eq!(spring.x(0.), pixels);
        assert_eq!(spring.final_x(), target);

        let outward = physics.release_for_metrics(live, -inward_velocity).unwrap();
        assert_eq!(outward.kind(), FlingSimulationKind::Bouncing);
    }
}

fn custom_edge_release(metrics: ScrollMetrics, _: f32) -> Option<incular_scroll::FlingSimulation> {
    let delta = if metrics.pixels <= 0. { 20. } else { -20. };
    Some(incular_scroll::FlingSimulation::curved(
        metrics.pixels,
        metrics.pixels + delta,
        1.,
        incular_animation::Curves::LINEAR,
    ))
}

#[test]
fn page_uses_the_custom_parent_only_when_the_release_points_outward_at_an_edge() {
    let parent = ScrollPhysics::CLAMPING.with_ballistic_factory(custom_edge_release);
    let page = ScrollPhysics::PAGE.apply_to(parent);
    for policy in [
        page,
        ScrollPhysics::ALWAYS_SCROLLABLE.apply_to(page),
        ScrollPhysics::NEVER_SCROLLABLE.apply_to(page),
        ScrollPhysics::PAGE.resolve_with_ambient(|| parent),
    ] {
        let inside = policy.release_for_metrics(position(35.), 300.).unwrap();
        assert_eq!(inside.kind(), FlingSimulationKind::Spring);
        assert_eq!(inside.x(10.), 100.);
        for (pixels, velocity, quarter) in [
            (0., -300., 5.),
            (-35., 0., -30.),
            (400., 300., 395.),
            (435., 0., 430.),
        ] {
            let release = policy
                .release_for_metrics(position(pixels), velocity)
                .unwrap();
            assert_eq!(release.kind(), FlingSimulationKind::Driven);
            assert_eq!(release.x(0.25), quarter);
        }
        for (pixels, velocity, target) in [(-35., 300., 0.), (435., -300., 400.)] {
            let release = policy
                .release_for_metrics(position(pixels), velocity)
                .unwrap();
            assert_eq!(release.kind(), FlingSimulationKind::Spring);
            assert_eq!(release.x(10.), target);
        }
    }
    let stopping =
        ScrollPhysics::PAGE.apply_to(ScrollPhysics::CLAMPING.with_ballistic_factory(|_, _| None));
    assert!(stopping.release_for_metrics(position(-35.), 0.).is_none());
    assert_eq!(
        page.with_ballistic_factory(custom_edge_release)
            .release_for_metrics(position(35.), 300.)
            .unwrap()
            .kind(),
        FlingSimulationKind::Driven,
    );
}
