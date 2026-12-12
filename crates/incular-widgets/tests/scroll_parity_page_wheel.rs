//! Flutter parity regressions for `PageController` navigation (scroll-002),
//! `PageView.onPageChanged` (scroll-007), and `ListWheelScrollView` initial
//! selection and cross-axis centring (scroll-009, scroll-010).

use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_scroll::ScrollController;
use incular_widgets::{
    ChangeReportingBehavior, Directionality, ListView, ListWheelViewport, PageController, PageView,
    WheelChildDelegate, Widget, internal::WidgetTree,
};

fn numbered(count: usize) -> Vec<Widget> {
    (0..count)
        .map(|_| incular_widgets::SizedBox::new().width(300.).into())
        .collect()
}

/// Flutter `PageController.initialPage`: the first layout places the position
/// on the initial page, before any `jumpToPage`.
#[test]
fn initial_page_places_the_position_on_first_publication() {
    let page = PageController::new().with_initial_page(3);
    assert_eq!(page.page(), None);
    let view = PageView::new(numbered(5)).controller(page.clone());
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, view).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    assert_eq!(page.offset(), 2400.);
    assert_eq!(page.page(), Some(3.));
}

/// Flutter `jumpToPage` with `viewportFraction`: page n is `n * viewport *
/// fraction` pixels in, and `page` reads it back.
#[test]
fn jump_to_page_uses_viewport_fraction() {
    let page = PageController::new().with_viewport_fraction(0.5);
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            PageView::new(numbered(10)).controller(page.clone()),
        )
        .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();

    assert!(page.jump_to_page(2));
    assert_eq!(page.offset(), 800.);
    assert_eq!(page.page(), Some(2.));
}

#[test]
fn an_explicit_initial_queue_works_without_pretending_a_view_is_attached() {
    let page = PageController::new();
    assert_eq!(page.page(), None);
    assert!(!page.jump_to_page(2));
    assert!(page.queue_initial_page(1));

    page.update_extents(3000., 600.)
        .expect("free controller publishes");
    assert_eq!(page.offset(), 600.);
}

#[test]
fn changing_viewport_kind_cannot_send_page_commands_into_an_unrelated_list() {
    let scroll = ScrollController::new();
    let page = PageController::from(scroll.clone());
    let mut tree = WidgetTree::new();
    let list = || {
        let items = (0..20).map(|_| incular_widgets::SizedBox::new().height(100.));
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            ListView::new(items).controller(scroll.clone()),
        ))
    };
    let bounds = Constraints::tight(Size::new(800., 600.));
    let root = tree.mount(list()).unwrap();
    tree.layout(bounds).unwrap();

    assert!(scroll.has_clients());
    assert!(!page.jump_to_page(2));
    assert!(!page.animate_to_page(
        2,
        std::time::Duration::from_millis(300),
        incular_animation::Curve::Ease
    ));
    assert_eq!(scroll.offset(), 0.);

    tree.update(
        root,
        Directionality::new(
            TextDirection::Ltr,
            PageView::new(numbered(10)).controller(page.clone()),
        )
        .into(),
    )
    .unwrap();
    tree.layout(bounds).unwrap();
    assert!(page.jump_to_page(1));
    assert_eq!(page.page(), Some(1.));

    tree.update(root, list()).unwrap();
    tree.layout(bounds).unwrap();
    let list_offset = scroll.offset();
    assert!(!page.jump_to_page(0));
    assert_eq!(scroll.offset(), list_offset);
}

/// Flutter `page` is `null` until the position has a viewport.
#[test]
fn page_is_none_before_layout() {
    assert_eq!(PageController::new().page(), None);
}

/// `on_page_changed` reports each new rounded page once, starting from the
/// initial page so mounting never reports a change (Flutter `_lastReportedPage`).
#[test]
fn page_change_is_reported_once_per_rounded_page() {
    let page = PageController::new().with_initial_page(0);
    page.update_extents(3200., 800.)
        .expect("free controller publishes");

    assert_eq!(page.take_page_change(0., 3200., 800., 1.), None);
    assert_eq!(page.take_page_change(800., 3200., 800., 1.), Some(1));
    assert_eq!(page.take_page_change(820., 3200., 800., 1.), None);
    assert_eq!(page.take_page_change(1700., 3200., 800., 1.), Some(2));
}

/// Flutter `ListWheelViewport` seeds its last reported item with the initial
/// item, so the item the wheel starts on is not a selection change at mount.
#[test]
fn list_wheel_does_not_report_its_initial_item_at_mount() {
    let controller = ScrollController::new();
    let reports = Rc::new(Cell::new(0_u32));
    let mut viewport = ListWheelViewport::new(
        controller.clone(),
        50.0,
        WheelChildDelegate::children(numbered(12)),
    );
    let counter = reports.clone();
    viewport.set_selection_callback(
        ChangeReportingBehavior::OnScrollUpdate,
        Some(move |_index: usize| counter.set(counter.get() + 1)),
    );

    let layout = viewport
        .layout(Size::new(100.0, 200.0))
        .expect("free controller publishes");

    assert_eq!(layout.selected_index, Some(0));
    assert_eq!(reports.get(), 0);
}

