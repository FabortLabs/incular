//! Mounted Flutter 3.50 viewport placement, cache and mixed-sliver routing.
use std::time::{Duration, Instant};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, PointerDeviceKind, PointerPhase, Rect, Size};
use incular_gestures::PointerEvent;
use incular_scroll::ScrollController;
use incular_widgets::{
    Center, CustomScrollView, Directionality, SizedBox, Sliver, SliverFixedExtentList, SliverGrid,
    SliverGridDelegate, SliverGridRegularTileLayout, SliverList, SliverToBoxAdapter, Text,
    Viewport, Widget,
    internal::{Key, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const PORT: Key = Key::Value(66300);

fn key(index: usize) -> Key {
    Key::Value(66301 + index as u64)
}

fn frame(tree: &mut WidgetTree, at: Instant) {
    tree.pump_scroll_flings(at, false);
    tree.layout(Constraints::tight(VIEW)).unwrap();
    tree.update_compositor(at).unwrap();
}

fn bounds(tree: &WidgetTree, key: &Key) -> Rect {
    tree.element_bounds(tree.element_with_key(key).unwrap())
        .unwrap()
}

#[test]
fn raw_viewport_positions_and_hit_rows_match_at_zero_and_nonzero_anchors() {
    for anchor in [0., 100.] {
        for (offset, visible) in [
            (0., [true, true, false, false, false]),
            (200., [true, true, false, false, false]),
            (600., [false, true, true, false, false]),
            (900., [false, false, true, true, false]),
        ] {
            let controller = ScrollController::new().with_initial_scroll_offset(offset);
            let slivers = (0..5).map(|index| {
                Box::new(SliverToBoxAdapter::new(
                    Widget::box_(Size::new(800., 400.), Color::WHITE).with_key(key(index)),
                )) as Box<dyn Sliver>
            });
            let viewport = Viewport::new(slivers)
                .controller(controller.clone())
                .anchor(anchor / VIEW.height);
            let mut tree = WidgetTree::new();
            tree.mount(
                Directionality::new(TextDirection::Ltr, Widget::from(viewport).with_key(PORT))
                    .into(),
            )
            .unwrap();
            frame(&mut tree, Instant::now());

            let viewport = bounds(&tree, &PORT);
            assert_eq!(viewport, Rect::from_origin_size(Offset::ZERO, VIEW));
            assert_eq!(controller.offset(), offset);
            for (index, expected_visible) in visible.into_iter().enumerate() {
                let node = tree.element_with_key(&key(index)).unwrap();
                let rect = tree.element_bounds(node).unwrap();
                let y = index as f32 * 400. + anchor - offset;
                assert!(
                    (rect.origin.y - y).abs() < 0.0001,
                    "offset={offset}, anchor={anchor}: {rect:?}"
                );
                assert_eq!(rect.size, Size::new(800., 400.));
                let top = rect.origin.y.max(0.);
                let bottom = (rect.origin.y + rect.size.height).min(VIEW.height);
                assert_eq!(top < bottom, expected_visible);
                if expected_visible {
                    assert_eq!(
                        tree.hit_test(Offset::new(400., (top + bottom) * 0.5)),
                        tree.render_id(node)
                    );
                }
            }
        }
    }
}

#[test]
fn empty_grids_keep_a_zero_scroll_range_with_both_delegate_kinds_and_static_list() {
    assert_eq!(
        SliverGridRegularTileLayout::new(1, 110., 100., 100., 100., false)
            .compute_max_scroll_offset(0),
        0.
    );
    let controller = ScrollController::new();
    let static_grid = SliverGrid::list(
        SliverGridDelegate::fixed_cross_axis_count(2),
        std::iter::empty::<Widget>(),
    );
    let fixed = SliverGrid::builder(
        0,
        SliverGridDelegate::fixed_cross_axis_count(1)
            .main_axis_spacing(10.)
            .child_aspect_ratio(2.1),
        |_| -> Widget { panic!("cannot materialize a zero-count grid") },
    );
    let max = SliverGrid::builder(
        0,
        SliverGridDelegate::max_cross_axis_extent(30.),
        |_| -> Widget { panic!("cannot materialize a zero-count grid") },
    );
    let mut tree = WidgetTree::new();
    let make = |sliver| {
        Directionality::new(
            TextDirection::Ltr,
            Widget::from(
                CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>])
                    .controller(controller.clone()),
            )
            .with_key(PORT),
        )
        .into()
    };
    let root = tree.mount(make(fixed)).unwrap();
    let start = Instant::now();
    for (index, update) in [None, Some(max), Some(static_grid)].into_iter().enumerate() {
        if let Some(grid) = update {
            tree.update(root, make(grid)).unwrap();
        }
        frame(&mut tree, start + Duration::from_millis(index as u64 * 16));
        assert_eq!(bounds(&tree, &PORT).size, VIEW);
        assert!(controller.has_clients());
        assert_eq!(controller.max_offset(), 0.);
        assert_eq!(controller.offset(), 0.);
    }
}

