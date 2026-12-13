use incular_config::{Axis, AxisDirection};
use incular_scroll::{
    ScrollController, ScrollDecelerationRate, ScrollMetrics, ScrollPhysics, ScrollPhysicsKind,
    ScrollSpringStep,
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
fn update_compares_the_composed_chain_like_flutter() {
    // Flutter's scroll_physics_test.dart :576.
    let physics = ScrollPhysics::BOUNCING;
    assert!(!physics.should_update(&physics));
    let with_clamp = ScrollPhysics::BOUNCING.parent(ScrollPhysics::CLAMPING);
    let with_always = ScrollPhysics::BOUNCING.parent(ScrollPhysics::ALWAYS_SCROLLABLE);
    assert!(with_clamp.should_update(&with_always));
    assert!(!with_clamp.should_update(&ScrollPhysics::BOUNCING.parent(ScrollPhysics::CLAMPING)));
    // A redundant clamping parent leaves the effective policy alone, but
    // the chain changed, so Flutter recreates the position.
    assert!(ScrollPhysics::BOUNCING.should_update(&with_clamp));
    // A bouncing policy compares its rate at every place in the chain.
    let fast = ScrollPhysics::CLAMPING.bouncing_with(ScrollDecelerationRate::Fast);
    assert!(fast.should_update(&ScrollPhysics::BOUNCING));
    assert!(
        ScrollPhysics::CLAMPING
            .apply_to(fast)
            .should_update(&ScrollPhysics::CLAMPING.apply_to(ScrollPhysics::BOUNCING))
    );
    // Parameters that are not a different policy reconfigure in place.
    assert!(!physics.should_update(&physics.with_device_pixel_ratio(3.)));
}

#[test]
fn stock_compositions_keep_their_order_and_the_fast_bounce() {
    // Flutter's scroll_physics_test.dart :67.
    let bounce = ScrollPhysics::BOUNCING;
    let clamp = ScrollPhysics::CLAMPING;
    let never = ScrollPhysics::NEVER_SCROLLABLE;
    let always = ScrollPhysics::ALWAYS_SCROLLABLE;
    let page = ScrollPhysics::PAGE;
    use ScrollPhysicsKind::{
        AlwaysScrollable as A, Clamping as C, NeverScrollable as N, Page as P,
    };
    let b = ScrollPhysicsKind::Bouncing(ScrollDecelerationRate::Normal);
    assert_eq!(
        bounce
            .apply_to(clamp.apply_to(never.apply_to(always.apply_to(page))))
            .chain(),
        [b, C, N, A, P]
    );
    assert_eq!(
        clamp
            .apply_to(never.apply_to(always.apply_to(page.apply_to(bounce))))
            .chain(),
        [C, N, A, P, b]
    );
    assert_eq!(
        never
            .apply_to(always.apply_to(page.apply_to(bounce.apply_to(clamp))))
            .chain(),
        [N, A, P, b, C]
    );
    assert_eq!(
        always
            .apply_to(page.apply_to(bounce.apply_to(clamp.apply_to(never))))
            .chain(),
        [A, P, b, C, N]
    );
    let order = page.apply_to(bounce.apply_to(clamp.apply_to(never.apply_to(always))));
    assert_eq!(order.chain(), [P, b, C, N, A]);
    assert_eq!(
        order.to_string(),
        concat!(
            "PageScrollPhysics -> BouncingScrollPhysics -> ClampingScrollPhysics -> ",
            "NeverScrollableScrollPhysics -> AlwaysScrollableScrollPhysics"
        )
    );
    let bounce_desktop = ScrollPhysics::CLAMPING.bouncing_with(ScrollDecelerationRate::Fast);
    let composed = bounce_desktop.apply_to(always);
    assert_eq!(
        composed.kind(),
        ScrollPhysicsKind::Bouncing(ScrollDecelerationRate::Fast)
    );
    assert_eq!(composed.deceleration_rate(), ScrollDecelerationRate::Fast);
    assert_eq!(
        composed.to_string(),
        "BouncingScrollPhysics -> AlwaysScrollableScrollPhysics"
    );
}

#[test]
fn clamping_keeps_boundaries_and_ballistics_but_inherits_bounce_input() {
    use incular_scroll::{BoundaryPhysics, FlingSimulationKind};
    let outside = ScrollMetrics {
        pixels: 120.,
        ..position()
    };
    let middle = ScrollMetrics {
        pixels: 50.,
        ..position()
    };
    for (rate, easing, tension, max_fling, mass) in [
        (ScrollDecelerationRate::Normal, 4.212, -3.328, 8000., 0.5),
        (ScrollDecelerationRate::Fast, 10., -1.664, 64000., 0.3),
    ] {
        let bounce = ScrollPhysics::clamping().bouncing_with(rate);
        let policy = ScrollPhysics::CLAMPING.apply_to(bounce);
        assert_eq!(policy, ScrollPhysics::CLAMPING.parent(bounce));
        assert_eq!(policy.boundary, BoundaryPhysics::Clamping);
        assert_eq!(policy.apply_boundary_conditions(position(), 110.), Ok(10.));
        assert_eq!(policy.apply_boundary_conditions(outside, 110.), Ok(0.));
        assert_eq!(policy.apply_boundary_conditions(outside, 125.), Ok(5.));
        assert_eq!(policy.apply_physics_to_user_offset(position(), -10.), -10.);
        assert!((policy.apply_physics_to_user_offset(outside, 10.) - easing).abs() < 1e-5);
        assert!((policy.apply_physics_to_user_offset(outside, -10.) - tension).abs() < 1e-5);
        assert_eq!(policy.min_fling_velocity(), 100.);
        assert_eq!(policy.max_fling_velocity(), max_fling);
        assert_eq!(policy.drag_start_distance_motion_threshold(), Some(3.5));
        assert_eq!(
            policy.carried_momentum(1500.),
            bounce.carried_momentum(1500.)
        );
        assert_eq!(policy.spring().mass, mass);
        assert_eq!(
            policy.ballistic_for_metrics(middle, 1000.).unwrap().kind(),
            FlingSimulationKind::Clamping
        );
        assert_eq!(
            policy.ballistic_for_metrics(outside, 750.).unwrap().kind(),
            FlingSimulationKind::Spring
        );

        let inward = policy.apply_delta_in_viewport(120., -10., 0., 100., 100.);
        assert!((inward.position - (120. - easing)).abs() < 1e-5);
        assert_eq!(inward.overscroll, 0.);
        let outward = policy.apply_delta_in_viewport(120., 10., 0., 100., 100.);
        assert_eq!(outward.position, 120.);
        assert!((outward.overscroll + tension).abs() < 1e-5);

        let transparent = ScrollPhysics::ALWAYS_SCROLLABLE.apply_to(policy);
        assert_eq!(
            transparent.apply_boundary_conditions(position(), 110.),
            Ok(10.)
        );
        assert_eq!(
            transparent.apply_physics_to_user_offset(outside, 10.),
            policy.apply_physics_to_user_offset(outside, 10.)
        );
    }
}

#[test]
fn reversing_precedence_keeps_the_outer_bounce_and_its_fast_rate() {
    use incular_scroll::FlingSimulationKind;
    let mixed = ScrollPhysics::clamping()
        .bouncing_with(ScrollDecelerationRate::Fast)
        .apply_to(ScrollPhysics::CLAMPING);
    let outside = ScrollMetrics {
        pixels: 120.,
        ..position()
    };
    let middle = ScrollMetrics {
        pixels: 50.,
        ..position()
    };
    assert_eq!(mixed.apply_boundary_conditions(position(), 110.), Ok(0.));
    assert_eq!(mixed.apply_physics_to_user_offset(outside, 10.), 10.);
    assert!((mixed.apply_physics_to_user_offset(outside, -10.) + 1.664).abs() < 1e-5);
    assert_eq!(mixed.min_fling_velocity(), 100.);
    assert_eq!(mixed.max_fling_velocity(), 64000.);
    assert_eq!(
        mixed.ballistic_for_metrics(middle, 1000.).unwrap().kind(),
        FlingSimulationKind::Bouncing
    );
}

#[test]
fn a_mixed_controller_eases_inward_without_teleporting_to_the_extent() {
    let controller = ScrollController::new();
    controller.update_extents(200., 100.).unwrap();
    assert!(controller.apply_spring_step(ScrollSpringStep {
        position: 120.,
        velocity: 0.,
        settled: false,
    }));
    let policy = ScrollPhysics::CLAMPING.apply_to(ScrollPhysics::BOUNCING);
    let outward = controller.apply_physics(policy, 10.);
    assert_eq!(controller.offset(), 120.);
    assert!((outward.overscroll - 3.328).abs() < 1e-5);
    let inward = controller.apply_physics(policy, -10.);
    assert!((controller.offset() - 115.788).abs() < 1e-5);
    assert_eq!(inward.overscroll, 0.);
}

#[test]
fn a_very_large_mixed_clamp_step_still_lands_exactly_on_a_finite_edge() {
    let policy = ScrollPhysics::CLAMPING.apply_to(ScrollPhysics::BOUNCING);
    let start = f32::MAX * 0.75;
    let edge = f32::MAX * 0.875;
    let result = policy.apply_delta_in_viewport(start, start, 0., edge, 100.);
    assert_eq!(result.position, edge);
    assert!(result.unconsumed.is_finite());
    assert_eq!(result.consumed, edge - start);
}

#[test]
fn inherited_user_rejection_does_not_reject_implicit_reveal() {
    let never = ScrollPhysics::NEVER_SCROLLABLE;
    let clamping = ScrollPhysics::CLAMPING.apply_to(never);
    let bouncing = ScrollPhysics::BOUNCING.apply_to(clamping);
    for outer in [clamping, bouncing] {
        assert!(!outer.should_accept_user_offset(35., 0., 400.));
        assert!(outer.allows_user_scrolling());
        assert!(outer.allows_implicit_scrolling());
        assert!(outer.allows_selection_edge_scrolling());
        assert_eq!(
            outer
                .apply_delta_in_viewport(35., 30., 0., 400., 100.)
                .position,
            35.
        );
    }
    let inner_clamping = never.apply_to(ScrollPhysics::CLAMPING);
    assert!(!inner_clamping.should_accept_user_offset(35., 0., 400.));
    assert!(!inner_clamping.allows_user_scrolling());
    assert!(!inner_clamping.allows_implicit_scrolling());

    let always = ScrollPhysics::ALWAYS_SCROLLABLE.apply_to(clamping);
    assert!(always.should_accept_user_offset(35., 0., 400.));
    assert!(always.allows_implicit_scrolling());

    for page in [
        ScrollPhysics::PAGE.apply_to(never),
        ScrollPhysics::PAGE.resolve_with_ambient(|| never),
    ] {
        assert!(!page.should_accept_user_offset(35., 0., 400.));
        assert!(page.allows_user_scrolling());
        assert!(!page.allows_implicit_scrolling());
        assert!(!page.allows_selection_edge_scrolling());
    }
    // A final explicit no-touch policy takes ownership of both flags.
    assert!(!clamping.never_scrollable().allows_implicit_scrolling());
}

#[test]
fn changing_extents_does_not_correct_pixels_during_a_nonzero_activity_velocity() {
    use incular_scroll::{ActivityOrigin, ScrollController};

    let physics = ScrollPhysics::CLAMPING.range_maintaining();
    for (velocity, expected) in [(0., 60.), (-300., 90.), (300., 90.)] {
        let controller = ScrollController::new();
        controller
            .update_extents_with_physics(200., 100., physics)
            .unwrap();
        assert!(controller.jump_to(90.));
        let activity = controller.start_owned_activity(ActivityOrigin::Animation);
        assert!(activity.set_velocity(velocity));
        controller
            .update_extents_with_physics(160., 100., physics)
            .unwrap();
        assert_eq!(controller.max_offset(), 60.);
        assert_eq!(controller.offset(), expected);
        assert!(activity.is_current());
        assert!(activity.finish());
    }
}

#[test]
fn stock_parent_order_preserves_observable_gates_bounds_and_release() {
    let bounce = ScrollPhysics::BOUNCING;
    let clamp = ScrollPhysics::CLAMPING;
    let never = ScrollPhysics::NEVER_SCROLLABLE;
    let always = ScrollPhysics::ALWAYS_SCROLLABLE;
    let page = ScrollPhysics::PAGE;
    let inner = ScrollMetrics {
        pixels: 40.,
        max_scroll_extent: 200.,
        ..position()
    };
    let edge = ScrollMetrics {
        pixels: 195.,
        ..inner
    };
    for (index, (physics, accepts, rejection, snaps, implicit)) in [
        (
            bounce.apply_to(clamp.apply_to(never.apply_to(always.apply_to(page)))),
            false,
            0.,
            false,
            true,
        ),
        (
            clamp.apply_to(never.apply_to(always.apply_to(page.apply_to(bounce)))),
            false,
            5.,
            false,
            true,
        ),
        (
            never.apply_to(always.apply_to(page.apply_to(bounce.apply_to(clamp)))),
            false,
            0.,
            true,
            false,
        ),
        (
            always.apply_to(page.apply_to(bounce.apply_to(clamp.apply_to(never)))),
            true,
            0.,
            true,
            true,
        ),
        (
            page.apply_to(bounce.apply_to(clamp.apply_to(never.apply_to(always)))),
            false,
            0.,
            true,
            false,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            physics.should_accept_user_offset(
                inner.pixels,
                inner.min_scroll_extent,
                inner.max_scroll_extent
            ),
            accepts,
            "acceptance in case {index}"
        );
        assert_eq!(
            physics.apply_boundary_conditions(edge, 205.),
            Ok(rejection),
            "boundary in case {index}"
        );
        assert_eq!(
            physics.allows_implicit_scrolling(),
            implicit,
            "implicit scrolling in case {index}"
        );
        assert!(
            !physics.allows_selection_edge_scrolling(),
            "selection scrolling in case {index}"
        );
        let settle = physics.release_for_metrics(inner, 0.);
        if snaps {
            let settle = settle.unwrap_or_else(|| panic!("missing page release in case {index}"));
            assert_eq!(settle.x(0.), 40., "release starts at the current position");
            assert!(settle.x(3.).abs() < 1e-5, "release settles on page zero");
        } else {
            assert!(settle.is_none(), "unexpected page release in case {index}");
        }
    }

    let fast = ScrollPhysics::clamping()
        .bouncing_with(ScrollDecelerationRate::Fast)
        .apply_to(always);
    assert_eq!(fast.friction_factor(0.), 0.26);
    assert_eq!(fast.spring().mass, 0.3);
}