/// Flutter centres wheel children on the cross axis when they are narrower
/// than the viewport (`ListWheelChildBoxDelegate` / `ListWheelViewport`).
#[test]
fn list_wheel_centres_narrow_children_on_the_cross_axis() {
    let controller = ScrollController::new();
    let mut viewport =
        ListWheelViewport::new(controller, 50.0, WheelChildDelegate::children(numbered(4)));

    let layout = viewport
        .layout_with_measure(Size::new(800.0, 200.0), |_, _| Size::new(300.0, 50.0))
        .expect("free controller publishes");

    let child = layout
        .children
        .first()
        .expect("the wheel materializes at least one child");
    assert_eq!(child.untransformed_rect.origin.x, 250.0);
}

#[test]
fn generic_page_release_reads_the_mounted_position_geometry() {
    use incular_scroll::{FlingSimulationKind, ScrollPhysics};

    for (fraction, offset, target) in [(0.75, 35., 75.), (1.25, 60., 137.5)] {
        let page = PageController::new().with_viewport_fraction(fraction);
        let mut tree = WidgetTree::new();
        tree.mount(
            Directionality::new(
                TextDirection::Ltr,
                PageView::new(numbered(6))
                    .controller(page.clone())
                    .page_snapping(false),
            )
            .into(),
        )
        .unwrap();
        let bounds = Constraints::tight(Size::new(100., 100.));
        tree.layout(bounds).unwrap();
        assert!(page.jump_to(offset));
        tree.layout(bounds).unwrap();
        let metrics = page.metrics();
        assert_eq!(metrics.pixels, offset);
        assert_eq!(metrics.viewport_dimension, 100.);
        assert_eq!(metrics.page_viewport_fraction, Some(fraction));
        let release = ScrollPhysics::PAGE
            .release_for_metrics(metrics, 300.)
            .unwrap();
        assert_eq!(release.kind(), FlingSimulationKind::Spring);
        assert_eq!(release.final_x(), target);
        tree.verify_invariants().unwrap();
    }
}

#[test]
fn page_release_from_mounted_overscroll_uses_the_bounded_page() {
    use incular_core::{Offset, PointerDeviceKind, PointerPhase};
    use incular_gestures::PointerEvent;
    use incular_scroll::{FlingSimulationKind, ScrollDecelerationRate, ScrollPhysics};
    use std::time::{Duration, Instant};

    let bounce = ScrollPhysics::BOUNCING.bouncing_with(ScrollDecelerationRate::Fast);
    let paging = ScrollPhysics::PAGE.apply_to(bounce);
    for (edge, outward, inward_speed, target) in
        [(12.5, 1., 300., 137.5), (637.5, -1., -300., 637.5)]
    {
        let page = PageController::new().with_viewport_fraction(1.25);
        let mut tree = WidgetTree::new();
        tree.mount(
            Directionality::new(
                TextDirection::Ltr,
                PageView::new(numbered(6))
                    .controller(page.clone())
                    .page_snapping(false)
                    .physics(bounce),
            )
            .into(),
        )
        .unwrap();
        let bounds = Constraints::tight(Size::new(100., 100.));
        tree.layout(bounds).unwrap();
        assert_eq!((page.min_offset(), page.max_offset()), (12.5, 637.5));
        let _ = page.jump_to(edge);
        tree.layout(bounds).unwrap();

        let start = Instant::now();
        for step in 0..=8 {
            tree.dispatch_pointer_gesture_in_window(
                0,
                1,
                PointerDeviceKind::Touch,
                PointerEvent {
                    phase: if step == 0 {
                        PointerPhase::Down
                    } else {
                        PointerPhase::Move
                    },
                    pointer: 1,
                    position: Offset::new(50. + 50. * step as f32 * outward, 50.),
                    time: start + Duration::from_millis(step * 16),
                },
            );
            tree.layout(bounds).unwrap();
        }
        let metrics = page.metrics();
        assert!(
            (metrics.pixels - edge) * -outward > 65.,
            "deep overscroll: {metrics:?}"
        );
        let inward = paging.release_for_metrics(metrics, inward_speed).unwrap();
        assert_eq!(inward.kind(), FlingSimulationKind::Spring);
        assert!((inward.x(0.) - metrics.pixels).abs() < 1e-4);
        assert_eq!(inward.final_x(), target);
        let outward = paging.release_for_metrics(metrics, -inward_speed).unwrap();
        assert_eq!(outward.kind(), FlingSimulationKind::Bouncing);
        tree.verify_invariants().unwrap();
    }
}

