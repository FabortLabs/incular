//! Flutter 3.50.0 ensure_visible_test.dart, exact one-dimensional viewport bounds.
use incular_config::{Axis, Constraints};
use incular_core::{Color, Rect, Size, Transform as Affine, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{
    Center, Directionality, EnsureVisible, ListBody, ScrollController,
    ScrollPositionAlignmentPolicy, Scrollable, SingleChildScrollView, SizedBox, TextDirection,
    Transform, Widget,
    internal::{ElementId, Key},
};
use std::time::Duration;

struct Fixture {
    runtime: Runtime,
    now: Instant,
    controller: ScrollController,
    axis: Axis,
}

impl Fixture {
    fn new(axis: Axis, reverse: bool, rotated: bool) -> Self {
        let controller = ScrollController::new();
        let children = (0u64..7).map(|i| -> Widget {
            let leaf = || Widget::from(SizedBox::new().width(200.).height(200.));
            if !rotated {
                return leaf().with_key(Key::Value(i));
            }
            if i != 3 {
                return leaf();
            }
            let marker = Widget::box_(Size::new(100., 100.), Color::WHITE).with_key(Key::Value(0));
            SizedBox::new()
                .height(200.)
                .child(Center::new(Transform::new(
                    Affine::rotation(std::f32::consts::PI),
                    marker,
                )))
                .into()
        });
        let scene = Directionality::new(
            TextDirection::Ltr,
            Center::new(
                SizedBox::new().width(600.).height(400.).child(
                    SingleChildScrollView::new(ListBody::new(children).main_axis(axis))
                        .scroll_direction(axis)
                        .reverse(reverse)
                        .controller(controller.clone()),
                ),
            ),
        );
        let mut probe = Self {
            runtime: Runtime::new(scene.into()).unwrap(),
            now: Instant::now(),
            controller,
            axis,
        };
        probe.frame(0);
        probe
    }

    fn frame(&mut self, ms: u64) {
        self.now += Duration::from_millis(ms);
        self.runtime
            .run_frame_at(Constraints::tight(Size::new(800., 600.)), self.now)
            .unwrap();
    }

    fn target(&self, id: u64) -> ElementId {
        self.runtime
            .tree()
            .element_with_key(&Key::Value(id))
            .unwrap()
    }

    fn rect(&self, id: u64) -> Rect {
        self.runtime.tree().element_bounds(self.target(id)).unwrap()
    }

    fn edge(&self, id: u64, trailing: bool) -> f32 {
        let rect = self.rect(id);
        match self.axis {
            Axis::Vertical => rect.origin.y + if trailing { rect.size.height } else { 0. },
            Axis::Horizontal => rect.origin.x + if trailing { rect.size.width } else { 0. },
        }
    }

    fn reveal(&mut self, id: u64, options: EnsureVisible) {
        Scrollable::ensure_visible(self.runtime.tree(), self.target(id), options);
        self.frame(0);
    }

    fn animated_reveal(&mut self, id: u64) {
        self.reveal(id, EnsureVisible::new().duration(Duration::from_secs(1)));
        self.frame(1020);
    }
}

fn forward(axis: Axis, expected: [f32; 5]) {
    let mut p = Fixture::new(axis, false, false);
    let mut out = Vec::new();
    for (id, alignment, trailing) in [
        (3, 0., false),
        (6, 0., false),
        (4, 1., true),
        (0, 1., false),
    ] {
        p.reveal(id, EnsureVisible::new().alignment(alignment));
        out.push(p.edge(id, trailing));
    }
    p.animated_reveal(3);
    out.push(p.edge(3, false));
    assert_eq!(out, expected);
}

#[test]
fn vertical_alignment_clamping_and_animated_reveal() {
    forward(Axis::Vertical, [100., 300., 500., 100., 100.]);
}
#[test]
fn horizontal_alignment_clamping_and_animated_reveal() {
    forward(Axis::Horizontal, [100., 500., 700., 100., 100.]);
}

fn reverse(axis: Axis, mut expected: Vec<f32>, before: [f32; 2], after: [f32; 2]) {
    let mut p = Fixture::new(axis, true, false);
    let mut out = Vec::new();
    for (id, alignment, trailing) in [(3, 0., true), (0, 0., true), (2, 1., false), (6, 1., true)] {
        p.reveal(id, EnsureVisible::new().alignment(alignment));
        out.push(p.edge(id, trailing));
    }
    p.animated_reveal(3);
    out.push(p.edge(3, true));

    p.controller.jump_to(0.);
    p.frame(0);
    let (outlier, vertical) = if axis == Axis::Vertical {
        (4, true)
    } else {
        (3, false)
    };
    out.extend([p.edge(outlier, vertical), p.edge(6, vertical)]);
    let leading =
        EnsureVisible::new().alignment_policy(ScrollPositionAlignmentPolicy::KeepVisibleAtStart);
    p.reveal(6, leading.clone());
    p.reveal(5, leading.clone());
    if !vertical {
        p.reveal(4, leading.clone());
    }
    out.extend([p.edge(outlier, vertical), p.edge(6, vertical)]);
    p.reveal(outlier, leading);
    out.extend([p.edge(outlier, vertical), p.edge(6, vertical)]);
    p.reveal(
        6,
        EnsureVisible::new().alignment_policy(ScrollPositionAlignmentPolicy::KeepVisibleAtEnd),
    );
    out.extend([p.edge(outlier, vertical), p.edge(6, vertical)]);
    expected.extend(before);
    expected.extend(before);
    expected.extend(after);
    expected.extend(before);
    assert_eq!(out, expected);
}

#[test]
fn reversed_vertical_uses_logical_edges_for_all_policies() {
    reverse(
        Axis::Vertical,
        vec![500., 300., 100., 500., 500.],
        [100., 500.],
        [300., 700.],
    );
}
#[test]
fn reversed_horizontal_uses_logical_edges_for_all_policies() {
    reverse(
        Axis::Horizontal,
        vec![700., 300., 100., 700., 700.],
        [-100., 500.],
        [100., 700.],
    );
}

#[test]
fn rotated_child_reveals_transformed_bounds_at_both_edges() {
    let mut p = Fixture::new(Axis::Vertical, false, true);
    p.reveal(0, EnsureVisible::new());
    let start = p.edge(0, false); // Rotated local bottomRight is on the world top edge.
    p.reveal(0, EnsureVisible::new().alignment(1.));
    let end = p.edge(0, true); // Rotated local topLeft is on the world bottom edge.
    assert!(
        (start - 100.).abs() <= 0.1 && (end - 500.).abs() <= 0.1,
        "transformed edges {:?}",
        (start, end)
    );
}

fn scroll_window(scroll: impl Into<Widget>) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        Center::new(SizedBox::new().width(600.).height(400.).child(scroll)),
    )
    .into()
}

