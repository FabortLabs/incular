use incular_config::{Axis, AxisDirection, Constraints, TextDirection};
use incular_core::Size;
use incular_widgets::{SliverConstraints, SliverGridDelegate, SliverGridRegularTileLayout};

fn constraints(width: f32, axis: Axis) -> SliverConstraints {
    SliverConstraints::new(axis, false, 100., 0., 0., 0., width, 100., 0., 0.)
}

#[test]
fn sub_precision_main_axis_stride_keeps_the_first_tile() {
    // The original Dart fixture uses 1e300. Use a representable Rust
    // ratio that produces the same positive sub-tolerance stride.
    let layout = SliverGridDelegate::max_cross_axis_extent(500.)
        .child_aspect_ratio(1e20)
        .get_layout(constraints(500., Axis::Vertical));
    assert!(layout.main_axis_stride() > 0. && layout.main_axis_stride() < 1e-10);
    assert_eq!(layout.min_child_index_for_scroll_offset(1000.), 0);

    let control = SliverGridRegularTileLayout::new(3, 1e-8, 4., 1e-8, 4., false);
    assert_eq!(control.min_child_index_for_scroll_offset(1e-8), 3);
}

#[test]
fn row_boundaries_and_reversed_cross_axis_place_real_tiles() {
    let delegate = SliverGridDelegate::fixed_cross_axis_count(3)
        .main_axis_extent(20.)
        .main_axis_spacing(5.)
        .cross_axis_spacing(4.);
    let leftward = SliverConstraints {
        cross_axis_direction: AxisDirection::Left,
        ..constraints(104., Axis::Vertical)
    };
    let layout = delegate.get_layout(leftward);

    assert_eq!(layout.cross_axis_count(), 3);
    assert_eq!(layout.min_child_index_for_scroll_offset(25.), 3);
    assert_eq!(layout.max_child_index_for_scroll_offset(25.), 2);
    assert_eq!(layout.max_child_index_for_scroll_offset(25.125), 5);
    assert_eq!(layout.max_child_index_for_scroll_offset(0.), 0);

    let third_in_second_row = layout.geometry_for_child_index(3);
    assert_eq!(third_in_second_row.scroll_offset, 25.);
    assert_eq!(third_in_second_row.cross_axis_offset, 72.);
    assert_eq!(third_in_second_row.trailing_scroll_offset(), 45.);
    assert_eq!(
        third_in_second_row.box_constraints(Axis::Vertical),
        Constraints::tight(Size::new(32., 20.))
    );
    assert_eq!(
        third_in_second_row.box_constraints(Axis::Horizontal),
        Constraints::tight(Size::new(20., 32.))
    );
    assert_eq!(layout.compute_max_scroll_offset(0), 0.);
    assert_eq!(layout.compute_max_scroll_offset(7), 70.);

    let normal = delegate.get_layout(constraints(104., Axis::Vertical));
    assert_eq!(normal.geometry_for_child_index(3).cross_axis_offset, 0.);
    assert_eq!(normal.geometry_for_child_index(5).cross_axis_offset, 72.);
}

#[test]
fn both_regular_grid_delegates_use_physical_cross_axis_independent_of_text_direction() {
    use incular_config::AxisDirection::{Down, Left, Right, Up};
    for delegate in [
        SliverGridDelegate::fixed_cross_axis_count(3).main_axis_extent(20.),
        SliverGridDelegate::max_cross_axis_extent(40.).main_axis_extent(20.),
    ] {
        for (axis, cross, ambient, expected) in [
            (Axis::Horizontal, Up, TextDirection::Ltr, 80.),
            (Axis::Horizontal, Down, TextDirection::Rtl, 0.),
            (Axis::Vertical, Left, TextDirection::Ltr, 80.),
            (Axis::Vertical, Right, TextDirection::Rtl, 0.),
        ] {
            let actual = delegate.get_layout(SliverConstraints {
                cross_axis_direction: cross,
                text_direction: Some(ambient),
                ..constraints(120., axis)
            });
            assert_eq!(actual.cross_axis_count(), 3);
            assert_eq!(
                actual.geometry_for_child_index(0).cross_axis_offset,
                expected,
                "{axis:?}, {cross:?}, {ambient:?}",
            );
        }
    }
}

