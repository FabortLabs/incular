//! Real mounted resizing-header checks against Flutter 3.50.0.

use std::time::Duration;

use incular_config::{Axis, Constraints, TargetPlatform, TextDirection};
use incular_core::{
    Color, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Rect, Size,
    time::Instant,
};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, Directionality, LayoutBuilder, RawPointerEvent, ScrollBehavior,
    ScrollConfiguration, ScrollController, SizedBox, Sliver, SliverFixedExtentList,
    SliverResizingHeader, Widget,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const HEADER: &str = "resizing header";
const MIN: &str = "minimum prototype";
const MAX: &str = "maximum prototype";
const FG: Color = Color::rgba(19, 155, 222, 255);
const PROBE: Color = Color::rgba(210, 11, 40, 255);

fn axis_point(axis: Axis, main: f32, cross: f32) -> Offset {
    match axis {
        Axis::Vertical => Offset::new(cross, main),
        Axis::Horizontal => Offset::new(main, cross),
    }
}

fn axis_size(axis: Axis, main: f32, cross: f32) -> Size {
    match axis {
        Axis::Vertical => Size::new(cross, main),
        Axis::Horizontal => Size::new(main, cross),
    }
}

fn header_body(axis: Axis, child_extent: Option<f32>) -> Widget {
    let child = Widget::box_(axis_size(axis, child_extent.unwrap_or(0.), 0.), FG);
    match child_extent {
        Some(_) => child.with_key(HEADER),
        None => Widget::from(SizedBox::expand().child(child)).with_key(HEADER),
    }
}

fn scene(
    axis: Axis,
    reverse: bool,
    header: SliverResizingHeader,
    scroll: &ScrollController,
    tail: bool,
) -> Widget {
    let mut slivers: Vec<Box<dyn Sliver>> = vec![Box::new(header)];
    if tail {
        slivers.push(Box::new(SliverFixedExtentList::new(100, 50., |index| {
            Widget::box_(Size::ZERO, Color::BLACK).with_key(index as u64 + 1)
        })));
    }
    let view = CustomScrollView::new(slivers)
        .scroll_direction(axis)
        .reverse(reverse)
        .controller(scroll.clone());
    Directionality::new(
        TextDirection::Ltr,
        ScrollConfiguration::new(view)
            .behavior(ScrollBehavior::new().platform(TargetPlatform::Android)),
    )
    .into()
}

fn prototype(axis: Axis, extent: f32, key: &str) -> Widget {
    Widget::box_(axis_size(axis, extent, 0.), PROBE).with_key(key)
}

fn from_extents(
    axis: Axis,
    minimum: Option<f32>,
    maximum: Option<f32>,
    child_extent: Option<f32>,
) -> SliverResizingHeader {
    SliverResizingHeader::from_prototypes(
        header_body(axis, child_extent),
        minimum.map(|value| prototype(axis, value, MIN)),
        maximum.map(|value| prototype(axis, value, MAX)),
    )
}

fn frame(runtime: &mut Runtime, stamp: Instant) -> DisplayList {
    let display = runtime
        .run_frame_at(Constraints::tight(VIEW), stamp)
        .unwrap()
        .0;
    assert!(
        !has_color(&display, PROBE),
        "an extent prototype must not paint"
    );
    display
}

fn has_color(display: &DisplayList, target: Color) -> bool {
    display.expanded().commands().iter().any(|command| {
        matches!(command, PaintCommand::Rect { color, .. } | PaintCommand::HardEdgeRect { color, .. } if *color == target)
    })
}

fn bounds(runtime: &Runtime, key: impl Into<incular_widgets::internal::Key>) -> Rect {
    let tree = runtime.tree();
    let id = tree.element_with_key(&key.into()).unwrap();
    tree.element_bounds(id).unwrap()
}