#[test]
fn nested_different_axis_scrollables_reveal_the_same_target_in_both() {
    use incular_core::Offset;
    use incular_widgets::{Column, Row};

    let inner = ScrollController::new();
    let outer = ScrollController::new();
    let rows = (0u64..7).map(|y| {
        Widget::from(Row::new((0u64..7).map(|x| {
            Widget::from(SizedBox::new().width(200.).height(200.)).with_key(Key::Value(y * 7 + x))
        })))
    });
    let inner_view = SingleChildScrollView::new(Column::new(rows)).controller(inner);
    let outer_view = SingleChildScrollView::new(inner_view)
        .scroll_direction(Axis::Horizontal)
        .controller(outer.clone());
    let mut probe = Fixture {
        runtime: Runtime::new(scroll_window(outer_view)).unwrap(),
        now: Instant::now(),
        controller: outer,
        axis: Axis::Horizontal,
    };
    probe.frame(0);
    let mut observed = Vec::new();
    for (x, y, alignment) in [
        (0, 0, 0.),
        (3, 0, 0.),
        (3, 0, 0.5),
        (6, 0, 0.),
        (0, 2, 0.),
        (3, 2, 0.),
        (3, 2, 0.5),
    ] {
        let key = y * 7 + x;
        probe.reveal(key, EnsureVisible::new().alignment(alignment));
        observed.push(probe.rect(key).origin);
    }
    assert_eq!(
        observed,
        [
            Offset::new(100., 100.),
            Offset::new(100., 100.),
            Offset::new(300., 100.),
            Offset::new(500., 100.),
            Offset::new(100., 100.),
            Offset::new(100., 100.),
            Offset::new(300., 200.),
        ]
    );
}

