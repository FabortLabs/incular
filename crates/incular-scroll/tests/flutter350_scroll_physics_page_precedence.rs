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
    assert_eq!(
        physics,
        ScrollPhysics::PAGE.resolve_with_ambient(|| ScrollPhysics::BOUNCING)
    );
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