#[test]
fn mixed_slivers_share_the_same_scroll_coordinate_through_a_real_drag() {
    let label = |name, index| Widget::from(Text::new(name)).with_key(key(index));
    let first = SliverList::list([
        Widget::from(SizedBox::new().height(22.2).child(label("TOP", 0))),
        Widget::from(SizedBox::new().height(22.2)),
        Widget::from(SizedBox::new().height(22.2)),
    ]);
    let fixed = SliverFixedExtentList::list(
        22.2,
        [
            Widget::from(SizedBox::shrink()),
            label("A", 1),
            Widget::from(SizedBox::shrink()),
        ],
    );
    let grid = SliverGrid::list(
        SliverGridDelegate::fixed_cross_axis_count(2),
        [
            Widget::from(SizedBox::shrink()),
            label("B", 2),
            Widget::from(SizedBox::shrink()),
        ],
    );
    let last = SliverList::list([
        Widget::from(SizedBox::new().height(22.2)),
        Widget::from(SizedBox::new().height(22.2)),
        Widget::from(SizedBox::new().height(22.2).child(label("BOTTOM", 3))),
    ]);
    let children: [Box<dyn Sliver>; 4] = [
        Box::new(first),
        Box::new(fixed),
        Box::new(grid),
        Box::new(last),
    ];
    let controller = ScrollController::new();
    let scroll = CustomScrollView::new(children).controller(controller.clone());
    let view = Directionality::new(TextDirection::Ltr, Widget::from(scroll).with_key(PORT));
    let widget = Center::new(SizedBox::new().width(44.4).height(60.).child(view));
    let mut tree = WidgetTree::new();
    tree.mount(widget.into()).unwrap();
    let at = Instant::now();
    frame(&mut tree, at);
    let clip = bounds(&tree, &PORT);
    assert_eq!(clip.size, Size::new(44.4, 60.));
    let check = |tree: &WidgetTree, expected: [bool; 4]| {
        let observed = std::array::from_fn(|i| {
            tree.element_with_key(&key(i))
                .and_then(|element| tree.element_bounds(element))
                .is_some_and(|rect| rect.intersects(clip))
        });
        assert_eq!(observed, expected, "offset={}", controller.offset());
    };
    check(&tree, [true, false, false, false]);
    for (index, (phase, movement, visible)) in [
        (PointerPhase::Down, 0., None),
        (PointerPhase::Move, -70., Some([false, true, false, false])),
        (PointerPhase::Move, -140., Some([false, false, true, false])),
        (PointerPhase::Move, -210., Some([false, false, false, true])),
        (PointerPhase::Cancel, -210., None),
    ]
    .into_iter()
    .enumerate()
    {
        let now = at + Duration::from_millis(index as u64 * 16);
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer: 1,
                phase,
                position: Offset::new(400., 300. + movement),
                time: now,
            },
        );
        if let Some(visible) = visible {
            frame(&mut tree, now);
            let expected = [0., 70., 140., 184.2][index];
            assert!((controller.offset() - expected).abs() < 0.0001);
            check(&tree, visible);
        }
    }
}

fn grid_scene(values: &[usize]) -> Widget {
    let grid = SliverGrid::list(
        SliverGridDelegate::fixed_cross_axis_count(2),
        values
            .iter()
            .map(|&value| Widget::from(Text::new(format!("item {value}"))).with_key(key(value))),
    );
    Directionality::new(
        TextDirection::Ltr,
        CustomScrollView::new([Box::new(grid) as Box<dyn Sliver>]),
    )
    .into()
}

