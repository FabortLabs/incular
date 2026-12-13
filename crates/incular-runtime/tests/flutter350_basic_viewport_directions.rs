use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::{Axis, Constraints};
use incular_core::{
    Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    Center, Directionality, GestureDetector, HitTestBehavior, Positioned, RawPointerEvent,
    ScrollController, ShrinkWrappingViewport, SizedBox, Sliver, SliverToBoxAdapter, Stack,
    TextDirection, Viewport, Widget,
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

fn empty_viewport(shrink_wrap: bool, controller: ScrollController, taps: Rc<Cell<u8>>) -> Widget {
    let viewport = if shrink_wrap {
        Widget::from(ShrinkWrappingViewport::default().controller(controller))
    } else {
        Widget::from(Viewport::default().controller(controller))
    }
    .with_key("empty viewport");
    let backdrop = Widget::from(
        GestureDetector::new(SizedBox::expand())
            .behavior(HitTestBehavior::Opaque)
            .on_tap(move || taps.set(taps.get() + 1)),
    )
    .with_key("backdrop");
    let layers = Stack::new([Positioned::fill(backdrop), Positioned::fill(viewport)]);
    Directionality::new(TextDirection::Ltr, layers).into()
}

#[test]
fn empty_viewports_keep_tight_size_and_a_clear_hit_path_after_replacing_offset() {
    for shrink_wrap in [false, true] {
        let initial = ScrollController::new();
        let replacement = ScrollController::new().with_initial_scroll_offset(900.);
        let taps = Rc::new(Cell::new(0));
        let mut runtime =
            Runtime::new(empty_viewport(shrink_wrap, initial.clone(), taps.clone())).unwrap();
        frame(&mut runtime);
        let viewport = runtime
            .tree()
            .element_with_key(&"empty viewport".into())
            .unwrap();
        assert_eq!(runtime.tree().element_layout_size(viewport), Some(VIEW));
        assert_eq!(initial.viewport_extent(), 600.);
        assert_eq!(initial.max_offset(), 0.);
        assert_empty_viewport_hits_backdrop(&mut runtime, 1);
        assert_eq!(taps.get(), 1);

        runtime
            .schedule_update(
                runtime.tree().root().unwrap(),
                empty_viewport(shrink_wrap, replacement.clone(), taps.clone()),
            )
            .unwrap();
        frame(&mut runtime);
        let tree = runtime.tree();
        assert_eq!(
            tree.element_with_key(&"empty viewport".into()),
            Some(viewport)
        );
        assert_eq!(tree.element_layout_size(viewport), Some(VIEW));
        assert!(!initial.has_clients());
        assert!(replacement.has_clients());
        assert_eq!(replacement.viewport_extent(), 600.);
        assert_eq!(replacement.max_offset(), 0.);
        assert_eq!(replacement.offset(), 0.);
        assert_empty_viewport_hits_backdrop(&mut runtime, 2);
        assert_eq!(taps.get(), 2);
    }
}

#[test]
fn empty_viewports_expand_or_collapse_only_the_loosened_main_axis() {
    for (axis, shrink_axis_size) in [
        (Axis::Vertical, Size::new(800., 0.)),
        (Axis::Horizontal, Size::new(0., 600.)),
    ] {
        for shrink_wrap in [false, true] {
            let viewport = if shrink_wrap {
                Widget::from(ShrinkWrappingViewport::default().axis_direction(axis))
            } else {
                Widget::from(Viewport::default().axis_direction(axis))
            }
            .with_key("empty viewport");
            let mut runtime = Runtime::new(Center::new(viewport).into()).unwrap();
            frame(&mut runtime);
            let tree = runtime.tree();
            let viewport = tree.element_with_key(&"empty viewport".into()).unwrap();
            assert_eq!(
                tree.element_layout_size(viewport),
                Some(if shrink_wrap { shrink_axis_size } else { VIEW }),
            );
            assert_ne!(
                tree.hit_test(Offset::new(400., 300.)),
                tree.render_id(viewport),
                "empty raw viewport should not claim its rectangle"
            );
        }
    }
}

fn assert_empty_viewport_hits_backdrop(runtime: &mut Runtime, pointer: u64) {
    let point = Offset::new(100., 100.);
    let tree = runtime.tree();
    let backdrop = tree.element_with_key(&"backdrop".into()).unwrap();
    assert_eq!(tree.hit_test(point), tree.render_id(backdrop));
    let now = Instant::now();
    for (phase, buttons, time) in [
        (PointerPhase::Down, PRIMARY_POINTER_BUTTON, now),
        (PointerPhase::Up, 0, now + Duration::from_millis(1)),
    ] {
        runtime.handle_raw_pointer_event(RawPointerEvent::new(
            pointer,
            1,
            PointerDeviceKind::Touch,
            buttons,
            point,
            phase,
            time,
        ));
    }
}

#[test]
fn a_raw_fixed_offset_stays_beyond_the_content_range_without_replacing_children() {
    use incular_widgets::ViewportOffset;
    use std::{
        future::Future,
        pin::pin,
        task::{Context, Poll, Waker},
    };

    let scene = |offset| {
        let slivers = (0..2_u64).map(|index| {
            Box::new(SliverToBoxAdapter::new(
                Widget::from(
                    GestureDetector::new(SizedBox::new().height(400.))
                        .behavior(HitTestBehavior::Opaque),
                )
                .with_key(index),
            )) as Box<dyn Sliver>
        });
        Directionality::new(
            TextDirection::Ltr,
            Widget::from(Viewport::new(slivers).offset(offset)).with_key("fixed position"),
        )
        .into()
    };
    let mut runtime = Runtime::new(scene(ViewportOffset::zero())).unwrap();
    frame(&mut runtime);
    let view = runtime
        .tree()
        .element_with_key(&"fixed position".into())
        .unwrap();
    let a = runtime.tree().element_with_key(&0_u64.into()).unwrap();
    let b = runtime.tree().element_with_key(&1_u64.into()).unwrap();
    assert_eq!(runtime.tree().element_layout_size(view), Some(VIEW));
    assert_eq!(runtime.tree().element_bounds(a).unwrap().origin.y, 0.);
    assert_eq!(runtime.tree().element_bounds(b).unwrap().origin.y, 400.);

    let fixed = ViewportOffset::fixed(900.);
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(fixed.clone()))
        .unwrap();
    for _ in 0..2 {
        frame(&mut runtime);
        assert_eq!(
            runtime.tree().element_with_key(&"fixed position".into()),
            Some(view)
        );
        assert_eq!(runtime.tree().element_with_key(&0_u64.into()), Some(a));
        assert_eq!(runtime.tree().element_with_key(&1_u64.into()), Some(b));
        assert_eq!(fixed.pixels(), 900.);
        assert_eq!(runtime.tree().element_bounds(a).unwrap().origin.y, -900.);
        assert_eq!(runtime.tree().element_bounds(b).unwrap().origin.y, -500.);
    }
    assert!(fixed.has_pixels());
    assert!(!fixed.jump_to(12.));
    assert!(!fixed.allow_implicit_scrolling());
    let mut motion = pin!(fixed.animate_to(
        12.,
        Duration::from_millis(100),
        incular_animation::Curve::Linear
    ));
    assert!(matches!(
        motion
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready(_)
    ));
    assert_eq!(fixed.pixels(), 900.);
    assert!(fixed.correct_by(10.));
    assert_eq!(fixed.pixels(), 910.);

    let in_range = ViewportOffset::fixed(100.);
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(in_range.clone()))
        .unwrap();
    frame(&mut runtime);
    let point = Offset::new(400., 200.);
    assert_eq!(runtime.tree().hit_test(point), runtime.tree().render_id(a));
    let host_default = Cell::new(None);
    assert!(!runtime.handle_pointer_scroll_with_platform_response(
        RawPointerEvent::scroll(
            1,
            1,
            PointerDeviceKind::Mouse,
            point,
            Offset::new(0., 20.),
            Instant::now(),
        ),
        |allowed| host_default.set(Some(allowed)),
    ));
    assert_eq!(host_default.get(), Some(true));
    frame(&mut runtime);
    assert_eq!(in_range.pixels(), 100.);
}