#[test]
fn header_pins_and_resizes_on_all_four_scroll_directions() {
    for axis in [Axis::Vertical, Axis::Horizontal] {
        let (viewport_extent, cross) = match axis {
            Axis::Vertical => (600., 800.),
            Axis::Horizontal => (800., 600.),
        };
        for reverse in [false, true] {
            let scroll = ScrollController::new();
            let mut runtime = Runtime::new(scene(
                axis,
                reverse,
                from_extents(axis, Some(100.), Some(300.), None),
                &scroll,
                true,
            ))
            .unwrap();
            let stamp = Instant::now();
            frame(&mut runtime, stamp);
            for (step, (offset, extent)) in [(0., 300.), (200., 100.), (0., 300.)]
                .into_iter()
                .enumerate()
            {
                if scroll.offset() != offset {
                    assert!(scroll.jump_to_position(offset));
                }
                let display = frame(
                    &mut runtime,
                    stamp + Duration::from_millis(step as u64 * 17),
                );
                let leading = if reverse {
                    viewport_extent - extent
                } else {
                    0.
                };
                assert_eq!(
                    bounds(&runtime, HEADER),
                    Rect::from_origin_size(
                        axis_point(axis, leading, 0.),
                        axis_size(axis, extent, cross),
                    ),
                    "{axis:?} reverse={reverse} at {offset}"
                );
                assert!(has_color(&display, FG));
                if offset == 0. {
                    let row = bounds(&runtime, 1_u64);
                    let row_leading = if reverse {
                        viewport_extent - 300. - 50.
                    } else {
                        300.
                    };
                    assert_eq!(
                        row,
                        Rect::from_origin_size(
                            axis_point(axis, row_leading, 0.),
                            axis_size(axis, 50., cross)
                        )
                    );
                    let last = ((viewport_extent - 300.) / 50.) as u64;
                    let row = bounds(&runtime, last);
                    assert_eq!(row.size, axis_size(axis, 50., cross));
                }
            }
        }
    }
}

#[test]
fn absent_minimum_and_absent_maximum_both_allow_a_one_pixel_then_zero_header() {
    for explicit_maximum in [false, true] {
        let axis = Axis::Vertical;
        let scroll = ScrollController::new();
        let mut runtime = Runtime::new(scene(
            axis,
            false,
            from_extents(
                axis,
                None,
                explicit_maximum.then_some(300.),
                (!explicit_maximum).then_some(300.),
            ),
            &scroll,
            true,
        ))
        .unwrap();
        let stamp = Instant::now();
        for (step, (offset, height)) in [(0., 300.), (299., 1.), (300., 0.)].into_iter().enumerate()
        {
            if scroll.offset() != offset {
                assert!(scroll.jump_to_position(offset));
            }
            let display = frame(
                &mut runtime,
                stamp + Duration::from_millis(step as u64 * 17),
            );
            assert_eq!(has_color(&display, FG), height > 0.);
            assert_eq!(bounds(&runtime, HEADER).size, Size::new(800., height));
        }
    }
}

#[test]
fn identical_prototypes_hold_the_same_pinned_rect_across_scroll() {
    let axis = Axis::Vertical;
    let scroll = ScrollController::new();
    let mut runtime = Runtime::new(scene(
        axis,
        false,
        from_extents(axis, Some(100.), Some(100.), None),
        &scroll,
        true,
    ))
    .unwrap();
    let stamp = Instant::now();
    for (step, offset) in [0., 100., 0.].into_iter().enumerate() {
        if scroll.offset() != offset {
            assert!(scroll.jump_to_position(offset));
        }
        let display = frame(
            &mut runtime,
            stamp + Duration::from_millis(step as u64 * 17),
        );
        assert!(has_color(&display, FG));
        assert_eq!(
            bounds(&runtime, HEADER),
            Rect::from_origin_size(Offset::ZERO, Size::new(800., 100.))
        );
    }
}

#[test]
fn child_extent_is_clamped_to_the_range_not_forced_to_the_upper_bound() {
    let axis = Axis::Vertical;
    let scroll = ScrollController::new();
    let build = |height| {
        scene(
            axis,
            false,
            from_extents(axis, Some(100.), Some(300.), Some(height)),
            &scroll,
            false,
        )
    };
    let mut runtime = Runtime::new(build(50.)).unwrap();
    let root = runtime.tree().root().unwrap();
    let stamp = Instant::now();
    for (step, (requested, actual)) in [(50., 100.), (350., 300.), (150., 150.)]
        .into_iter()
        .enumerate()
    {
        if step != 0 {
            runtime.schedule_update(root, build(requested)).unwrap();
        }
        frame(
            &mut runtime,
            stamp + Duration::from_millis(step as u64 * 17),
        );
        assert_eq!(bounds(&runtime, HEADER).size, Size::new(800., actual));
    }
}

fn drag(runtime: &mut Runtime, start: Instant, by: f32) {
    let pointer = |runtime: &mut Runtime, phase, y, when| {
        runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            2,
            PointerDeviceKind::Touch,
            if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            Offset::new(400., y),
            phase,
            when,
        ));
    };
    pointer(runtime, PointerPhase::Down, 300., start);
    for i in 1..=5 {
        let at = start + Duration::from_millis(100 * i);
        pointer(runtime, PointerPhase::Move, 300. + by * i as f32 / 5., at);
        frame(runtime, at);
    }
    let up = start + Duration::from_millis(700);
    pointer(runtime, PointerPhase::Up, 300. + by, up);
    frame(runtime, up);
}

