use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Axis, Constraints};
use incular_core::{
    Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    Center, Directionality, GestureDetector, HitTestBehavior, RawPointerEvent, ScrollController,
    ShrinkWrappingViewport, SizedBox, Sliver, SliverToBoxAdapter, TextDirection, Viewport, Widget,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn frame(runtime: &mut Runtime) {
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
}

fn check(axis: Axis, reverse: bool, shrink_wrap: bool) {
    let controller = ScrollController::new();
    let taps = Rc::new(RefCell::new(Vec::new()));
    let slivers = (0..5_u64)
        .map(|index| {
            let size = match axis {
                Axis::Vertical => Size::new(100., 400.),
                Axis::Horizontal => Size::new(400., 100.),
            };
            let observed = taps.clone();
            let tap = GestureDetector::new(SizedBox::from_size(size))
                .behavior(HitTestBehavior::Opaque)
                .on_tap(move || observed.borrow_mut().push(index));
            let child = Widget::from(tap).with_key(index);
            Box::new(SliverToBoxAdapter::new(child)) as Box<dyn Sliver>
        })
        .collect::<Vec<_>>();
    let viewport = if shrink_wrap {
        Widget::from(
            ShrinkWrappingViewport::new(slivers)
                .axis_direction(axis)
                .reverse(reverse)
                .controller(controller.clone()),
        )
    } else {
        Widget::from(
            Viewport::new(slivers)
                .axis_direction(axis)
                .reverse(reverse)
                .controller(controller.clone()),
        )
    }
    .with_key("viewport");
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, viewport).into()).unwrap();
    for offset in [0., 200., 600., 900.] {
        if offset != 0. {
            assert!(controller.jump_to(offset));
        }
        frame(&mut runtime);
        let tree = runtime.tree();
        let viewport = tree.element_with_key(&"viewport".into()).unwrap();
        assert_eq!(tree.element_layout_size(viewport), Some(VIEW));
        assert_eq!(controller.offset(), offset);
        for index in 0..5_u64 {
            let id = tree.element_with_key(&index.into()).unwrap_or_else(|| {
                panic!(
                    "missing box {index} at offset {offset} ({axis:?}, {reverse}, {shrink_wrap})"
                )
            });
            let forward_start = 400. * index as f32 - offset;
            let start = if reverse {
                axis.main_extent(VIEW) - 400. - forward_start
            } else {
                forward_start
            };
            let (origin, size) = match axis {
                Axis::Vertical => (Offset::new(0., start), Size::new(800., 400.)),
                Axis::Horizontal => (Offset::new(start, 0.), Size::new(400., 600.)),
            };
            let bounds = tree.element_bounds(id).unwrap();
            assert_eq!(
                (bounds.origin, bounds.size),
                (origin, size),
                "box {index} at offset {offset} ({axis:?}, {reverse}, {shrink_wrap})"
            );
        }
    }
    let point = match (axis, reverse) {
        (Axis::Vertical, false) => Offset::new(130., 150.),
        (Axis::Vertical, true) => Offset::new(150., 350.),
        (Axis::Horizontal, false) => Offset::new(150., 450.),
        (Axis::Horizontal, true) => Offset::new(550., 150.),
    };
    let now = Instant::now();
    runtime.handle_raw_pointer_event(RawPointerEvent::new(
        1,
        1,
        PointerDeviceKind::Touch,
        PRIMARY_POINTER_BUTTON,
        point,
        PointerPhase::Down,
        now,
    ));
    runtime.handle_raw_pointer_event(RawPointerEvent::new(
        1,
        1,
        PointerDeviceKind::Touch,
        0,
        point,
        PointerPhase::Up,
        now + Duration::from_millis(1),
    ));
    assert_eq!(&*taps.borrow(), &[2]);
}

#[test]
fn expanding_vertical_slivers_keep_each_box_at_its_forward_offset() {
    check(Axis::Vertical, false, false);
}

#[test]
fn expanding_vertical_reverse_slivers_start_at_the_trailing_edge() {
    check(Axis::Vertical, true, false);
}

#[test]
fn expanding_horizontal_slivers_keep_each_box_at_its_forward_offset() {
    check(Axis::Horizontal, false, false);
}

#[test]
fn expanding_horizontal_reverse_slivers_start_at_the_trailing_edge() {
    check(Axis::Horizontal, true, false);
}

#[test]
fn shrink_wrapping_vertical_slivers_keep_each_box_at_its_forward_offset() {
    check(Axis::Vertical, false, true);
}

#[test]
fn shrink_wrapping_vertical_reverse_slivers_start_at_the_trailing_edge() {
    check(Axis::Vertical, true, true);
}

#[test]
fn shrink_wrapping_horizontal_slivers_keep_each_box_at_its_forward_offset() {
    check(Axis::Horizontal, false, true);
}

#[test]
fn shrink_wrapping_horizontal_reverse_slivers_start_at_the_trailing_edge() {
    check(Axis::Horizontal, true, true);
}

#[test]
fn a_shrink_wrapping_viewport_in_a_loosened_center_uses_the_children_sum() {
    for (reverse, widths, expected_width) in
        [(true, &[400.][..], 400.), (false, &[300., 150.][..], 450.)]
    {
        let slivers = widths.iter().map(|&width| {
            Box::new(SliverToBoxAdapter::new(SizedBox::from_size(Size::new(
                width, 100.,
            )))) as Box<dyn Sliver>
        });
        let controller = ScrollController::new().with_initial_scroll_offset(200.);
        let viewport = ShrinkWrappingViewport::new(slivers)
            .axis_direction(Axis::Horizontal)
            .reverse(reverse)
            .controller(controller);
        let scene = Center::new(Widget::from(viewport).with_key("viewport"));
        let mut runtime = Runtime::new(scene.into()).unwrap();
        frame(&mut runtime);
        let tree = runtime.tree();
        assert_eq!(tree.element_layout_size(tree.root().unwrap()), Some(VIEW));
        let viewport = tree.element_with_key(&"viewport".into()).unwrap();
        assert_eq!(
            tree.element_layout_size(viewport),
            Some(Size::new(expected_width, 600.))
        );
    }
}