#[test]
fn empty_raw_viewports_keep_out_of_range_fixed_pixels_and_pass_input_through() {
    use incular_widgets::ViewportOffset;

    for shrink in [false, true] {
        let fixed = ViewportOffset::fixed(900.);
        let viewport = if shrink {
            Widget::from(ShrinkWrappingViewport::default().offset(fixed.clone()))
        } else {
            Widget::from(Viewport::default().offset(fixed.clone()))
        }
        .with_key("empty viewport");
        let taps = Rc::new(Cell::new(0));
        let backdrop = Widget::from(
            GestureDetector::new(SizedBox::expand())
                .behavior(HitTestBehavior::Opaque)
                .on_tap({
                    let taps = taps.clone();
                    move || taps.set(taps.get() + 1)
                }),
        )
        .with_key("backdrop");
        let mut runtime = Runtime::new(
            Directionality::new(
                TextDirection::Ltr,
                Stack::new([Positioned::fill(backdrop), Positioned::fill(viewport)]),
            )
            .into(),
        )
        .unwrap();
        assert_eq!(fixed.pixels(), 900.);
        assert!(fixed.has_pixels());
        frame(&mut runtime);
        let element = runtime
            .tree()
            .element_with_key(&"empty viewport".into())
            .unwrap();
        assert_eq!(runtime.tree().element_layout_size(element), Some(VIEW));
        let laid_out = runtime.tree().sliver_viewport_diagnostics().unwrap();
        assert_eq!(laid_out.materialized_item_count, 0);
        assert_eq!(laid_out.scroll_offset, 900.);
        assert_eq!(laid_out.viewport_extent, 600.);
        assert_eq!(fixed.pixels(), 900.);
        assert_empty_viewport_hits_backdrop(&mut runtime, 4);
        assert_eq!(taps.get(), 1);
        assert_eq!(fixed.pixels(), 900.);
    }
}

