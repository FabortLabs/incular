use incular_config::{Axis, AxisDirection};
use incular_scroll::{
    ScrollController, ScrollDecelerationRate, ScrollMetrics, ScrollPhysics, ScrollSpringStep,
};

fn position() -> ScrollMetrics {
    ScrollMetrics {
        pixels: 95.,
        min_scroll_extent: 0.,
        max_scroll_extent: 100.,
        viewport_dimension: 100.,
        axis: Axis::Vertical,
        axis_direction: AxisDirection::Down,
        device_pixel_ratio: 1.,
        page_viewport_fraction: None,
    }
}

#[test]
fn always_scrollable_accepts_an_empty_position_with_or_without_clamping_parent() {
    let always = ScrollPhysics::ALWAYS_SCROLLABLE.resolve_with_ambient(|| ScrollPhysics::BOUNCING);
    assert!(always.should_accept_user_offset(0., 0., 0.));
    assert_eq!(always.apply_boundary_conditions(position(), 110.), Ok(0.));
    let parented = ScrollPhysics::ALWAYS_SCROLLABLE
        .parent(ScrollPhysics::CLAMPING)
        .resolve_with_ambient(|| ScrollPhysics::BOUNCING);
    assert!(parented.should_accept_user_offset(0., 0., 0.));
    assert_eq!(
        parented.apply_boundary_conditions(position(), 110.),
        Ok(10.)
    );
}

#[test]
fn never_scrollable_keeps_its_input_gate_and_uses_the_explicit_parent_boundary() {
    for physics in [
        ScrollPhysics::NEVER_SCROLLABLE,
        ScrollPhysics::NEVER_SCROLLABLE.parent(ScrollPhysics::CLAMPING),
    ] {
        assert!(!physics.should_accept_user_offset(20., 0., 100.));
        assert!(!physics.allows_implicit_scrolling());
    }
    let explicit = ScrollPhysics::NEVER_SCROLLABLE
        .parent(ScrollPhysics::CLAMPING)
        .resolve_with_ambient(|| ScrollPhysics::BOUNCING);
    assert_eq!(
        explicit.apply_boundary_conditions(position(), 110.),
        Ok(10.)
    );
}

#[test]
fn only_an_explicit_parent_resolves_the_boundary_of_a_transparent_wrapper() {
    let transparent = ScrollPhysics::NEVER_SCROLLABLE
        .parent(ScrollPhysics::ALWAYS_SCROLLABLE)
        .resolve_with_ambient(|| ScrollPhysics::BOUNCING);
    assert!(!transparent.should_accept_user_offset(20., 0., 100.));
    assert_eq!(
        transparent.apply_boundary_conditions(position(), 110.),
        Ok(0.)
    );
    let explicit = ScrollPhysics::NEVER_SCROLLABLE
        .parent(ScrollPhysics::ALWAYS_SCROLLABLE.parent(ScrollPhysics::CLAMPING))
        .resolve_with_ambient(|| ScrollPhysics::BOUNCING);
    assert!(!explicit.should_accept_user_offset(20., 0., 100.));
    assert_eq!(
        explicit.apply_boundary_conditions(position(), 110.),
        Ok(10.)
    );
}

#[test]
fn bouncing_defaults_and_explicit_fast_rate_survive_parent_clamping() {
    let normal = ScrollPhysics::BOUNCING;
    let fast = ScrollPhysics::CLAMPING
        .bouncing_with(ScrollDecelerationRate::Fast)
        .parent(ScrollPhysics::CLAMPING);
    assert_eq!(normal.apply_boundary_conditions(position(), 110.), Ok(0.));
    assert_eq!(fast.apply_boundary_conditions(position(), 110.), Ok(0.));
    assert_eq!(normal.deceleration_rate(), ScrollDecelerationRate::Normal);
    assert_eq!(fast.deceleration_rate(), ScrollDecelerationRate::Fast);
    assert_eq!(normal.friction_factor(0.), 0.52);
    assert_eq!(fast.friction_factor(0.), 0.26);
}

#[test]
fn clamping_retains_boundary_and_accepts_offsets_through_an_always_scrollable_parent() {
    let clamp = ScrollPhysics::CLAMPING;
    assert_eq!(clamp.apply_boundary_conditions(position(), 110.), Ok(10.));
    assert!(!clamp.should_accept_user_offset(0., 0., 0.));
    let parented = clamp.parent(ScrollPhysics::ALWAYS_SCROLLABLE);
    assert!(parented.should_accept_user_offset(0., 0., 0.));
    assert_eq!(
        parented.apply_boundary_conditions(position(), 110.),
        Ok(10.)
    );
}

#[test]
fn range_shorthand_keeps_the_prior_overscroll_when_the_extent_shrinks() {
    for (physics, expected) in [
        (ScrollPhysics::CLAMPING, 80.),
        (ScrollPhysics::CLAMPING.range_maintaining(), 100.),
        (
            ScrollPhysics::CLAMPING
                .range_maintaining()
                .parent(ScrollPhysics::CLAMPING),
            100.,
        ),
    ] {
        let controller = ScrollController::new();
        controller.update_extents(200., 100.).unwrap();
        // Recreate an activity 20px beyond the old 100px trailing edge.
        assert!(controller.apply_spring_step(ScrollSpringStep {
            position: 120.,
            velocity: 0.,
            settled: false,
        }));
        controller
            .update_extents_with_physics(180., 100., physics)
            .unwrap();
        assert_eq!(controller.offset(), expected);
    }
}

#[test]
fn update_compares_effective_policy_not_the_identity_of_its_parent() {
    let with_clamp = ScrollPhysics::BOUNCING.parent(ScrollPhysics::CLAMPING);
    let with_always = ScrollPhysics::BOUNCING.parent(ScrollPhysics::ALWAYS_SCROLLABLE);
    assert!(with_clamp.should_update(&with_always));
    assert!(!with_clamp.should_update(&ScrollPhysics::BOUNCING.parent(ScrollPhysics::CLAMPING)));
    // Flutter inspects the parent chain and reports this as changed; Incular
    // resolves both settings to exactly the same bounce/scrollability policy.
    assert!(!ScrollPhysics::BOUNCING.should_update(&with_clamp));
}

#[test]
fn flattened_composition_cannot_represent_clamping_over_bouncing_precedence() {
    let bounce = ScrollPhysics::BOUNCING;
    let clamp = ScrollPhysics::CLAMPING;
    assert_eq!(
        bounce
            .parent(clamp)
            .apply_boundary_conditions(position(), 110.),
        Ok(0.)
    );
    // In Flutter a ClampingScrollPhysics receiver still rejects the 10px
    // here. The legacy Rust composer treats clamping as its fallback value.
    assert_eq!(
        clamp
            .parent(bounce)
            .apply_boundary_conditions(position(), 110.),
        Ok(0.)
    );
}