#[test]
fn raw_viewports_keep_tile_identity_and_move_hits_when_cross_axis_reverses() {
    use incular_core::{
        Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Rect, time::Instant,
    };
    use incular_runtime::Runtime;
    use incular_widgets::{
        Center, Directionality, GestureDetector, HitTestBehavior, RawPointerEvent,
        ScrollController, ShrinkWrappingViewport, SizedBox, Sliver, SliverGrid, Viewport, Widget,
        internal::Key,
    };
    use std::{cell::RefCell, rc::Rc, time::Duration};

    for shrink in [false, true] {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let controller = ScrollController::new();
        let scene = |cross| {
            let seen = seen.clone();
            let grid = SliverGrid::builder(
                4,
                SliverGridDelegate::fixed_cross_axis_count(3).main_axis_extent(40.),
                move |index| {
                    let seen = seen.clone();
                    Widget::from(
                        GestureDetector::new(SizedBox::expand())
                            .behavior(HitTestBehavior::Opaque)
                            .on_tap(move || seen.borrow_mut().push(index)),
                    )
                    .with_key(Key::Value(index as u64))
                },
            );
            let slivers = [Box::new(grid) as Box<dyn Sliver>];
            let viewport = if shrink {
                let mut view = ShrinkWrappingViewport::new(slivers)
                    .axis_direction(Axis::Horizontal)
                    .controller(controller.clone());
                if let Some(direction) = cross {
                    view = view.cross_axis_direction(direction);
                }
                Widget::from(view)
            } else {
                let mut view = Viewport::new(slivers)
                    .axis_direction(Axis::Horizontal)
                    .controller(controller.clone());
                if let Some(direction) = cross {
                    view = view.cross_axis_direction(direction);
                }
                Widget::from(view)
            };
            Widget::from(Directionality::new(
                TextDirection::Rtl,
                Center::new(SizedBox::new().width(300.).height(120.).child(viewport)),
            ))
        };

        let mut runtime = Runtime::new(scene(None)).unwrap();
        let now = Instant::now();
        let frame = |runtime: &mut Runtime, ms| {
            runtime
                .run_frame_at(
                    Constraints::tight(Size::new(800., 600.)),
                    now + Duration::from_millis(ms),
                )
                .unwrap();
        };
        let id = |runtime: &Runtime, i| runtime.tree().element_with_key(&Key::Value(i)).unwrap();
        let bounds = |runtime: &Runtime, i| runtime.tree().element_bounds(id(runtime, i)).unwrap();
        let rect = |x, y| Rect::from_origin_size(Offset::new(x, y), Size::new(40., 40.));
        let tap = |runtime: &mut Runtime, serial, ms: u64| {
            for (phase, buttons, elapsed) in [
                (PointerPhase::Down, PRIMARY_POINTER_BUTTON, 0),
                (PointerPhase::Up, 0, 4),
            ] {
                let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
                    serial,
                    0,
                    PointerDeviceKind::Touch,
                    buttons,
                    Offset::new(270., 260.),
                    phase,
                    now + Duration::from_millis(ms + elapsed),
                ));
            }
        };
        frame(&mut runtime, 0);
        let first_id = id(&runtime, 0);
        assert_eq!(bounds(&runtime, 0), rect(250., 240.));
        assert_eq!(bounds(&runtime, 2), rect(250., 320.));
        assert_eq!(bounds(&runtime, 3), rect(290., 240.));
        tap(&mut runtime, 1, 5);
        assert_eq!(*seen.borrow(), [0]);

        let root = runtime.tree().root().unwrap();
        runtime
            .schedule_update(root, scene(Some(AxisDirection::Up)))
            .unwrap();
        frame(&mut runtime, 16);
        assert_eq!(id(&runtime, 0), first_id);
        assert_eq!(bounds(&runtime, 0), rect(250., 320.));
        assert_eq!(bounds(&runtime, 2), rect(250., 240.));
        assert_eq!(bounds(&runtime, 3), rect(290., 320.));
        tap(&mut runtime, 2, 21);
        assert_eq!(*seen.borrow(), [0, 2]);
    }
}