#[test]
fn a_fixed_viewport_applies_a_real_sliver_correction_without_springing_back() {
    use incular_scroll::{SliverConstraints, SliverGeometry};
    use incular_widgets::{
        ViewportOffset,
        internal::{RenderSliver, SliverLayout},
    };

    #[derive(Clone)]
    struct CorrectOnce(Rc<RefCell<Vec<f32>>>);

    impl Sliver for CorrectOnce {
        fn build(&self, _: &ScrollController) -> Widget {
            SizedBox::shrink().into()
        }

        fn create_render_sliver(
            &self,
            _: &ScrollController,
            _: Axis,
            _: bool,
        ) -> Box<dyn RenderSliver> {
            Box::new(self.clone())
        }
    }

    impl RenderSliver for CorrectOnce {
        fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
            let mut offsets = self.0.borrow_mut();
            let first = offsets.is_empty();
            offsets.push(constraints.scroll_offset);
            let geometry = if first {
                SliverGeometry {
                    scroll_offset_correction: Some(10.),
                    ..SliverGeometry::ZERO
                }
            } else {
                SliverGeometry::from_scroll_extent(constraints, 400.)
            };
            SliverLayout {
                geometry,
                children: Vec::new(),
                absorbed_overlap: 0.,
            }
        }
    }

    let fixed = ViewportOffset::fixed(900.);
    let attempts = Rc::new(RefCell::new(Vec::new()));
    let slivers: [Box<dyn Sliver>; 1] = [Box::new(CorrectOnce(attempts.clone()))];
    let mut runtime = Runtime::new(
        Directionality::new(
            TextDirection::Ltr,
            Viewport::new(slivers).offset(fixed.clone()),
        )
        .into(),
    )
    .unwrap();
    frame(&mut runtime);
    assert_eq!(&attempts.borrow()[..2], &[900., 910.]);
    assert_eq!(fixed.pixels(), 910.);
    frame(&mut runtime);
    assert_eq!(fixed.pixels(), 910.);
    assert!(
        !runtime.frame_requested(),
        "a layout correction is not ballistic"
    );
}