#[test]
fn updating_the_prototypes_recomputes_both_drag_endpoints_without_remounting_the_header() {
    let axis = Axis::Vertical;
    let scroll = ScrollController::new();
    let build = |min, max| {
        scene(
            axis,
            false,
            from_extents(axis, Some(min), Some(max), Some(300.)),
            &scroll,
            true,
        )
    };
    let mut runtime = Runtime::new(build(100., 300.)).unwrap();
    let root = runtime.tree().root().unwrap();
    let mut stamp = Instant::now();
    frame(&mut runtime, stamp);
    let element = runtime.tree().element_with_key(&HEADER.into()).unwrap();
    for (min, max, delta) in [(100., 300., 300.), (150., 200., 100.)] {
        if min != 100. {
            runtime.schedule_update(root, build(min, max)).unwrap();
            stamp += Duration::from_secs(1);
            frame(&mut runtime, stamp);
        }
        assert_eq!(bounds(&runtime, HEADER).size.height, max);
        stamp += Duration::from_secs(1);
        drag(&mut runtime, stamp, -delta);
        assert_eq!(bounds(&runtime, HEADER).size.height, min);
        stamp += Duration::from_secs(1);
        drag(&mut runtime, stamp, delta);
        assert_eq!(bounds(&runtime, HEADER).size.height, max);
        assert_eq!(
            runtime.tree().element_with_key(&HEADER.into()),
            Some(element)
        );
    }
}

#[test]
fn cross_axis_constraint_is_used_to_measure_live_maximum_prototype() {
    let axis = Axis::Vertical;
    let scroll = ScrollController::new();
    let maximum = Widget::from(LayoutBuilder::new(|_, constraints| {
        Widget::box_(Size::new(0., constraints.max_width() / 4.), PROBE)
    }))
    .with_key(MAX);
    let header =
        SliverResizingHeader::from_prototypes(header_body(axis, None), None, Some(maximum));
    let mut runtime = Runtime::new(scene(axis, false, header, &scroll, true)).unwrap();
    for (width, expected) in [(800., 200.), (600., 150.), (400., 100.)] {
        let (list, _) = runtime
            .run_frame(Constraints::tight(Size::new(width, 600.)))
            .unwrap();
        assert!(has_color(&list, FG) && !has_color(&list, PROBE));
        assert_eq!(bounds(&runtime, HEADER).size, Size::new(width, expected));
        assert_eq!(bounds(&runtime, MAX).size, Size::new(width, expected));
    }
}

#[test]
fn absorbed_pinned_minimum_does_not_spend_the_first_swipe_in_the_body() {
    use incular_widgets::{
        NestedScrollView, SliverOverlapAbsorber, SliverOverlapHandle, SliverOverlapInjector,
    };
    let axis = Axis::Vertical;
    let handle = SliverOverlapHandle::new();
    let outer = ScrollController::new();
    let inner = ScrollController::new().with_nested_scope_participation(true);
    let header = SliverOverlapAbsorber::new(from_extents(axis, Some(100.), Some(300.), None))
        .with_handle(handle.clone());
    let body = CustomScrollView::new([
        Box::new(SliverOverlapInjector::with_handle(handle.clone())) as Box<dyn Sliver>,
        Box::new(SliverFixedExtentList::new(100, 50., |_| {
            Widget::box_(Size::ZERO, Color::BLACK)
        })),
    ])
    .controller(inner.clone());
    let nested = NestedScrollView::new([Box::new(header) as Box<dyn Sliver>], body)
        .controller(outer.clone());
    let root = Directionality::new(
        TextDirection::Ltr,
        ScrollConfiguration::new(nested)
            .behavior(ScrollBehavior::new().platform(TargetPlatform::Android)),
    );
    let mut runtime = Runtime::new(root.into()).unwrap();
    let stamp = Instant::now();
    frame(&mut runtime, stamp);
    assert_eq!(bounds(&runtime, HEADER).size.height, 300.);
    assert_eq!(handle.extent(), 100.);
    assert_eq!(outer.max_offset(), 200.);
    for (step, (height, outer_offset, inner_offset)) in [(150., 150., 0.), (100., 200., 100.)]
        .into_iter()
        .enumerate()
    {
        drag(
            &mut runtime,
            stamp + Duration::from_secs(step as u64 + 1),
            -150.,
        );
        assert_eq!(bounds(&runtime, HEADER).size.height, height);
        assert_eq!(handle.extent(), 100.);
        assert_eq!(
            (outer.offset(), inner.offset()),
            (outer_offset, inner_offset)
        );
    }
}