fn sliver_fixture(axis: Axis, controller: ScrollController, child: impl Into<Widget>) -> Fixture {
    let mut fixture = Fixture {
        runtime: Runtime::new(scroll_window(child)).unwrap(),
        now: Instant::now(),
        controller,
        axis,
    };
    fixture.frame(0);
    fixture
}

fn sized_item(id: u64) -> Widget {
    Widget::from(SizedBox::new().width(200.).height(200.)).with_key(Key::Value(id))
}

fn list_fixture(axis: Axis, reverse: bool, shrink_wrap: bool) -> Fixture {
    let controller = ScrollController::new();
    let list = incular_widgets::ListView::new((0..7).map(sized_item))
        .scroll_direction(axis)
        .reverse(reverse)
        .shrink_wrap(shrink_wrap)
        .controller(controller.clone());
    sliver_fixture(axis, controller, list)
}

fn list_forward(axis: Axis, shrink_wrap: bool, initial_offsets: [f32; 5], expected: [f32; 5]) {
    let mut probe = list_fixture(axis, false, shrink_wrap);
    let mut out = Vec::new();
    for (step, (id, align, trailing)) in [
        (3, 0., false),
        (6, 0., false),
        (4, 1., true),
        (0, 1., false),
        (3, 0., false),
    ]
    .into_iter()
    .enumerate()
    {
        probe.controller.jump_to(initial_offsets[step]);
        probe.frame(0);
        if probe
            .runtime
            .tree()
            .element_with_key(&Key::Value(id))
            .is_none()
        {
            out.push(None);
            continue;
        }
        if step == 4 {
            probe.animated_reveal(id);
        } else {
            probe.reveal(id, EnsureVisible::new().alignment(align));
        }
        out.push(
            probe
                .runtime
                .tree()
                .element_with_key(&Key::Value(id))
                .map(|_| probe.edge(id, trailing)),
        );
    }
    assert_eq!(
        out,
        expected.map(Some),
        "None represents an unmounted original target"
    );
}

#[test]
fn list_view_vertical_reveals_cached_targets_at_the_original_offsets() {
    list_forward(
        Axis::Vertical,
        false,
        [480., 1083., 735., 123., 523.],
        [100., 300., 500., 100., 100.],
    );
}
#[test]
fn list_view_horizontal_reveals_cached_targets_at_the_original_offsets() {
    list_forward(
        Axis::Horizontal,
        false,
        [23., 843., 415., 46., 211.],
        [100., 500., 700., 100., 100.],
    );
}

#[test]
fn shrink_wrapped_lists_on_both_axes_preserve_forward_reveal() {
    list_forward(
        Axis::Vertical,
        true,
        [480., 1083., 735., 123., 523.],
        [100., 300., 500., 100., 100.],
    );
    list_forward(
        Axis::Horizontal,
        true,
        [23., 843., 415., 46., 211.],
        [100., 500., 700., 100., 100.],
    );
}

fn list_reverse(axis: Axis, shrink_wrap: bool) {
    let mut p = list_fixture(axis, true, shrink_wrap);
    let viewport_end = if axis == Axis::Vertical { 500. } else { 700. };
    for (offset, id, alignment, trailing, expected) in [
        (211., 3, 0., true, viewport_end),
        (23., 0, 0., true, viewport_end),
        (230., 2, 1., false, 100.),
        (1083., 6, 1., true, 300.),
    ] {
        p.controller.jump_to(offset);
        p.frame(0);
        p.reveal(id, EnsureVisible::new().alignment(alignment));
        assert_eq!(
            p.edge(id, trailing),
            expected,
            "{axis:?}, shrink={shrink_wrap}, item={id}, starting offset={offset}"
        );
    }

    p.controller.jump_to(345.);
    p.frame(0);
    p.animated_reveal(3);
    assert_eq!(p.edge(3, true), viewport_end);

    p.controller.jump_to(0.);
    p.frame(0);
    let (outlier, use_trailing, before, after) = if axis == Axis::Vertical {
        (2, true, [100., 500.], [300., 700.])
    } else {
        (3, false, [-100., 500.], [100., 700.])
    };
    let read = |p: &Fixture| [p.edge(outlier, use_trailing), p.edge(0, use_trailing)];
    assert_eq!(read(&p), before);
    let start =
        EnsureVisible::new().alignment_policy(ScrollPositionAlignmentPolicy::KeepVisibleAtStart);
    for id in 0..outlier {
        p.reveal(id, start.clone());
    }
    assert_eq!(read(&p), before, "already-visible items must not scroll");
    p.reveal(outlier, start);
    assert_eq!(read(&p), after);
    p.reveal(
        0,
        EnsureVisible::new().alignment_policy(ScrollPositionAlignmentPolicy::KeepVisibleAtEnd),
    );
    assert_eq!(read(&p), before);
}

