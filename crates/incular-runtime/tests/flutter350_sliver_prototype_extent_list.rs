//! Mounted comparisons with Flutter 3.50.0's sliver_prototype_item_extent_test.dart.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::{Axis, Constraints, TargetPlatform, TextDirection};
use incular_core::{
    Color, Matrix4, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Rect, Size,
    Transform, time::Instant,
};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, Directionality, LayoutBuilder, RawPointerEvent, ScrollBehavior,
    ScrollConfiguration, ScrollController, Sliver, SliverPrototypeExtentList, Widget,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const VIEW_KEY: &str = "prototype viewport";
const PROTOTYPE_KEY: &str = "layout-only prototype";
const PROTOTYPE_COLOR: Color = Color::rgba(231, 7, 222, 255);

fn row_color(index: usize) -> Color {
    Color::rgba(20 + index as u8, 119, 7, 255)
}

fn point(axis: Axis, along: f32, cross: f32) -> Offset {
    match axis {
        Axis::Vertical => Offset::new(cross, along),
        Axis::Horizontal => Offset::new(along, cross),
    }
}

fn size(axis: Axis, main: f32, cross: f32) -> Size {
    match axis {
        Axis::Vertical => Size::new(cross, main),
        Axis::Horizontal => Size::new(main, cross),
    }
}

fn sliver_scene(
    axis: Axis,
    count: usize,
    extent: f32,
    scroll: &ScrollController,
    builds: Rc<RefCell<Vec<usize>>>,
) -> Widget {
    let prototype = Widget::box_(size(axis, extent, 3.), PROTOTYPE_COLOR).with_key(PROTOTYPE_KEY);
    let list: Box<dyn Sliver> = Box::new(SliverPrototypeExtentList::builder(
        prototype,
        Some(count),
        move |index| {
            builds.borrow_mut().push(index);
            Widget::box_(Size::new(5., 8.), row_color(index)).with_key(index as u64 + 1)
        },
    ));
    let scroll = Widget::from(
        CustomScrollView::new([list])
            .controller(scroll.clone())
            .scroll_direction(axis),
    )
    .with_key(VIEW_KEY);
    Directionality::new(
        TextDirection::Ltr,
        ScrollConfiguration::new(scroll)
            .behavior(ScrollBehavior::new().platform(TargetPlatform::Android)),
    )
    .into()
}

fn frame(runtime: &mut Runtime, at: Instant) -> DisplayList {
    runtime
        .run_frame_at(Constraints::tight(VIEW), at)
        .unwrap()
        .0
}

fn painted(list: &DisplayList, count: usize) -> Vec<usize> {
    let mut indices = list
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| {
            let color = match command {
                PaintCommand::Rect { color, .. } | PaintCommand::HardEdgeRect { color, .. } => {
                    *color
                }
                _ => return None,
            };
            assert_ne!(color, PROTOTYPE_COLOR, "prototype unexpectedly painted");
            (0..count).find(|&index| color == row_color(index))
        })
        .collect::<Vec<_>>();
    indices.sort_unstable();
    indices
}

fn check_bounds(
    runtime: &Runtime,
    axis: Axis,
    range: std::ops::Range<usize>,
    offset: f32,
    extent: f32,
) {
    let tree = runtime.tree();
    let cross = match axis {
        Axis::Vertical => VIEW.width,
        Axis::Horizontal => VIEW.height,
    };
    for index in range {
        let id = tree.element_with_key(&(index as u64 + 1).into()).unwrap();
        assert_eq!(
            tree.element_bounds(id),
            Some(Rect::from_origin_size(
                point(axis, index as f32 * extent - offset, 0.),
                size(axis, extent, cross)
            )),
            "{axis:?} row {index}"
        );
    }
}

#[test]
fn counted_lazy_list_builds_only_a_nearby_window_and_paints_six_rows() {
    for count in [20, 8] {
        let builds = Rc::new(RefCell::new(Vec::new()));
        let scroll = ScrollController::new();
        let mut runtime = Runtime::new(sliver_scene(
            Axis::Vertical,
            count,
            100.,
            &scroll,
            builds.clone(),
        ))
        .unwrap();
        let list = frame(&mut runtime, Instant::now());
        assert_eq!(painted(&list, count), (0..6).collect::<Vec<_>>());
        check_bounds(&runtime, Axis::Vertical, 0..6, 0., 100.);
        assert!(
            builds
                .borrow()
                .iter()
                .all(|&index| index < count && index < 9)
        );
        if count == 20 {
            assert!(builds.borrow().len() < count);
        }
    }
}