#[test]
fn a_measured_header_moves_between_the_scrolling_pane_and_fixed_semantics() {
    use incular_widgets::{Semantics, SliverToBoxAdapter, Viewport};
    let axis = Axis::Vertical;
    let scroll = ScrollController::new();
    let label = Widget::from(
        Semantics::new(Widget::box_(Size::new(800., 300.), FG))
            .container(true)
            .label("header"),
    )
    .with_key(HEADER);
    let options: [Box<dyn Sliver>; 3] = [
        Box::new(SliverToBoxAdapter::new(SizedBox::new().height(100.))),
        Box::new(SliverResizingHeader::from_prototypes(
            label,
            Some(prototype(axis, 300., MIN)),
            None,
        )),
        Box::new(SliverFixedExtentList::new(50, 50., |_| {
            Widget::box_(Size::ZERO, Color::BLACK)
        })),
    ];
    let root = Directionality::new(
        TextDirection::Ltr,
        CustomScrollView::new(options).controller(scroll.clone()),
    );
    let mut runtime = Runtime::new(root.into()).unwrap();
    let stamp = Instant::now();
    let mut id = None;
    for (step, offset) in [0., 99., 100., 101., 400., 100., 0.]
        .into_iter()
        .enumerate()
    {
        if scroll.offset() != offset {
            assert!(scroll.jump_to_position(offset));
        }
        frame(
            &mut runtime,
            stamp + Duration::from_millis(step as u64 * 17),
        );
        let tree = runtime.tree().semantics();
        let outer = tree.node(tree.root().unwrap()).unwrap();
        let pane = tree.node(outer.children[0]).unwrap();
        let header = tree
            .iter()
            .map(|(_, node)| node)
            .find(|node| node.label.as_deref() == Some("header"))
            .unwrap();
        let excluded = offset > 100.;
        assert_eq!(
            bounds(&runtime, HEADER),
            Rect::from_origin_size(
                Offset::new(0., (100. - offset).max(0.)),
                Size::new(800., 300.)
            )
        );
        let tagged = tree
            .iter()
            .map(|(_, node)| node)
            .find(|node| node.children.contains(&header.id))
            .unwrap();
        assert!(tagged.is_tagged(Viewport::use_two_pane_semantics_tag()));
        assert_eq!(
            tagged.is_tagged(Viewport::exclude_from_scrolling_tag()),
            excluded
        );
        assert_eq!(outer.children.contains(&tagged.id), excluded);
        assert_eq!(pane.children.contains(&tagged.id), !excluded);
        if let Some(id) = id {
            assert_eq!(header.id, id);
        }
        id = Some(header.id);
    }
}

#[test]
fn a_retained_child_rebuild_invalidates_the_default_dry_extent() {
    use std::{cell::Cell, rc::Rc};
    let desired = Rc::new(Cell::new(300_u64));
    let child = Widget::stateful_builder(desired.clone(), {
        let desired = desired.clone();
        move |_| Widget::box_(Size::new(800., desired.get() as f32), FG)
    })
    .with_key(HEADER);
    let scroll = ScrollController::new();
    let root = scene(
        Axis::Vertical,
        false,
        SliverResizingHeader::from_prototypes(child, None, None),
        &scroll,
        true,
    );
    let mut runtime = Runtime::new(root).unwrap();
    let stamp = Instant::now();
    frame(&mut runtime, stamp);
    let root = runtime.tree().element_with_key(&HEADER.into()).unwrap();
    assert_eq!(bounds(&runtime, HEADER).size.height, 300.);
    assert_eq!(bounds(&runtime, 1_u64).origin.y, 300.);
    for (tick, height) in [(17, 500), (34, 180)] {
        desired.set(height);
        frame(&mut runtime, stamp + Duration::from_millis(tick));
        assert_eq!(runtime.tree().element_with_key(&HEADER.into()), Some(root));
        assert_eq!(
            scroll.offset(),
            0.,
            "a dry refresh must not scroll the viewport"
        );
        assert_eq!(bounds(&runtime, HEADER).size.height, height as f32);
        assert_eq!(bounds(&runtime, 1_u64).origin.y, height as f32);
    }
    assert!(scroll.jump_to_position(179.));
    assert!(has_color(
        &frame(&mut runtime, stamp + Duration::from_millis(51)),
        FG
    ));
    assert_eq!(bounds(&runtime, HEADER).size.height, 1.);
}
