use std::{cell::RefCell, rc::Rc};

use incular_config::Axis;
use incular_scroll::{
    MetricOwner, MetricWriteError, ScrollBounds, ScrollController, ScrollNotificationType,
    ScrollPhysics, ViewportMetricsUpdate,
};

fn metrics(extent: f32) -> ViewportMetricsUpdate {
    ViewportMetricsUpdate::with_axis(
        0.,
        600.,
        Axis::Vertical,
        false,
        ScrollPhysics::clamping().fixed_extent_snapping(extent),
    )
    .with_fixed_item_extent(extent)
}

#[test]
fn attached_negative_only_fixed_position_starts_and_clamps_at_signed_endpoints() {
    let controller = ScrollController::new().with_signed_fixed_initial_item(-10, Some(50.));
    assert_eq!(controller.signed_fixed_initial_item(), Some(-10));
    assert_eq!(controller.fixed_initial_item(), None);
    let lease = controller.try_attach(MetricOwner::of_tree(1)).unwrap();
    let reports = Rc::new(RefCell::new(Vec::new()));
    let seen = reports.clone();
    let _listener = controller.add_listener(move |notification| {
        seen.borrow_mut().push(notification.kind);
        false
    });
    let bounds = ScrollBounds::new(-1500., -500.).unwrap();
    lease
        .update_extents_with_bounds(metrics(100.), bounds)
        .unwrap();
    assert_eq!(
        (
            controller.min_offset(),
            controller.offset(),
            controller.max_offset()
        ),
        (-1500., -1000., -500.)
    );
    assert_eq!(controller.content_extent(), 1600.);
    assert_eq!(controller.attached_fixed_item_extent(), Some(100.));
    assert_eq!(
        reports.borrow().as_slice(),
        [ScrollNotificationType::Metrics]
    );

    controller.apply_physics(ScrollPhysics::clamping(), 2000.);
    assert_eq!(controller.offset(), -500.);
    controller.apply_physics(ScrollPhysics::clamping(), -4000.);
    assert_eq!(controller.offset(), -1500.);

    // Same-sized but shifted endpoints are still new metrics.
    reports.borrow_mut().clear();
    lease
        .update_extents_with_bounds(metrics(100.), ScrollBounds::new(-1400., -400.).unwrap())
        .unwrap();
    assert_eq!(
        (
            controller.min_offset(),
            controller.offset(),
            controller.max_offset()
        ),
        (-1400., -1400., -400.)
    );
    assert_eq!(
        reports.borrow().as_slice(),
        [ScrollNotificationType::Metrics]
    );

    assert!(lease.release());
    let next = controller.try_attach(MetricOwner::of_tree(2)).unwrap();
    next.update_extents_with_bounds(metrics(100.), bounds)
        .unwrap();
    assert_eq!(controller.offset(), -1000.);
    assert_eq!(
        lease.update_extents_with_bounds(metrics(200.), bounds),
        Err(MetricWriteError::StaleAttachment)
    );
    assert_eq!(controller.offset(), -1000.);
}

#[test]
fn headless_open_fixed_range_accepts_far_negative_and_positive_positions() {
    let controller = ScrollController::new().with_signed_fixed_initial_item(0, None);
    let bounds = ScrollBounds::new(f32::NEG_INFINITY, f32::INFINITY).unwrap();
    controller
        .try_publish_viewport_metrics_with_bounds(metrics(100.), bounds)
        .unwrap();
    assert_eq!(controller.min_offset(), f32::NEG_INFINITY);
    assert_eq!(controller.max_offset(), f32::INFINITY);
    for offset in [-100_000., 100_000.] {
        assert!(controller.jump_to(offset));
        assert_eq!(controller.offset(), offset);
        assert!(!controller.metrics().out_of_range());
    }
}

#[test]
fn explicit_bounds_reject_nan_reversed_or_entirely_infinite_positions() {
    assert!(ScrollBounds::new(f32::NAN, 0.).is_none());
    assert!(ScrollBounds::new(0., f32::NAN).is_none());
    assert!(ScrollBounds::new(-500., -1500.).is_none());
    assert!(ScrollBounds::new(f32::INFINITY, f32::INFINITY).is_none());
    assert!(ScrollBounds::new(f32::NEG_INFINITY, f32::NEG_INFINITY).is_none());
    assert!(ScrollBounds::new(-500., -500.).is_some());
}