fn fling(runtime: &mut Runtime, axis: Axis, at: Instant, main: f32) -> Instant {
    let send = |runtime: &mut Runtime, phase, offset, time| {
        runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            1,
            PointerDeviceKind::Touch,
            if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            point(axis, main + offset, 20.),
            phase,
            time,
        ));
    };
    send(runtime, PointerPhase::Down, 0., at);
    let step = Duration::from_micros(800);
    for i in 0..=50 {
        let stamp = at + step * i;
        send(runtime, PointerPhase::Move, -4. * i as f32, stamp);
        if i == 20 || i == 40 {
            frame(runtime, stamp);
        }
    }
    let up = at + step * 51;
    send(runtime, PointerPhase::Up, -200., up);
    up
}

#[test]
fn exact_vertical_and_horizontal_fling_end_windows() {
    for (axis, initial_end, final_start, end_offset, origin) in [
        (Axis::Vertical, 6, 14, 1400., 250.),
        (Axis::Horizontal, 8, 12, 1200., 350.),
    ] {
        let scroll = ScrollController::new();
        let mut runtime = Runtime::new(sliver_scene(
            axis,
            20,
            100.,
            &scroll,
            Rc::new(RefCell::new(Vec::new())),
        ))
        .unwrap();
        let start = Instant::now();
        let first = frame(&mut runtime, start);
        assert_eq!(painted(&first, 20), (0..initial_end).collect::<Vec<_>>());
        check_bounds(&runtime, axis, 0..initial_end, 0., 100.);
        let up = fling(
            &mut runtime,
            axis,
            start + Duration::from_millis(100),
            origin,
        );
        let mut after = frame(&mut runtime, up);
        for index in 1..=300 {
            if !runtime.frame_requested() {
                break;
            }
            after = frame(&mut runtime, up + Duration::from_millis(16 * index));
        }
        assert_eq!(scroll.offset(), end_offset, "{axis:?}");
        assert_eq!(painted(&after, 20), (final_start..20).collect::<Vec<_>>());
        check_bounds(&runtime, axis, final_start..20, end_offset, 100.);
    }
}

#[test]
fn changing_prototype_reflows_the_same_view_in_both_directions() {
    let scroll = ScrollController::new();
    let builds = Rc::new(RefCell::new(Vec::new()));
    let root = |extent| sliver_scene(Axis::Vertical, 10, extent, &scroll, builds.clone());
    let mut runtime = Runtime::new(root(60.)).unwrap();
    let root_id = runtime.tree().root().unwrap();
    let first = frame(&mut runtime, Instant::now());
    assert_eq!(painted(&first, 10), (0..10).collect::<Vec<_>>());

    for (extent, count, offset) in [(120., 5, 600.), (60., 10, 0.)] {
        runtime.schedule_update(root_id, root(extent)).unwrap();
        let list = frame(&mut runtime, Instant::now());
        check_bounds(&runtime, Axis::Vertical, 0..count, 0., extent);
        assert_eq!(painted(&list, 10), (0..count).collect::<Vec<_>>());
        assert_eq!(scroll.max_offset(), offset);
    }
}

#[test]
fn same_widget_instance_can_be_the_measure_only_prototype_and_the_first_row() {
    let shared_layouts = Rc::new(Cell::new(0));
    let item = Widget::from(LayoutBuilder::new({
        let shared_layouts = shared_layouts.clone();
        move |_, _| {
            shared_layouts.set(shared_layouts.get() + 1);
            Widget::box_(Size::new(90., 60.), row_color(0))
        }
    }))
    .with_key(1_u64);
    let list: Box<dyn Sliver> = Box::new(SliverPrototypeExtentList::new(
        10,
        item.clone(),
        move |index| {
            if index == 0 {
                item.clone()
            } else {
                Widget::box_(Size::ZERO, row_color(index))
            }
        },
    ));
    let mut runtime = Runtime::new(CustomScrollView::new([list]).into()).unwrap();
    let picture = frame(&mut runtime, Instant::now());
    assert_eq!(
        shared_layouts.get(),
        2,
        "the prototype and first visible row have independent layout mounts"
    );
    assert_eq!(painted(&picture, 10), (0..10).collect::<Vec<_>>());
}

