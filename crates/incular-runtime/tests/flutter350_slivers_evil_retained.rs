//! Centered viewport stress: driver traverses pinned, floating and padded slivers.
use std::time::{Duration, Instant};

use incular_animation::Curve;
use incular_config::{AxisDirection, Constraints, EdgeInsets, TextDirection};
use incular_core::{Color, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Column, CustomScrollView, Directionality, Expanded, GlowingOverscrollIndicator, RawScrollbar,
    ScrollBehavior, ScrollConfiguration, ScrollController, ScrollPhysics, SizedBox, Sliver,
    SliverHeaderScrollBehavior::{self, Floating, Pinned, Scroll},
    SliverList, SliverPadding, SliverPersistentHeader, SliverToBoxAdapter, Widget,
};

fn tile(height: f32) -> Box<dyn Sliver> {
    Box::new(SliverToBoxAdapter::new(SizedBox::new().height(height)))
}

fn header(maximum: f32, behavior: SliverHeaderScrollBehavior) -> impl Sliver {
    SliverPersistentHeader::with_delegate(16., maximum, |_, _| {
        Column::new([
            Widget::from(SizedBox::new().height(16.)),
            Widget::from(Expanded::new(SizedBox::new())),
        ])
    })
    .scroll_behavior(behavior)
}

#[test]
fn centered_sliver_chain_completes_long_and_short_drives_in_both_directions() {
    let controller = ScrollController::new();
    let center = "sliver center";
    let mut slivers: Vec<Box<dyn Sliver>> = vec![
        tile(5.),
        tile(520.),
        tile(520.),
        tile(520.),
        Box::new(header(150., Pinned)),
        tile(520.),
        Box::new(SliverPadding::new(
            EdgeInsets::all(50.),
            SliverToBoxAdapter::new(SizedBox::new().height(520.)),
        )),
        tile(520.),
        Box::new(header(150., Floating)),
        tile(520.),
        Box::new(SliverToBoxAdapter::new(SizedBox::new().height(520.)).with_key(center)),
        Box::new(header(150., Pinned)),
        tile(520.),
        tile(520.),
        tile(520.),
        Box::new(SliverPadding::new(
            EdgeInsets::all(50.),
            header(250., Pinned),
        )),
        tile(520.),
        Box::new(header(250., Pinned)),
        tile(5.),
        Box::new(header(250., Pinned)),
        tile(5.),
        Box::new(header(250., Pinned)),
        Box::new(header(250., Pinned)),
        tile(5.),
        Box::new(header(250., Pinned)),
        Box::new(header(250., Scroll)),
        tile(520.),
        Box::new(header(150., Floating)),
        tile(520.),
        Box::new(header(150., Floating)),
        tile(5.),
        Box::new(SliverList::list(
            (0..15).map(|_| SizedBox::new().height(50.)),
        )),
    ];
    slivers.extend([
        Box::new(header(250., Scroll)) as Box<dyn Sliver>,
        Box::new(header(250., Scroll)),
        Box::new(header(250., Scroll)),
        Box::new(SliverPadding::new(
            EdgeInsets::symmetric(50., 0.),
            SliverToBoxAdapter::new(SizedBox::new().height(520.)),
        )),
        tile(520.),
        tile(520.),
        tile(5.),
    ]);
    let viewport = CustomScrollView::new(slivers)
        .controller(controller.clone())
        .anchor(0.25)
        .center_key(center)
        .physics(ScrollPhysics::CLAMPING);
    let glow = GlowingOverscrollIndicator::new(AxisDirection::Down, Color::WHITE, viewport);
    let bar = RawScrollbar::new(controller.clone()).with_child(glow);
    let scene = Directionality::new(
        TextDirection::Ltr,
        ScrollConfiguration::new(bar)
            .behavior(ScrollBehavior::new().scrollbars(false).overscroll(false)),
    );
    let mut rt = Runtime::new(scene.into()).unwrap();
    let constraints = Constraints::tight(Size::new(800., 600.));
    let mut now = Instant::now();
    rt.run_frame_at(constraints, now).unwrap();
    let original = controller.metrics();
    assert!(original.min_scroll_extent < 0. && original.max_scroll_extent > 0.);
    let mut endpoints = Vec::new();
    for (target, seconds) in [
        (10_000., 60),
        (-10_000., 60),
        (10_000., 60),
        (-10_000., 1),
        (10_000., 1),
    ] {
        assert!(controller.animate_to(target, Duration::from_secs(seconds), Curve::Linear));
        for delta in [10, 10, 50] {
            now += Duration::from_millis(delta);
            rt.run_frame_at(constraints, now).unwrap();
        }
        let mut remaining = 520;
        while controller.current_activity_id().is_some() && remaining > 0 {
            now += Duration::from_millis(122);
            rt.run_frame_at(constraints, now).unwrap();
            assert!(controller.offset().is_finite());
            remaining -= 1;
        }
        assert!(remaining > 0, "did not settle at {target}");
        let metrics = controller.metrics();
        endpoints.push((
            controller.offset(),
            metrics.min_scroll_extent,
            metrics.max_scroll_extent,
        ));
        assert!(
            (metrics.min_scroll_extent..=metrics.max_scroll_extent).contains(&controller.offset())
        );
        rt.tree().verify_invariants().unwrap();
    }
    // Exact settle positions and viewport bounds observed in the pinned run.
    assert_eq!(
        endpoints,
        [8575., -3895., 8575., -3895., 8575.].map(|pixel| (pixel, -3895., 8575.))
    );
}
