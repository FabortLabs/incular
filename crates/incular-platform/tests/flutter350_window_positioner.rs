use incular_core::{Offset, Rect, Size};
use incular_platform::{
    WindowPositioner as Positioner, WindowPositionerAnchor as Anchor,
    WindowPositionerConstraintAdjustment as Adjust,
};

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn rules(flip: [bool; 2], slide: [bool; 2], resize: [bool; 2]) -> Adjust {
    Adjust {
        flip_x: flip[0],
        flip_y: flip[1],
        slide_x: slide[0],
        slide_y: slide[1],
        resize_x: resize[0],
        resize_y: resize[1],
    }
}

fn place(parent: Anchor, child: Anchor, offset: (f32, f32), adjust: Adjust) -> Positioner {
    Positioner::default()
        .parent_anchor(parent)
        .child_anchor(child)
        .offset(Offset::new(offset.0, offset.1))
        .constraint_adjustment(adjust)
}

#[test]
fn five_reference_offsets_are_clamped_to_the_parent_before_child_alignment() {
    use Anchor::{BottomLeft, BottomRight, TopLeft, TopRight};
    let parent = rect(200., 150., 400., 300.);
    let screen = rect(0., 0., 800., 600.);
    let child = Size::new(100., 50.);
    let none = [false; 2];
    let right = rules(none, [false, true], [true, false]);
    let above = rules(none, [true, false], none);
    for (policy, anchor, expected) in [
        (
            place(TopRight, TopLeft, (0., 0.), right),
            rect(590., 295., 10., 10.),
            rect(600., 295., 100., 50.),
        ),
        (
            place(TopRight, BottomRight, (0., 0.), above),
            rect(395., 140., 10., 10.),
            rect(305., 100., 100., 50.),
        ),
        (
            place(TopRight, TopLeft, (10., 0.), right),
            rect(590., 300., 10., 10.),
            rect(600., 300., 100., 50.),
        ),
        (
            place(TopRight, BottomRight, (0., -10.), above),
            rect(400., 150., 10., 10.),
            rect(310., 100., 100., 50.),
        ),
        (
            place(
                BottomLeft,
                TopRight,
                (-10., 10.),
                rules(none, none, [true; 2]),
            ),
            rect(190., 450., 10., 10.),
            rect(100., 450., 100., 50.),
        ),
    ] {
        assert_eq!(
            policy.place_window(child, anchor, parent, screen),
            expected,
            "{policy:?}"
        );
    }
}

#[test]
fn every_parent_and_child_anchor_align_the_same_physical_point() {
    use Anchor::*;
    let anchor = rect(120., 90., 20., 20.);
    let parent = rect(20., 40., 600., 400.);
    let screen = rect(0., 0., 640., 480.);
    let size = Size::new(300., 300.);
    let parent_points = [
        (Center, 130., 100.),
        (Top, 130., 90.),
        (Bottom, 130., 110.),
        (Left, 120., 100.),
        (Right, 140., 100.),
        (TopLeft, 120., 90.),
        (BottomLeft, 120., 110.),
        (TopRight, 140., 90.),
        (BottomRight, 140., 110.),
    ];
    let child_offsets = [
        (Center, 150., 150.),
        (Top, 150., 0.),
        (Bottom, 150., 300.),
        (Left, 0., 150.),
        (Right, 300., 150.),
        (TopLeft, 0., 0.),
        (BottomLeft, 0., 300.),
        (TopRight, 300., 0.),
        (BottomRight, 300., 300.),
    ];
    for (parent_anchor, x, y) in parent_points {
        for (child_anchor, dx, dy) in child_offsets {
            let policy = Positioner::default()
                .parent_anchor(parent_anchor)
                .child_anchor(child_anchor);
            assert_eq!(
                policy.place_window(size, anchor, parent, screen),
                rect(x - dx, y - dy, 300., 300.),
                "{parent_anchor:?} -> {child_anchor:?}",
            );
        }
    }
}

#[test]
fn flips_mirror_the_requested_offset_and_try_both_axes_before_sliding() {
    use Anchor::{BottomLeft, BottomRight, TopLeft, TopRight};
    let parent = rect(20., 40., 600., 400.);
    let screen = rect(0., 0., 640., 480.);
    let size = Size::new(300., 300.);
    for (parent_anchor, anchor, flips, expected) in [
        (
            TopRight,
            rect(610., 60., 10., 20.),
            [true, false],
            rect(268., 73., 300., 300.),
        ),
        (
            BottomLeft,
            rect(40., 420., 20., 20.),
            [false, true],
            rect(82., 107., 300., 300.),
        ),
        (
            BottomRight,
            rect(420., 420., 200., 20.),
            [true; 2],
            rect(78., 107., 300., 300.),
        ),
    ] {
        let policy = place(
            parent_anchor,
            TopLeft,
            (42., 13.),
            rules(flips, [false; 2], [false; 2]),
        );
        assert_eq!(policy.place_window(size, anchor, parent, screen), expected);
        let with_later_adjustments =
            policy.constraint_adjustment(rules(flips, [true; 2], [true; 2]));
        assert_eq!(
            with_later_adjustments.place_window(size, anchor, parent, screen),
            expected
        );
    }
}

