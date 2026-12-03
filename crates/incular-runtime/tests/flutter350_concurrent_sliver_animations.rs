//! Sibling sliver transitions are driven by the same frame clock.

use std::{cell::Cell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, Directionality, Sliver, SliverAnimatedOpacity, SliverCrossAxisGroup,
    SliverMainAxisGroup, SliverToBoxAdapter, TextDirection, Widget,
};

fn alphas(scene: &DisplayList) -> Vec<f32> {
    let mut values = scene
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::PushOpacity { alpha, .. } => Some(*alpha),
            _ => None,
        })
        .collect::<Vec<_>>();
    values.sort_by(f32::total_cmp);
    values
}

fn assert_layer_alpha(scene: &DisplayList, expected: [u8; 3]) {
    let normalized = expected.map(|alpha| f32::from(alpha) / 255.);
    assert_eq!(alphas(scene), normalized);
}

#[derive(Clone, Copy, Debug)]
enum Group {
    Viewport,
    MainAxis,
    CrossAxis,
}

#[test]
fn fades_in_a_viewport_share_frame_time() {
    check(Group::Viewport);
}

#[test]
fn fades_in_a_main_axis_group_share_frame_time() {
    check(Group::MainAxis);
}

#[test]
fn fades_in_a_cross_axis_group_share_frame_time() {
    check(Group::CrossAxis);
}

fn check(group: Group) {
    let ended = Rc::new([const { Cell::new(0) }; 3]);
    let view = |targets: [f32; 3]| -> Widget {
        let slivers = targets
            .into_iter()
            .enumerate()
            .map(|(i, target)| -> Box<dyn Sliver> {
                let ended = ended.clone();
                Box::new(
                    SliverAnimatedOpacity::new(
                        target,
                        Duration::from_millis(200),
                        SliverToBoxAdapter::new(Widget::box_(Size::new(50., 40.), Color::WHITE)),
                    )
                    .on_end(move || ended[i].set(ended[i].get() + 1)),
                )
            })
            .collect::<Vec<_>>();
        let slivers = match group {
            Group::Viewport => slivers,
            Group::MainAxis => vec![Box::new(SliverMainAxisGroup::new(slivers)) as Box<dyn Sliver>],
            Group::CrossAxis => {
                vec![Box::new(SliverCrossAxisGroup::new(slivers)) as Box<dyn Sliver>]
            }
        };
        Directionality::new(TextDirection::Ltr, CustomScrollView::new(slivers)).into()
    };

    let bounds = Constraints::tight(Size::new(400., 400.));
    let now = Instant::now();
    let mut runtime = Runtime::new(view([1.; 3])).unwrap();
    runtime.run_frame_at(bounds, now).unwrap();
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, view([0.2, 0.4, 0.6]))
        .unwrap();
    runtime
        .run_frame_at(bounds, now + Duration::from_millis(20))
        .unwrap();

    let (midpoint, stats) = runtime
        .run_frame_at(bounds, now + Duration::from_millis(120))
        .unwrap();
    assert!(stats.requested_another_frame, "group {group:?}");
    assert_layer_alpha(&midpoint, [153, 179, 204]);
    assert!(ended.iter().all(|v| v.get() == 0));

    let (endpoint, _) = runtime
        .run_frame_at(bounds, now + Duration::from_millis(220))
        .unwrap();
    assert_layer_alpha(&endpoint, [51, 102, 153]);
    runtime
        .run_frame_at(bounds, now + Duration::from_millis(236))
        .unwrap();
    assert!(
        ended.iter().all(|v| v.get() == 1),
        "group {group:?}: {ended:?}"
    );
}

#[test]
fn an_implicit_fade_reports_its_constrained_lane_extent_to_the_group() {
    use incular_config::Axis;
    use incular_core::{Offset, Rect};
    use incular_widgets::{SizedBox, SliverConstrainedCrossAxis};

    for axis in [Axis::Vertical, Axis::Horizontal] {
        let narrow = SliverAnimatedOpacity::new(
            0.5,
            Duration::from_millis(100),
            SliverConstrainedCrossAxis::new(
                100.,
                SliverToBoxAdapter::new(
                    Widget::from(SizedBox::square(40.)).with_key("narrow lane"),
                ),
            ),
        );
        let sibling =
            SliverToBoxAdapter::new(Widget::from(SizedBox::square(40.)).with_key("sibling lane"));
        let group = SliverCrossAxisGroup::new([
            Box::new(narrow) as Box<dyn Sliver>,
            Box::new(sibling) as Box<dyn Sliver>,
        ]);
        let viewport =
            CustomScrollView::new([Box::new(group) as Box<dyn Sliver>]).scroll_direction(axis);
        let scene = Directionality::new(TextDirection::Ltr, viewport);
        let mut runtime = Runtime::new(scene.into()).unwrap();
        runtime
            .run_frame(Constraints::tight(Size::new(300., 300.)))
            .unwrap();
        let tree = runtime.tree();
        let rect = |key| {
            tree.element_bounds(tree.element_with_key(&key).unwrap())
                .unwrap()
        };
        let (own, next) = match axis {
            Axis::Vertical => (
                Rect::from_origin_size(Offset::ZERO, Size::new(100., 40.)),
                Rect::from_origin_size(Offset::new(100., 0.), Size::new(150., 40.)),
            ),
            Axis::Horizontal => (
                Rect::from_origin_size(Offset::ZERO, Size::new(40., 100.)),
                Rect::from_origin_size(Offset::new(0., 100.), Size::new(40., 150.)),
            ),
        };
        assert_eq!(rect("narrow lane".into()), own, "{axis:?}");
        assert_eq!(rect("sibling lane".into()), next, "{axis:?}");
    }
}