#[test]
fn fixed_raw_viewport_preserves_labels_without_advertising_scroll_metrics() {
    use incular_accessibility::{AccessKitProjection, MobileAccessibilityProjection};
    use incular_semantics::{SemanticActionKind, SemanticRole};
    use incular_widgets::{Semantics, ViewportOffset};

    for fixed in [false, true] {
        let slivers = ["first", "second"].into_iter().map(|label| {
            Box::new(SliverToBoxAdapter::new(
                Semantics::new(SizedBox::new().height(400.)).label(label),
            )) as Box<dyn Sliver>
        });
        let viewport = Viewport::new(slivers);
        let viewport = if fixed {
            viewport.offset(ViewportOffset::fixed(100.))
        } else {
            viewport.controller(ScrollController::new().with_initial_scroll_offset(100.))
        };
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, viewport).into()).unwrap();
        let _lease = runtime.ensure_semantics();
        frame(&mut runtime);
        let semantics = runtime.tree().semantics();
        for label in ["first", "second"] {
            assert!(
                semantics
                    .iter()
                    .any(|(_, node)| node.label.as_deref() == Some(label))
            );
        }
        assert_eq!(
            semantics
                .iter()
                .any(|(_, node)| node.role == SemanticRole::ScrollView),
            !fixed,
        );
        assert_eq!(
            semantics
                .iter()
                .find_map(|(_, node)| node.state.scroll_metrics)
                .map(|state| state.offset),
            (!fixed).then_some(100.),
        );
        let has_reveal = semantics
            .iter()
            .filter(|(_, node)| matches!(node.label.as_deref(), Some("first" | "second")))
            .any(|(_, node)| node.supports_action(SemanticActionKind::ShowOnScreen));
        assert_eq!(has_reveal, !fixed);
        let scrollers = semantics
            .iter()
            .filter(|(_, node)| {
                node.supports_action(SemanticActionKind::ScrollUp)
                    || node.supports_action(SemanticActionKind::ScrollDown)
            })
            .count();
        assert_eq!(scrollers, usize::from(!fixed));

        let mobile = MobileAccessibilityProjection::new()
            .sync(semantics)
            .unwrap();
        assert_eq!(
            mobile
                .nodes
                .iter()
                .any(|node| node.semantic.state.scroll_metrics.is_some()),
            !fixed,
        );
        let desktop = AccessKitProjection::new()
            .sync(semantics, 1.)
            .unwrap()
            .into_accesskit();
        assert_eq!(
            desktop
                .nodes
                .iter()
                .any(|(_, node)| node.role() == accesskit::Role::ScrollView),
            !fixed,
        );
    }
}

#[test]
fn a_fixed_raw_viewport_leaves_reveal_available_to_its_scrollable_ancestor() {
    use incular_semantics::{SemanticAction, SemanticActionKind};
    use incular_widgets::{Column, Semantics, SingleChildScrollView, ViewportOffset};

    let outer = ScrollController::new();
    let fixed = ViewportOffset::zero();
    let slivers: [Box<dyn Sliver>; 1] = [Box::new(SliverToBoxAdapter::new(
        Semantics::new(SizedBox::new().height(80.)).label("reveal through fixed"),
    ))];
    let inner = SizedBox::new()
        .height(80.)
        .child(Viewport::new(slivers).offset(fixed.clone()));
    let contents = Column::new([Widget::from(SizedBox::new().height(560.)), inner.into()]);
    let scene = SingleChildScrollView::new(contents).controller(outer.clone());
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, scene).into()).unwrap();
    let _lease = runtime.ensure_semantics();
    frame(&mut runtime);
    let (id, node) = runtime
        .tree()
        .semantics()
        .iter()
        .find(|(_, node)| node.label.as_deref() == Some("reveal through fixed"))
        .unwrap();
    assert!(node.supports_action(SemanticActionKind::ShowOnScreen));
    assert!(runtime.dispatch_semantic_action(id, SemanticAction::ShowOnScreen));
    frame(&mut runtime);
    assert_eq!(fixed.pixels(), 0.);
    assert_eq!(outer.offset(), 40.);
}