#[test]
fn a_grid_reflow_uses_the_actual_new_rows_and_columns_after_insertions() {
    let mut tree = WidgetTree::new();
    let root = tree.mount(grid_scene(&[0, 1])).unwrap();
    let at = Instant::now();
    frame(&mut tree, at);
    tree.update(root, grid_scene(&[0, 3, 4, 1])).unwrap();
    frame(&mut tree, at + Duration::from_millis(16));
    for (value, expected) in [
        (0, Offset::ZERO),
        (3, Offset::new(400., 0.)),
        (4, Offset::new(0., 400.)),
        (1, Offset::new(400., 400.)),
    ] {
        let rect = bounds(&tree, &key(value));
        assert_eq!(rect.origin, expected);
        assert_eq!(rect.size, Size::new(400., 400.));
    }
}

#[test]
fn larger_cross_spacing_never_makes_a_grid_tile_negative() {
    let grid = SliverGrid::list(
        SliverGridDelegate::fixed_cross_axis_count(2)
            .cross_axis_spacing(8.)
            .main_axis_spacing(8.),
        ["A", "B", "C", "D"]
            .into_iter()
            .enumerate()
            .map(|(index, name)| Widget::from(Center::new(Text::new(name))).with_key(key(index))),
    );
    let view = Directionality::new(
        TextDirection::Ltr,
        CustomScrollView::new([Box::new(grid) as Box<dyn Sliver>]),
    );
    let mut tree = WidgetTree::new();
    tree.mount(Center::new(SizedBox::square(4.).child(view)).into())
        .unwrap();
    frame(&mut tree, Instant::now());
    for index in 0..4 {
        assert_eq!(bounds(&tree, &key(index)).size, Size::ZERO);
    }
}

#[test]
fn nonzero_fixed_and_grid_child_semantic_indices_reach_the_published_nodes() {
    use incular_widgets::SliverChildBuilderDelegate;
    for (grid, offset) in [(false, 10), (true, 7)] {
        let sliver: Box<dyn Sliver> = if grid {
            Box::new(SliverGrid::delegate(
                SliverChildBuilderDelegate::new(|index| {
                    Some(Center::new(Text::new(format!("item {index}"))).into())
                })
                .child_count(3)
                .semantic_index_offset(offset),
                SliverGridDelegate::fixed_cross_axis_count(2),
            ))
        } else {
            Box::new(SliverFixedExtentList::delegate(
                50.,
                SliverChildBuilderDelegate::new(|index| {
                    Some(Text::new(format!("item {index}")).into())
                })
                .child_count(3)
                .semantic_index_offset(offset),
            ))
        };
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(TextDirection::Ltr, CustomScrollView::new([sliver])).into())
            .unwrap();
        frame(&mut tree, Instant::now());
        tree.update_semantics();
        for index in 0..3 {
            let label = format!("item {index}");
            let node = tree
                .semantics()
                .iter()
                .find_map(|(_, node)| {
                    (node.label.as_deref() == Some(label.as_str())).then_some(node)
                })
                .unwrap();
            assert_eq!(
                node.state.item_index,
                Some(index + offset),
                "grid={grid} {label}"
            );
        }
    }
}

#[test]
fn fixed_sliver_layout_dimensions_can_be_read_before_and_after_a_jump() {
    use incular_scroll::SliverLayoutDimensions;

    let controller = ScrollController::new();
    let fixed = SliverFixedExtentList::new(20, 100., |index| Text::new(format!("Item {index}")));
    let list =
        CustomScrollView::new([Box::new(fixed) as Box<dyn Sliver>]).controller(controller.clone());
    let widget = Directionality::new(TextDirection::Ltr, Widget::from(list).with_key(PORT));
    let mut tree = WidgetTree::new();
    tree.mount(widget.into()).unwrap();
    let at = Instant::now();
    for (step, offset) in [0., 150.].into_iter().enumerate() {
        if step != 0 {
            assert!(controller.jump_to(offset));
        }
        frame(&mut tree, at + Duration::from_millis(step as u64 * 16));
        let viewport = tree.element_with_key(&PORT).unwrap();
        assert_eq!(
            tree.viewport_sliver_layout_dimensions(viewport, 0),
            Some(SliverLayoutDimensions {
                scroll_offset: offset,
                preceding_scroll_extent: 0.,
                viewport_main_axis_extent: 600.,
                cross_axis_extent: 800.,
            })
        );
        assert_eq!(tree.viewport_sliver_layout_dimensions(viewport, 1), None);
    }
}