#[test]
fn oversized_pages_publish_centered_bounds_even_when_empty_or_reversed() {
    use incular_config::Axis;

    for axis in [Axis::Horizontal, Axis::Vertical] {
        for count in [0, 1, 6] {
            let page = PageController::new().with_viewport_fraction(1.25);
            let mut tree = WidgetTree::new();
            tree.mount(
                Directionality::new(
                    TextDirection::Ltr,
                    PageView::new(numbered(count))
                        .controller(page.clone())
                        .scroll_direction(axis)
                        .reverse(axis == Axis::Vertical)
                        .pad_ends(axis == Axis::Horizontal),
                )
                .into(),
            )
            .unwrap();
            tree.layout(Constraints::tight(Size::new(100., 100.)))
                .unwrap();
            assert_eq!(page.min_offset(), 12.5);
            assert_eq!(page.max_offset(), if count < 2 { 12.5 } else { 637.5 });
            assert_eq!(page.offset(), 12.5);
            tree.verify_invariants().unwrap();
        }
    }
}

fn page_parent_release(
    metrics: incular_scroll::ScrollMetrics,
    _: f32,
) -> Option<incular_scroll::FlingSimulation> {
    Some(incular_scroll::FlingSimulation::curved(
        metrics.pixels,
        metrics.pixels + if metrics.pixels <= 0. { 20. } else { -20. },
        1.,
        incular_animation::Curves::LINEAR,
    ))
}

#[test]
fn mounted_page_view_composes_snapping_over_explicit_or_ambient_custom_physics() {
    use incular_scroll::{FlingSimulationKind, ScrollPhysics};
    use incular_widgets::ScrollBehavior;

    let parent = ScrollPhysics::CLAMPING.with_ballistic_factory(page_parent_release);
    for explicit in [true, false] {
        for snapping in [true, false] {
            let page = PageController::new().with_viewport_fraction(0.75);
            let view = PageView::new(numbered(6))
                .controller(page.clone())
                .page_snapping(snapping);
            let view = if explicit {
                view.physics(parent)
            } else {
                view.scroll_behavior(ScrollBehavior::new().physics(parent))
            };
            let mut tree = WidgetTree::new();
            tree.mount(Directionality::new(TextDirection::Ltr, view).into())
                .unwrap();
            let bounds = Constraints::tight(Size::new(100., 100.));
            tree.layout(bounds).unwrap();
            let lease = page.attachment_id().unwrap();
            assert!(page.jump_to(35.));
            tree.layout(bounds).unwrap();
            let policy = page.attached_physics();
            let release = policy.release_for_metrics(page.metrics(), 300.).unwrap();
            assert_eq!(
                release.kind(),
                if snapping {
                    FlingSimulationKind::Spring
                } else {
                    FlingSimulationKind::Driven
                },
                "explicit={explicit}, snapping={snapping}",
            );
            assert_eq!(release.final_x(), if snapping { 75. } else { 15. });
            assert!(page.jump_to(0.));
            tree.layout(bounds).unwrap();
            let edge_release = policy.release_for_metrics(page.metrics(), -300.).unwrap();
            assert_eq!(edge_release.kind(), FlingSimulationKind::Driven);
            assert_eq!(edge_release.x(0.25), 5.);
            assert_eq!(page.attachment_id(), Some(lease));
            tree.verify_invariants().unwrap();
        }
    }
}

#[test]
fn mounted_page_change_uses_notification_metrics_not_the_centered_controller_page() {
    for (fraction, offsets, expected_pages) in [
        (2.0, [90., 110., 90.], [0.2, 0.3, 0.2]),
        (1.0, [49., 50., 49.], [0.49, 0.5, 0.49]),
    ] {
        let page = PageController::new().with_viewport_fraction(fraction);
        let reports = Rc::new(std::cell::RefCell::new(Vec::new()));
        let captured = reports.clone();
        let view = PageView::new(numbered(5))
            .controller(page.clone())
            .page_snapping(false)
            .on_page_changed(move |index| captured.borrow_mut().push(index));
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(TextDirection::Ltr, view).into())
            .unwrap();
        let bounds = Constraints::tight(Size::new(100., 100.));
        tree.layout(bounds).unwrap();
        assert_eq!(page.offset(), if fraction == 2.0 { 50. } else { 0. });
        assert!(reports.borrow().is_empty());
        for ((offset, expected), expected_reports) in
            offsets
                .into_iter()
                .zip(expected_pages)
                .zip([&[][..], &[1][..], &[1, 0][..]])
        {
            assert!(page.jump_to(offset));
            tree.layout(bounds).unwrap();
            assert!((page.page().unwrap() - expected).abs() < 0.0001);
            assert_eq!(
                reports.borrow().as_slice(),
                expected_reports,
                "fraction={fraction}",
            );
        }
    }
}