#[test]
fn a_negative_fixed_offset_leaves_the_leading_gap_on_each_physical_axis() {
    use incular_core::InputEvent;
    use incular_widgets::ViewportOffset;

    for axis in [Axis::Vertical, Axis::Horizontal] {
        for reversed in [false, true] {
            let fixed = ViewportOffset::fixed(-25.);
            let hits = Rc::new(Cell::new(0));
            let child = Widget::from(
                GestureDetector::new(SizedBox::from_size(axis.size(400., 100.)))
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap({
                        let hits = hits.clone();
                        move || hits.set(hits.get() + 1_i32)
                    }),
            )
            .with_key("fixed first");
            let slivers: [Box<dyn Sliver>; 1] = [Box::new(SliverToBoxAdapter::new(child))];
            let mut runtime = Runtime::new(
                Directionality::new(
                    TextDirection::Ltr,
                    Viewport::new(slivers)
                        .axis_direction(axis)
                        .reverse(reversed)
                        .offset(fixed.clone()),
                )
                .into(),
            )
            .unwrap();
            frame(&mut runtime);
            let first = runtime
                .tree()
                .element_with_key(&"fixed first".into())
                .unwrap();
            let extent = axis.main_extent(VIEW);
            let start = if reversed { extent - 425. } else { 25. };
            assert_eq!(
                runtime.tree().element_bounds(first).unwrap().origin,
                axis.offset(start, 0.)
            );
            assert_eq!(fixed.pixels(), -25.);
            let target = runtime.tree().render_id(first);
            let outside = if reversed { extent - 24.5 } else { 24.5 };
            let inside = if reversed { extent - 25.5 } else { 25.5 };
            assert_ne!(runtime.tree().hit_test(axis.offset(outside, 100.)), target);
            assert_eq!(runtime.tree().hit_test(axis.offset(inside, 100.)), target);
            for (coordinate, expected) in [(outside, 0), (inside, 1)] {
                for phase in [PointerPhase::Down, PointerPhase::Up] {
                    let _ = runtime.handle_input(InputEvent::Pointer {
                        phase,
                        position: axis.offset(coordinate, 100.),
                    });
                }
                assert_eq!(
                    hits.get(),
                    expected,
                    "{axis:?}, reverse={reversed}, pixel={coordinate}"
                );
            }
        }
    }
}

#[test]
fn a_fixed_viewport_combines_a_named_center_with_a_fractional_anchor() {
    use incular_widgets::ViewportOffset;

    let fixed = ViewportOffset::fixed(-25.);
    let slivers = [("before", 100.), ("center", 150.), ("after", 200.)]
        .into_iter()
        .map(|(key, height)| {
            Box::new(
                SliverToBoxAdapter::new(Widget::from(SizedBox::new().height(height)).with_key(key))
                    .with_key(key),
            ) as Box<dyn Sliver>
        });
    let mut runtime = Runtime::new(
        Directionality::new(
            TextDirection::Ltr,
            Viewport::new(slivers)
                .center_key("center")
                .anchor(0.5)
                .offset(fixed.clone()),
        )
        .into(),
    )
    .unwrap();
    frame(&mut runtime);
    assert_eq!(fixed.pixels(), -25.);
    for (key, y) in [("before", 225.), ("center", 325.), ("after", 475.)] {
        let child = runtime.tree().element_with_key(&key.into()).unwrap();
        assert_eq!(
            runtime.tree().element_bounds(child).unwrap().origin,
            Offset::new(0., y)
        );
    }
}