#[test]
fn sliding_returns_a_full_size_child_at_each_work_area_boundary() {
    use Anchor::*;
    let parent = rect(20., 40., 600., 400.);
    let screen = rect(0., 0., 640., 480.);
    let size = Size::new(300., 300.);
    let none = [false; 2];
    for (a, b, anchor, slide, expected) in [
        (
            TopRight,
            TopLeft,
            rect(610., 60., 10., 20.),
            [true, false],
            rect(340., 60., 300., 300.),
        ),
        (
            TopLeft,
            TopRight,
            rect(20., 60., 20., 20.),
            [true, false],
            rect(0., 60., 300., 300.),
        ),
        (
            BottomLeft,
            TopLeft,
            rect(40., 420., 20., 20.),
            [false, true],
            rect(40., 180., 300., 300.),
        ),
        (
            TopLeft,
            BottomLeft,
            rect(20., 60., 600., 380.),
            [false, true],
            rect(20., 0., 300., 300.),
        ),
        (
            BottomLeft,
            TopLeft,
            rect(420., 420., 200., 20.),
            [true; 2],
            rect(340., 180., 300., 300.),
        ),
    ] {
        let policy = place(a, b, (0., 0.), rules(none, slide, none));
        assert_eq!(policy.place_window(size, anchor, parent, screen), expected);
    }
}

#[test]
fn resizing_keeps_only_the_intersection_on_requested_axes() {
    use Anchor::*;
    let parent = rect(20., 40., 600., 400.);
    let screen = rect(0., 0., 640., 480.);
    let size = Size::new(300., 300.);
    let none = [false; 2];
    for (a, b, anchor, resize, expected) in [
        (
            TopRight,
            TopLeft,
            rect(610., 60., 10., 20.),
            [true, false],
            rect(620., 60., 20., 300.),
        ),
        (
            TopLeft,
            TopRight,
            rect(20., 60., 20., 20.),
            [true, false],
            rect(0., 60., 20., 300.),
        ),
        (
            BottomLeft,
            TopLeft,
            rect(20., 60., 600., 380.),
            [false, true],
            rect(20., 440., 300., 40.),
        ),
        (
            TopLeft,
            BottomLeft,
            rect(20., 60., 600., 380.),
            [false, true],
            rect(20., 0., 300., 60.),
        ),
        (
            BottomRight,
            TopLeft,
            rect(420., 420., 200., 20.),
            [true; 2],
            rect(620., 440., 20., 40.),
        ),
    ] {
        let policy = place(a, b, (0., 0.), rules(none, none, resize));
        assert_eq!(policy.place_window(size, anchor, parent, screen), expected);
    }
}

#[test]
fn negative_monitor_coordinates_invalid_metrics_and_impossible_adjustment_are_explicit() {
    use Anchor::{TopLeft, TopRight};
    let screen = rect(-100., -100., 100., 100.);
    let parent = rect(-50., -50., 40., 40.);
    let anchor = rect(-20., -20., 10., 10.);
    let policy = place(
        TopRight,
        TopLeft,
        (0., 0.),
        rules([false; 2], [true, false], [false; 2]),
    );
    let size = Size::new(30., 8.);
    assert_eq!(
        policy.place_window(size, anchor, parent, screen),
        rect(-30., -20., 30., 8.)
    );
    assert_eq!(
        policy.place_window(Size::new(130., 8.), anchor, parent, screen),
        rect(-10., -20., 130., 8.)
    );
    assert_eq!(
        policy
            .offset(Offset::new(f32::NAN, 0.))
            .try_place_window(size, anchor, parent, screen),
        None
    );
    assert_eq!(
        policy.try_place_window(
            Size {
                width: -2.,
                height: 5.
            },
            anchor,
            parent,
            screen
        ),
        None
    );
}

#[test]
fn the_default_and_debug_view_keep_the_anchor_and_all_six_adjustments_visible() {
    assert_eq!(Positioner::default().parent_anchor, Anchor::Center);
    assert_eq!(Positioner::default().child_anchor, Anchor::Center);
    assert_eq!(Positioner::default().offset, Offset::ZERO);
    assert_eq!(
        Positioner::default().constraint_adjustment,
        Adjust::default()
    );
    let positioner = place(
        Anchor::TopLeft,
        Anchor::BottomRight,
        (1.2, 3.4),
        rules([true; 2], [true; 2], [true; 2]),
    );
    let debug = format!("{positioner:?}");
    assert!(debug.contains("parent_anchor: TopLeft"));
    assert!(debug.contains("child_anchor: BottomRight"));
    assert!(debug.contains("Offset { x: 1.2, y: 3.4 }"));
    for flag in [
        "flip_x", "flip_y", "slide_x", "slide_y", "resize_x", "resize_y",
    ] {
        assert!(debug.contains(&format!("{flag}: true")));
    }
    let parent = rect(-4., -3., 10., 6.);
    let screen = rect(-10., -10., 20., 20.);
    assert_eq!(
        Positioner::default().try_place_window(Size::ZERO, rect(30., -30., 0., 0.), parent, screen),
        Some(rect(6., -3., 0., 0.))
    );
}
