use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Axis, AxisDirection, Constraints};
use incular_core::{Color, Offset, PointerPhase, Size};
use incular_gestures::PointerEvent;
use incular_rendering::{DisplayList, PaintCommand};
use incular_scroll::ScrollController;
use incular_widgets::{
    CacheExtentStyle, Center, ChildVicinity, GestureDetector, GlobalKey, HitTestBehavior,
    TwoDimensionalChildDelegate, TwoDimensionalViewport, Widget, internal::WidgetTree,
};

type Delegate = TwoDimensionalChildDelegate<Widget>;

fn viewport(
    delegate: Delegate,
    controllers: &[ScrollController; 2],
    main: Axis,
    directions: (AxisDirection, AxisDirection),
    cache: f32,
) -> Widget {
    let mut next = TwoDimensionalViewport::new(
        delegate,
        controllers[0].clone(),
        controllers[1].clone(),
        200.0,
        200.0,
    );
    next.set_main_axis(main);
    next.set_axis_directions(directions.0, directions.1);
    next.set_cache_extent(cache, CacheExtentStyle::Pixels);
    next.into()
}

fn frame(tree: &mut WidgetTree, size: Size) -> DisplayList {
    tree.layout(Constraints::tight(size)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    tree.try_paint().unwrap()
}

fn color(cell: ChildVicinity) -> Color {
    Color::rgba(cell.x_index as u8 + 1, cell.y_index as u8 + 1, 17, 255)
}

fn ordered_cells(rows: usize, cols: usize, main: Axis) -> Vec<ChildVicinity> {
    if main == Axis::Vertical {
        (0..rows)
            .flat_map(|y| (0..cols).map(move |x| ChildVicinity::new(x, y)))
            .collect()
    } else {
        (0..cols)
            .flat_map(|x| (0..rows).map(move |y| ChildVicinity::new(x, y)))
            .collect()
    }
}

#[test]
fn debug_children_use_real_paint_order_and_render_identity_without_materializing_cells() {
    let builds = Rc::new(Cell::new(0));
    let controllers = [ScrollController::new(), ScrollController::new()];
    let delegate = TwoDimensionalChildDelegate::new(6, 6, {
        let builds = builds.clone();
        move |cell| {
            builds.set(builds.get() + 1);
            Some(Widget::box_(Size::new(200., 200.), color(cell)))
        }
    });
    let scene = |main_axis| {
        viewport(
            delegate.clone(),
            &controllers,
            main_axis,
            (AxisDirection::Right, AxisDirection::Down),
            0.,
        )
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(Axis::Vertical)).unwrap();
    assert!(tree.debug_describe_two_dimensional_children(root).is_none());
    let size = Size::new(800., 600.);
    for main_axis in [Axis::Vertical, Axis::Horizontal] {
        tree.update(root, scene(main_axis)).unwrap();
        let _ = frame(&mut tree, size);
        let before = builds.get();
        let diagnostics = tree.debug_describe_two_dimensional_children(root).unwrap();
        assert_eq!(diagnostics.len(), 20);
        assert_eq!(builds.get(), before);
        let first_cell = ChildVicinity::new(0, 0);
        let first = tree.two_dimensional_child(root, first_cell).unwrap();
        assert!(tree.render_compositing_layer(first).is_some());
        let identity = tree.render_id(first).unwrap();
        assert_eq!(
            diagnostics[0],
            format!("{first_cell}: RepaintBoundary {identity:?}")
        );
        for (line, cell) in diagnostics.iter().zip(ordered_cells(4, 5, main_axis)) {
            assert!(line.starts_with(&format!("{cell}: ")), "{line}");
        }
    }
}

#[test]
fn main_axis_changes_the_live_child_order_in_partial_and_complete_grids() {
    for (rows, cols, shown_rows, shown_cols, size) in [
        (6, 6, 4, 5, Size::new(800.0, 600.0)),
        (10, 5, 10, 5, Size::new(1000.0, 2000.0)),
    ] {
        let controllers = [ScrollController::new(), ScrollController::new()];
        let delegate = TwoDimensionalChildDelegate::new(rows, cols, |cell| {
            Some(Widget::box_(Size::new(200.0, 200.0), color(cell)))
        });
        let view = |main| {
            viewport(
                delegate.clone(),
                &controllers,
                main,
                (AxisDirection::Right, AxisDirection::Down),
                0.0,
            )
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(view(Axis::Vertical)).unwrap();
        for main in [Axis::Vertical, Axis::Horizontal, Axis::Vertical] {
            tree.update(root, view(main)).unwrap();
            let display = frame(&mut tree, size);
            let children = tree.children(root).unwrap();
            let expected = ordered_cells(shown_rows, shown_cols, main);
            assert_eq!(children.len(), expected.len());
            for (&child, &cell) in children.iter().zip(&expected) {
                let actual = tree.element_bounds(child).unwrap();
                assert_eq!(
                    actual.origin,
                    Offset::new(200.0 * cell.x_index as f32, 200.0 * cell.y_index as f32)
                );
                assert_eq!(actual.size, Size::new(200.0, 200.0));
                let visible = actual.origin.x < size.width && actual.origin.y < size.height;
                assert_eq!(tree.render_compositing_layer(child).is_some(), visible);
            }
            if rows == shown_rows && cols == shown_cols {
                let painted: Vec<_> = display
                    .expanded()
                    .commands()
                    .iter()
                    .filter_map(|command| match command {
                        PaintCommand::Rect { color, .. } => Some(*color),
                        _ => None,
                    })
                    .collect();
                assert_eq!(painted, expected.into_iter().map(color).collect::<Vec<_>>());
            }
        }
    }
}

#[test]
fn only_the_visible_centered_cells_receive_real_taps_in_each_orientation() {
    let controllers = [ScrollController::new(), ScrollController::new()];
    let keys = Rc::new((0..400).map(|_| GlobalKey::new()).collect::<Vec<_>>());
    let tapped = Rc::new(RefCell::new(Vec::new()));
    let delegate = TwoDimensionalChildDelegate::new(20, 20, {
        let keys = keys.clone();
        let tapped = tapped.clone();
        move |cell| {
            let target = GestureDetector::new(Widget::box_(Size::new(56.0, 56.0), Color::WHITE))
                .behavior(HitTestBehavior::Opaque)
                .on_tap({
                    let tapped = tapped.clone();
                    move || tapped.borrow_mut().push(cell)
                });
            Some(
                Center::new(Widget::from(target).with_key(keys[cell.y_index * 20 + cell.x_index]))
                    .into(),
            )
        }
    });
    let view = |directions| {
        viewport(
            delegate.clone(),
            &controllers,
            Axis::Vertical,
            directions,
            500.0,
        )
    };
    let forward = (AxisDirection::Right, AxisDirection::Down);
    let reverse = (AxisDirection::Left, AxisDirection::Up);
    let mut tree = WidgetTree::new();
    let root = tree.mount(view(forward)).unwrap();
    for (directions, centers) in [
        (
            forward,
            [Offset::new(100.0, 100.0), Offset::new(500.0, 500.0)],
        ),
        (
            reverse,
            [Offset::new(700.0, 500.0), Offset::new(300.0, 100.0)],
        ),
    ] {
        tree.update(root, view(directions)).unwrap();
        let _ = frame(&mut tree, Size::new(800.0, 600.0));
        tapped.borrow_mut().clear();
        let offscreen = tree.element_with_key(&keys[5 * 20 + 5].into()).unwrap();
        let rect = tree.element_bounds(offscreen).unwrap();
        let outside = Offset::new(
            rect.origin.x + rect.size.width / 2.0,
            rect.origin.y + rect.size.height / 2.0,
        );
        let now = Instant::now();
        for (index, position) in centers.into_iter().chain([outside]).enumerate() {
            for (phase, delay) in [(PointerPhase::Down, 0), (PointerPhase::Up, 10)] {
                tree.dispatch_gesture(PointerEvent {
                    pointer: index as u64 + 1,
                    position,
                    phase,
                    time: now + Duration::from_millis(100 * index as u64 + delay),
                });
            }
        }
        assert_eq!(
            &*tapped.borrow(),
            &[ChildVicinity::new(0, 0), ChildVicinity::new(2, 2)]
        );
    }
}

#[test]
fn a_layout_hit_agrees_with_taps_at_partial_cell_and_viewport_edges() {
    use incular_config::Clip;

    let size = Size::new(300., 250.);
    let child = |x, y| Some(ChildVicinity::new(x, y));
    let outside = [
        (Offset::new(-20., 20.), None),
        (Offset::new(20., -20.), None),
        (Offset::new(300., 20.), None),
        (Offset::new(320., 20.), None),
        (Offset::new(20., 250.), None),
        (Offset::new(20., 270.), None),
    ];
    for clip in [Clip::None, Clip::HardEdge] {
        for (axes, inside) in [
            (
                (AxisDirection::Right, AxisDirection::Down),
                [
                    (Offset::ZERO, child(0, 0)),
                    (Offset::new(199., 199.), child(0, 0)),
                    (Offset::new(200., 200.), child(1, 1)),
                    (Offset::new(299., 249.), child(1, 1)),
                ],
            ),
            (
                (AxisDirection::Left, AxisDirection::Up),
                [
                    (Offset::ZERO, child(1, 1)),
                    (Offset::new(99., 49.), child(1, 1)),
                    (Offset::new(100., 50.), child(0, 0)),
                    (Offset::new(299., 249.), child(0, 0)),
                ],
            ),
        ] {
            let taps = Rc::new(RefCell::new(Vec::new()));
            let delegate = TwoDimensionalChildDelegate::new(2, 2, {
                let taps = taps.clone();
                move |cell| {
                    let taps = taps.clone();
                    Some(
                        GestureDetector::new(Widget::box_(Size::new(200., 200.), color(cell)))
                            .behavior(HitTestBehavior::Opaque)
                            .on_tap(move || taps.borrow_mut().push(cell))
                            .into(),
                    )
                }
            });
            let mut view = TwoDimensionalViewport::new(
                delegate,
                ScrollController::new(),
                ScrollController::new(),
                200.,
                200.,
            );
            view.set_axis_directions(axes.0, axes.1);
            view.set_clip_behavior(clip);
            let mut tree = WidgetTree::new();
            let root = tree.mount(view.into()).unwrap();
            let _ = frame(&mut tree, size);

            let now = Instant::now();
            for (index, (position, expected)) in inside.into_iter().chain(outside).enumerate() {
                taps.borrow_mut().clear();
                for (phase, delay) in [(PointerPhase::Down, 0), (PointerPhase::Up, 10)] {
                    tree.dispatch_gesture(PointerEvent {
                        pointer: index as u64 + 1,
                        position,
                        phase,
                        time: now + Duration::from_millis(100 * index as u64 + delay),
                    });
                }
                let actual = &*taps.borrow();
                assert_eq!(
                    actual.as_slice(),
                    expected.as_slice(),
                    "mounted tap at {position:?}, {axes:?}, {clip:?}"
                );
                assert_eq!(
                    tree.two_dimensional_layout(root)
                        .unwrap()
                        .hit_test(position),
                    expected,
                    "layout query at {position:?}, {axes:?}, {clip:?}"
                );
            }
        }
    }
}