#[test]
fn reversed_lists_preserve_reveal_and_keep_visible_on_both_axes() {
    for axis in [Axis::Vertical, Axis::Horizontal] {
        list_reverse(axis, false);
    }
}

#[test]
fn reversed_shrink_wrapped_lists_preserve_reveal_and_keep_visible_on_both_axes() {
    for axis in [Axis::Vertical, Axis::Horizontal] {
        list_reverse(axis, true);
    }
}

#[test]
fn a_rotated_list_descendant_reveals_its_transformed_edges() {
    let controller = ScrollController::new();
    let rows = (0..7).map(|index| -> Widget {
        if index != 3 {
            return SizedBox::new().height(200.).into();
        }
        let marker = Widget::box_(Size::new(100., 100.), Color::WHITE).with_key(Key::Value(0));
        SizedBox::new()
            .height(200.)
            .child(Center::new(Transform::new(
                Affine::rotation(std::f32::consts::PI),
                marker,
            )))
            .into()
    });
    let list = incular_widgets::ListView::new(rows).controller(controller.clone());
    let mut p = sliver_fixture(Axis::Vertical, controller, list);
    p.controller.jump_to(321.);
    p.frame(0);
    p.reveal(0, EnsureVisible::new());
    assert!((p.edge(0, false) - 100.).abs() <= 0.1);
    p.reveal(0, EnsureVisible::new().alignment(1.));
    assert!((p.edge(0, true) - 500.).abs() <= 0.1);
}

fn centered_slivers(first: i64, last: i64, center: i64) -> Fixture {
    use incular_widgets::{Sliver, SliverToBoxAdapter, Viewport};
    let controller = ScrollController::new();
    let slivers = (first..=last).map(|index| -> Box<dyn Sliver> {
        let sliver = SliverToBoxAdapter::new(sized_item(index as u64));
        if index == center {
            Box::new(sliver.with_key("zero-sliver"))
        } else {
            Box::new(sliver)
        }
    });
    let viewport = Viewport::new(slivers)
        .controller(controller.clone())
        .center_key("zero-sliver");
    sliver_fixture(Axis::Vertical, controller, viewport)
}

#[test]
fn revealing_targets_on_the_negative_side_of_the_center_uses_signed_offsets() {
    let mut p = centered_slivers(0, 6, 4);
    for (offset, target, expected) in [(-125., 3, -200.), (-225., 2, -400.)] {
        p.controller.jump_to(offset);
        p.frame(0);
        p.reveal(target, EnsureVisible::new());
        assert_eq!(p.controller.offset(), expected);
    }
}

#[test]
fn centered_viewport_reveals_toward_both_extents_and_animates_in_both_directions() {
    let mut p = centered_slivers(-6, 6, 0);
    for (offset, target, alignment, trailing, expected) in [
        (480., 3, 0., false, 100.),
        (1083., 6, 0., false, 300.),
        (735., 4, 1., true, 500.),
        (123., 0, 1., true, 500.),
        (-480., -3, 0., false, 100.),
        (-1083., -6, 0., false, 100.),
        (-735., -4, 1., true, 500.),
    ] {
        p.controller.jump_to(offset);
        p.frame(0);
        p.reveal(target as u64, EnsureVisible::new().alignment(alignment));
        assert_eq!(
            p.edge(target as u64, trailing),
            expected,
            "initial offset={offset}, target={target}"
        );
    }
    for (offset, target) in [(523., 3_i64), (-523., -3)] {
        p.controller.jump_to(offset);
        p.frame(0);
        p.animated_reveal(target as u64);
        assert_eq!(p.edge(target as u64, false), 100.);
    }
}