#[test]
fn laid_out_prototype_has_an_exact_zero_paint_transform() {
    let scroll = ScrollController::new();
    let mut runtime = Runtime::new(sliver_scene(
        Axis::Vertical,
        20,
        100.,
        &scroll,
        Rc::new(RefCell::new(Vec::new())),
    ))
    .unwrap();
    let picture = frame(&mut runtime, Instant::now());
    assert_eq!(painted(&picture, 20), (0..6).collect::<Vec<_>>());
    let tree = runtime.tree();
    let id = tree.element_with_key(&PROTOTYPE_KEY.into()).unwrap();
    let viewport = tree.element_with_key(&VIEW_KEY.into()).unwrap();
    let destination = tree.element_address(viewport);
    assert!(destination.is_some());
    assert_eq!(tree.element_layout_size(id), Some(Size::new(800., 100.)));
    assert_eq!(
        tree.element_paint_geometry(id),
        Some((Matrix4::ZERO, Size::new(800., 100.)))
    );
    assert_eq!(
        tree.element_transform_to(id, destination).unwrap(),
        Transform::scale(0.)
    );
    assert_eq!(
        tree.element_transform_to(id, tree.element_address(id))
            .unwrap(),
        Transform::IDENTITY
    );
    // The parent's direct transform acts on the key-scope box, not the
    // widget beneath it. It must erase the existing matrix completely.
    let scope = tree.parent(id).unwrap();
    let sliver_parent = tree.parent(scope).unwrap();
    let mut direct = Matrix4::translation(13., 7., 2.);
    assert!(tree.apply_child_paint_transform(
        tree.render_id(sliver_parent).unwrap(),
        tree.render_id(scope).unwrap(),
        &mut direct,
    ));
    assert_eq!(direct, Matrix4::ZERO);
    // Row 6 is laid out in cache just below the physical viewport, and is
    // not painted this frame, but still has an ordinary sliver transform.
    let cached = tree.element_with_key(&7_u64.into()).unwrap();
    assert_eq!(
        tree.element_transform_to(cached, destination).unwrap(),
        Transform::translation(Offset::new(0., 600.))
    );
    let local = tree
        .element_local_to_global(id, Offset::new(10., 10.), destination)
        .unwrap();
    assert!(local.x.is_nan() && local.y.is_nan());
    assert_eq!(
        tree.element_global_to_local(id, Offset::new(10., 10.), destination)
            .unwrap(),
        Offset::ZERO
    );
}

#[test]
fn nullable_builder_discovers_the_end_and_explicit_list_uses_the_same_layout() {
    for explicit in [false, true] {
        let builds = Rc::new(RefCell::new(Vec::new()));
        let prototype = Widget::box_(Size::new(5., 100.), PROTOTYPE_COLOR);
        let render =
            |index: usize| Widget::box_(Size::ZERO, row_color(index)).with_key(index as u64 + 1);
        let list: Box<dyn Sliver> = Box::new(if explicit {
            SliverPrototypeExtentList::list(prototype, (0..7).map(render))
        } else {
            let builds = builds.clone();
            SliverPrototypeExtentList::builder(prototype, None, move |index| {
                builds.borrow_mut().push(index);
                (index < 7).then(|| render(index))
            })
        });
        let scroll = ScrollController::new();
        let mut runtime = Runtime::new(
            CustomScrollView::new([list])
                .controller(scroll.clone())
                .into(),
        )
        .unwrap();
        let display = frame(&mut runtime, Instant::now());
        assert_eq!(painted(&display, 7), (0..6).collect::<Vec<_>>());
        assert_eq!(scroll.max_offset(), 100.);
        if !explicit {
            assert_eq!(builds.borrow().as_slice(), &[0, 1, 2, 3, 4, 5, 6, 7]);
        }
        assert!(scroll.jump_to_position(100.));
        let display = frame(&mut runtime, Instant::now());
        assert_eq!(painted(&display, 7), (1..7).collect::<Vec<_>>());
    }
}
