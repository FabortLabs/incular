//! Viewport-configuration and ordinary-list-scrolling coverage.
//!
//! Initial scrolling ledger group: `Scrollable`, `Viewport`,
//! `CustomScrollView`, `ListView`, `SliverList`, and the `restored`
//! `ScrollController` attachment. Grids, pages, animated lists,
//! two-dimensional views, and physics internals belong to later groups.
//! Offset ownership stays with `ScrollController` (`incular-scroll`);
//! retained layout stays in Widgets.

mod common;

use common::*;
use incular_config::{Axis, Constraints, EdgeInsets};
use incular_core::{Color, Offset, Size};
use incular_scroll::{ScrollController, ScrollPhysics};
use incular_semantics::SemanticRole;
use incular_widgets::internal::{Key, TreeError};
use incular_widgets::{
    Column, DraggableScrollableSheet, ListView, ListWheelScrollView, ListWheelViewport,
    RawScrollbar, Scrollable, Semantics, SingleChildScrollView, TwoDimensionalChildDelegate,
    TwoDimensionalScrollable, TwoDimensionalViewport, Viewport, WheelChildDelegate,
};
use std::time::Instant;

fn rows(count: usize) -> Vec<Widget> {
    (0..count)
        .map(|_| Widget::box_(Size::new(80., 40.), Color::WHITE))
        .collect()
}

fn slivers(count: usize) -> Vec<Box<dyn Sliver>> {
    vec![Box::new(SliverList::builder(count, |_| {
        Widget::box_(Size::new(80., 40.), Color::WHITE)
    })) as Box<dyn Sliver>]
}

fn subtree_geometry(
    tree: &WidgetTree,
    root: incular_widgets::internal::ElementId,
) -> Vec<(Offset, Size)> {
    let mut geometry = Vec::new();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        let rect = tree.element_bounds(id).expect("element has bounds");
        geometry.push((rect.origin, rect.size));
        if let Some(kids) = tree.children(id) {
            stack.extend(kids.iter().rev());
        }
    }
    geometry
}

fn mount_tight(
    tree: &mut WidgetTree,
    widget: Widget,
    w: f32,
    h: f32,
) -> incular_widgets::internal::ElementId {
    let root = tree.mount(widget).expect("mount");
    tree.layout(Constraints::tight(Size::new(w, h)))
        .expect("layout");
    root
}

#[test]
fn viewport_builder_defaults_match_new() {
    let mut via_builder = WidgetTree::new();
    let builder_root = mount_tight(
        &mut via_builder,
        Viewport::builder().slivers(slivers(3)).build().into(),
        200.,
        200.,
    );
    let mut via_ctor = WidgetTree::new();
    let ctor_root = mount_tight(&mut via_ctor, Viewport::new(slivers(3)).into(), 200., 200.);
    assert_eq!(
        subtree_geometry(&via_builder, builder_root),
        subtree_geometry(&via_ctor, ctor_root)
    );
}

#[test]
fn custom_scroll_view_builder_defaults_match_new() {
    let mut via_builder = WidgetTree::new();
    let builder_root = mount_tight(
        &mut via_builder,
        CustomScrollView::builder()
            .slivers(slivers(3))
            .build()
            .into(),
        200.,
        200.,
    );
    let mut via_ctor = WidgetTree::new();
    let ctor_root = mount_tight(
        &mut via_ctor,
        CustomScrollView::new(slivers(3)).into(),
        200.,
        200.,
    );
    assert_eq!(
        subtree_geometry(&via_builder, builder_root),
        subtree_geometry(&via_ctor, ctor_root)
    );
}

#[test]
fn list_view_builder_defaults_match_new() {
    // ListView carries an Rc strategy/callbacks so it has no structural
    // equality; parity is proven geometrically.
    let mut via_builder = WidgetTree::new();
    let builder_root = mount_tight(
        &mut via_builder,
        ListView::typed_builder().children(rows(3)).build().into(),
        200.,
        200.,
    );
    let mut via_ctor = WidgetTree::new();
    let ctor_root = mount_tight(&mut via_ctor, ListView::new(rows(3)).into(), 200., 200.);
    assert_eq!(
        subtree_geometry(&via_builder, builder_root),
        subtree_geometry(&via_ctor, ctor_root)
    );
}

#[test]
fn scrollable_builds_viewport_from_builder() {
    for supplied in [true, false] {
        let built = std::rc::Rc::new(std::cell::RefCell::new(None));
        let first = Key::Value(800_000);
        let second = Key::Value(800_001);
        let mut view = Scrollable::new({
            let built = built.clone();
            move |controller: &ScrollController| {
                *built.borrow_mut() = Some(controller.clone());
                Viewport::new(vec![Box::new(SliverList::builder(20, |index| {
                    Widget::box_(Size::new(80., 40.), Color::WHITE)
                        .with_key(Key::Value(800_000 + index as u64))
                })) as Box<dyn Sliver>])
                .controller(controller.clone())
            }
        });
        let passed = ScrollController::new();
        if supplied {
            view = view.controller(passed.clone());
        }
        let mut tree = WidgetTree::new();
        mount_tight(&mut tree, view.into(), 100., 100.);
        let controller = built
            .borrow()
            .clone()
            .expect("builder receives the position");
        if supplied {
            assert_eq!(controller, passed);
        }
        let origin_of = |tree: &WidgetTree, child| tree.element_bounds(child).unwrap().origin;
        let first_tile = tree.element_with_key(&first).expect("first real row");
        let second_tile = tree.element_with_key(&second).expect("second real row");
        assert_eq!(origin_of(&tree, first_tile), Offset::ZERO);
        assert_eq!(origin_of(&tree, second_tile), Offset::new(0., 40.));
        assert!(controller.max_offset() >= 40.);
        assert!(controller.jump_to(40.));
        tree.layout(Constraints::tight(Size::new(100., 100.)))
            .unwrap();
        assert_eq!(controller.offset(), 40.);
        assert_eq!(tree.element_with_key(&first), Some(first_tile));
        assert_eq!(tree.element_with_key(&second), Some(second_tile));
        assert_eq!(origin_of(&tree, first_tile), Offset::new(0., -40.));
        assert_eq!(origin_of(&tree, second_tile), Offset::ZERO);

        // At 400 the leading edge of the default 250px cache is 150,
        // beyond both the first and second rows.
        assert!(controller.jump_to(400.));
        tree.layout(Constraints::tight(Size::new(100., 100.)))
            .unwrap();
        assert_eq!(controller.offset(), 400.);
        assert!(!tree.element_exists(first_tile));
        assert!(!tree.element_exists(second_tile));
    }
}

#[test]
fn viewport_axis_direction_lays_out_slivers() {
    for (axis, first_size, second_origin) in [
        (Axis::Vertical, Size::new(200., 40.), Offset::new(0., 40.)),
        (Axis::Horizontal, Size::new(80., 200.), Offset::new(80., 0.)),
    ] {
        let controller = ScrollController::new();
        let mut tree = WidgetTree::new();
        let root = mount_tight(
            &mut tree,
            Viewport::new(slivers(3))
                .axis_direction(axis)
                .controller(controller.clone())
                .into(),
            200.,
            200.,
        );
        let kids = tree.children(root).expect("items").to_vec();
        assert_eq!(kids.len(), 3);
        let first = tree.element_bounds(kids[0]).expect("bounds");
        let second = tree.element_bounds(kids[1]).expect("bounds");
        assert_eq!(first.size, first_size);
        assert_eq!(second.origin, second_origin);
        // The attached controller drives the viewport it was given.
        let max = controller.max_offset();
        assert!(max >= 0.);
        if max > 0. {
            assert!(controller.jump_to(max));
            tree.layout(Constraints::tight(Size::new(200., 200.)))
                .expect("layout");
            let shifted = tree.element_bounds(kids[0]).expect("bounds");
            let delta = if axis == Axis::Vertical {
                Offset::new(0., -max)
            } else {
                Offset::new(-max, 0.)
            };
            assert_eq!(shifted.origin, first.origin + delta);
        }
    }
}

#[test]
fn list_view_axis_change_reflows_children() {
    let mut tree = WidgetTree::new();
    let root = mount_tight(&mut tree, ListView::new(rows(3)).into(), 200., 200.);
    let vertical: Vec<(Offset, Size)> = tree
        .children(root)
        .expect("items")
        .iter()
        .map(|kid| {
            let rect = tree.element_bounds(*kid).expect("bounds");
            (rect.origin, rect.size)
        })
        .collect();
    assert_eq!(
        vertical,
        vec![
            (Offset::new(0., 0.), Size::new(200., 40.)),
            (Offset::new(0., 40.), Size::new(200., 40.)),
            (Offset::new(0., 80.), Size::new(200., 40.)),
        ]
    );
    tree.update(
        root,
        ListView::new(rows(3))
            .scroll_direction(Axis::Horizontal)
            .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let horizontal: Vec<(Offset, Size)> = tree
        .children(root)
        .expect("items")
        .iter()
        .map(|kid| {
            let rect = tree.element_bounds(*kid).expect("bounds");
            (rect.origin, rect.size)
        })
        .collect();
    assert_eq!(
        horizontal,
        vec![
            (Offset::new(0., 0.), Size::new(80., 200.)),
            (Offset::new(80., 0.), Size::new(80., 200.)),
            (Offset::new(160., 0.), Size::new(80., 200.)),
        ]
    );
}

#[test]
fn list_view_reverse_change_moves_first_child_to_trailing_edge() {
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        ListView::builder(5, |_| Widget::box_(Size::new(80., 40.), Color::WHITE))
            .item_extent(40.)
            .controller(controller.clone())
            .into(),
        100.,
        100.,
    );
    let kids = tree.children(root).expect("items").to_vec();
    assert_eq!(kids.len(), 5);
    assert_eq!(
        tree.element_bounds(kids[0]).expect("bounds").origin,
        Offset::new(0., 0.)
    );
    tree.update(
        root,
        ListView::builder(5, |_| Widget::box_(Size::new(80., 40.), Color::WHITE))
            .item_extent(40.)
            .reverse(true)
            .controller(controller.clone())
            .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    // Flutter 3.41.7 rendering/viewport.dart computeAbsolutePaintOffset,
    // AxisDirection.up: y = size.height - layoutOffset - paintExtent. The first
    // child (layoutOffset 0) sits at the bottom edge: 100 - 0 - 40 = 60, and the
    // reverse change keeps its element (no child keys, updated in place).
    assert_eq!(
        tree.element_bounds(kids[0]).expect("bounds").origin,
        Offset::new(0., 60.)
    );
    // At offset 100 the last child (layoutOffset 160) is the one at the top
    // edge: y = 100 - (160 - 100) - 40 = 0.
    assert!(controller.jump_to(100.));
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert_eq!(
        tree.element_bounds(kids[4]).expect("bounds").origin,
        Offset::new(0., 0.)
    );
}

#[test]
fn list_view_padding_insets_content() {
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        ListView::new(rows(2)).padding(EdgeInsets::all(10.)).into(),
        200.,
        200.,
    );
    let kids = tree.children(root).expect("items").to_vec();
    assert_eq!(kids.len(), 2);
    assert_eq!(
        tree.element_bounds(kids[0]).expect("bounds").origin,
        Offset::new(10., 10.)
    );
    assert_eq!(
        tree.element_bounds(kids[1]).expect("bounds").origin,
        Offset::new(10., 50.)
    );
}

#[test]
fn list_view_shrink_wrap_transition_resizes_to_content() {
    let mut tree = WidgetTree::new();
    let root = tree.mount(ListView::new(rows(3)).into()).expect("mount");
    tree.layout(Constraints::loose(Size::new(200., 300.)))
        .expect("layout");
    let before = tree.element_bounds(root).expect("bounds").size;
    assert_eq!(before, Size::new(200., 300.));
    let kids_before = tree.children(root).expect("items").to_vec();
    tree.update(root, ListView::new(rows(3)).shrink_wrap(true).into())
        .expect("update");
    tree.layout(Constraints::loose(Size::new(200., 300.)))
        .expect("layout");
    let after = tree.element_bounds(root).expect("bounds").size;
    assert_eq!(after, Size::new(200., 120.));
    // The transition re-resolves size without rebuilding the items.
    assert_eq!(tree.children(root).expect("items").to_vec(), kids_before);
}

#[test]
fn list_view_controller_replacement_isolates_old_controller() {
    let first = ScrollController::new();
    let second = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        ListView::new(rows(3)).controller(first.clone()).into(),
        100.,
        100.,
    );
    assert_eq!(first.max_offset(), 20.);
    assert!(first.jump_to(20.));
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    let kids = tree.children(root).expect("items").to_vec();
    let driven: Vec<Offset> = kids
        .iter()
        .map(|kid| tree.element_bounds(*kid).expect("bounds").origin)
        .collect();

    // The retained ListView keeps its position when swapping controllers.
    // Only the new handle can drive it after the handoff.
    tree.update(
        root,
        ListView::new(rows(3)).controller(second.clone()).into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert_eq!(second.offset(), 20.);
    assert_eq!(first.metric_owner(), None);
    assert!(second.metric_owner().is_some());
    let origins = |tree: &WidgetTree| -> Vec<Offset> {
        kids.iter()
            .map(|kid| tree.element_bounds(*kid).expect("bounds").origin)
            .collect()
    };
    assert_eq!(origins(&tree), driven);
    assert!(first.jump_to(0.));
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert_eq!(first.offset(), 0.);
    assert_eq!(second.offset(), 20.);
    assert_eq!(origins(&tree), driven);
    assert!(second.jump_to(0.));
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert_eq!(
        origins(&tree),
        driven
            .iter()
            .map(|point| *point + Offset::new(0., 20.))
            .collect::<Vec<_>>(),
    );
    assert_eq!(tree.children(root).expect("items").to_vec(), kids);
}

#[test]
fn list_view_physics_replacement_changes_input() {
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        ListView::new(rows(5))
            .physics(ScrollPhysics::clamping())
            .controller(controller.clone())
            .into(),
        100.,
        100.,
    );
    assert!(tree.scroll_at(Offset::new(50., 50.), Offset::new(0., 20.)));
    assert_eq!(controller.offset(), 20.);
    // A never-scrollable replacement rejects gesture input while the
    // programmatic position stays put.
    tree.update(
        root,
        ListView::new(rows(5))
            .physics(ScrollPhysics::clamping().never_scrollable())
            .controller(controller.clone())
            .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert!(!tree.scroll_at(Offset::new(50., 50.), Offset::new(0., 20.)));
    assert_eq!(controller.offset(), 20.);
    // Restoring a scrolling physics re-enables input on the same viewport.
    tree.update(
        root,
        ListView::new(rows(5))
            .physics(ScrollPhysics::clamping())
            .controller(controller.clone())
            .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert!(tree.scroll_at(Offset::new(50., 50.), Offset::new(0., 20.)));
    assert_eq!(controller.offset(), 40.);
}

#[test]
fn list_view_cache_extent_widens_materialized_window() {
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        ListView::builder(100, |_| Widget::box_(Size::new(80., 40.), Color::WHITE))
            .cache_extent(0.)
            .into(),
        100.,
        100.,
    );
    assert_eq!(tree.children(root).expect("items").len(), 3);
    tree.update(
        root,
        ListView::builder(100, |_| Widget::box_(Size::new(80., 40.), Color::WHITE))
            .cache_extent(500.)
            .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    // Rows 0..=14 fill the 600 px cache window exactly; row 15 starts at its edge and is not
    // built (Flutter 3.41.7 rendering/sliver_list.dart: children are added while
    // endScrollOffset < targetEndScrollOffset).
    assert_eq!(tree.children(root).expect("items").len(), 15);
    let unmounted = tree.diagnostics().items_unmounted;
    tree.update(
        root,
        ListView::builder(100, |_| Widget::box_(Size::new(80., 40.), Color::WHITE))
            .cache_extent(0.)
            .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    assert_eq!(tree.children(root).expect("items").len(), 3);
    assert!(tree.diagnostics().items_unmounted > unmounted);
}

#[test]
fn custom_scroll_view_cache_extent_changes_materialized_window() {
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        CustomScrollView::new(slivers(100))
            .controller(controller.clone())
            .cache_extent(0.)
            .into(),
        100.,
        100.,
    );
    let diagnostics = tree.sliver_viewport_diagnostics().expect("diagnostics");
    assert_eq!(diagnostics.materialized_item_count, 3);
    tree.update(
        root,
        CustomScrollView::new(slivers(100))
            .controller(controller.clone())
            .cache_extent(500.)
            .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    let diagnostics = tree.sliver_viewport_diagnostics().expect("diagnostics");
    // Row 15 starts exactly at the 600 px cache edge and is excluded, as Flutter 3.41.7
    // rendering/sliver_list.dart stops once endScrollOffset reaches targetEndScrollOffset.
    assert_eq!(diagnostics.materialized_item_count, 15);
    assert!(diagnostics.materialized_range.contains(&14));
    assert!(!diagnostics.materialized_range.contains(&15));
    // Shrinking the window releases the extra children.
    let unmounted = tree.diagnostics().items_unmounted;
    tree.update(
        root,
        CustomScrollView::new(slivers(100))
            .controller(controller.clone())
            .cache_extent(0.)
            .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    let diagnostics = tree.sliver_viewport_diagnostics().expect("diagnostics");
    assert_eq!(diagnostics.materialized_item_count, 3);
    assert!(tree.diagnostics().items_unmounted > unmounted);
}

#[test]
fn custom_scroll_view_horizontal_lays_columns_and_physics_gates_input() {
    // Horizontal lays columns; never-scrollable physics rejects gesture
    // input while programmatic jumps still apply.
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        CustomScrollView::new(slivers(3))
            .scroll_direction(Axis::Horizontal)
            .physics(ScrollPhysics::clamping().never_scrollable())
            .controller(controller.clone())
            .into(),
        200.,
        200.,
    );
    let kids = tree.children(root).expect("items").to_vec();
    assert_eq!(kids.len(), 3);
    assert_eq!(
        tree.element_bounds(kids[1]).expect("bounds").origin,
        Offset::new(80., 0.)
    );
    assert!(!tree.scroll_at(Offset::new(100., 100.), Offset::new(20., 0.)));
    assert_eq!(controller.offset(), 0.);
    assert!(controller.jump_to(40.));
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    assert_eq!(
        tree.render_origin(tree.render_id(kids[0]).expect("render")),
        Offset::new(-40., 0.)
    );
}

#[test]
fn custom_scroll_view_reverse_anchors_trailing_edge() {
    // Flutter 3.41.7 rendering/viewport.dart computeAbsolutePaintOffset,
    // AxisDirection.up: y = size.height - layoutOffset - paintExtent. Five 40px
    // rows in a 100px viewport at offset 0 put the first child at the leading
    // (bottom) edge, y = 100 - 0 - 40 = 60, and the last (layoutOffset 160) at
    // 100 - 160 - 40 = -100.
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        CustomScrollView::new(slivers(5)).reverse(true).into(),
        100.,
        100.,
    );
    let kids = tree.children(root).expect("items").to_vec();
    assert_eq!(kids.len(), 5);
    assert_eq!(
        tree.element_bounds(kids[0]).expect("bounds").origin,
        Offset::new(0., 60.)
    );
    assert_eq!(
        tree.element_bounds(kids[4]).expect("bounds").origin,
        Offset::new(0., -100.)
    );
}

#[test]
fn custom_scroll_view_viewport_resize_retains_children_and_offset() {
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        CustomScrollView::new(slivers(5))
            .controller(controller.clone())
            .into(),
        100.,
        100.,
    );
    assert_eq!(controller.max_offset(), 100.);
    assert!(controller.jump_to(60.));
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    let kids = tree.children(root).expect("items").to_vec();
    // Shrinking the viewport keeps every retained child, the offset, and
    // widens the scroll range instead of dropping state.
    tree.layout(Constraints::tight(Size::new(100., 80.)))
        .expect("layout");
    assert_eq!(controller.offset(), 60.);
    assert_eq!(controller.max_offset(), 120.);
    for kid in &kids {
        assert!(tree.element_exists(*kid));
    }
    assert_eq!(
        tree.element_bounds(kids[0]).expect("bounds").origin,
        Offset::new(0., -60.)
    );
}

#[test]
fn list_view_separated_interleaves_items_and_separators() {
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        ListView::separated(
            3,
            |_| Widget::box_(Size::new(80., 40.), Color::WHITE),
            |_| Widget::box_(Size::new(80., 10.), Color::WHITE),
        )
        .into(),
        200.,
        300.,
    );
    let kids = tree.children(root).expect("items").to_vec();
    assert_eq!(kids.len(), 5);
    let geometry: Vec<(Offset, Size)> = kids
        .iter()
        .map(|kid| {
            let rect = tree.element_bounds(*kid).expect("bounds");
            (rect.origin, rect.size)
        })
        .collect();
    assert_eq!(
        geometry,
        vec![
            (Offset::new(0., 0.), Size::new(200., 40.)),
            (Offset::new(0., 40.), Size::new(200., 10.)),
            (Offset::new(0., 50.), Size::new(200., 40.)),
            (Offset::new(0., 90.), Size::new(200., 10.)),
            (Offset::new(0., 100.), Size::new(200., 40.)),
        ]
    );
}

#[test]
fn list_view_prototype_item_measures_children() {
    use incular_rendering::PaintCommand;

    let prototype_ink = Color::rgba(243, 40, 160, 255);
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        ListView::builder(3, |index| {
            Widget::box_(Size::new(80., 20. + index as f32 * 10.), Color::WHITE)
                .with_key((700 + index) as u64)
        })
        .prototype_item(Widget::box_(Size::new(80., 30.), prototype_ink).with_key(800_u64))
        .into(),
        200.,
        300.,
    );
    for index in 0..3 {
        let kid = tree
            .element_with_key(&Key::Value(700 + index))
            .expect("list row");
        let rect = tree.element_bounds(kid).expect("bounds");
        assert_eq!(rect.origin, Offset::new(0., index as f32 * 30.));
        assert_eq!(rect.size, Size::new(200., 30.));
        let hit = tree
            .hit_test(Offset::new(40., rect.origin.y + 15.))
            .unwrap();
        assert_eq!(tree.element_for_render(hit), Some(kid));
    }
    assert!(
        tree.element_with_key(&Key::Value(800)).is_some(),
        "prototype is measured"
    );
    let display = tree.paint();
    assert!(
        !display
            .expanded()
            .commands()
            .iter()
            .any(|cmd| matches!(cmd, PaintCommand::Rect { color, .. } if *color == prototype_ink))
    );
}

#[test]
fn list_view_prototype_item_only_builds_the_new_cache_window_on_a_large_jump() {
    use incular_core::Rect;
    use std::{cell::RefCell, rc::Rc};

    let built = Rc::new(RefCell::new(Vec::new()));
    let record = built.clone();
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        ListView::builder(30, move |index| {
            record.borrow_mut().push(index);
            Widget::box_(Size::new(100., 20.), Color::WHITE).with_key(index as u64)
        })
        .prototype_item(Widget::box_(Size::new(800., 300.), Color::BLACK))
        .controller(controller.clone())
        .into(),
        800.,
        600.,
    );
    tree.update_compositor(Instant::now()).unwrap();
    assert_eq!(*built.borrow(), [0, 1, 2]);
    assert_eq!(controller.max_offset(), 8400.);

    let viewport = Rect::from_origin_size(Offset::ZERO, Size::new(800., 600.));
    let visible = |tree: &WidgetTree| {
        (0..30)
            .filter(|&index| {
                tree.element_with_key(&Key::Value(index))
                    .and_then(|row| tree.element_bounds(row))
                    .is_some_and(|rect| rect.intersects(viewport))
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(visible(&tree), [0, 1]);
    built.borrow_mut().clear();
    assert!(controller.jump_to(8400.));
    tree.layout(Constraints::tight(viewport.size)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    assert_eq!(controller.offset(), 8400.);
    assert_eq!(*built.borrow(), [27, 28, 29]);
    assert_eq!(visible(&tree), [28, 29]);
}

#[test]
fn list_view_item_extent_builder_makes_metrics_exact() {
    // Alternating 30/50 extents total 4000 over 100 items. The builder
    // seeds the retained extent index, so the scroll range is exact (4000
    // minus the 100px viewport); default estimates overshoot it.
    let exact_controller = ScrollController::new();
    let mut exact = WidgetTree::new();
    mount_tight(
        &mut exact,
        ListView::builder(100, |i| {
            Widget::box_(
                Size::new(80., if i % 2 == 0 { 30. } else { 50. }),
                Color::WHITE,
            )
        })
        .item_extent_builder(|i| if i % 2 == 0 { 30. } else { 50. })
        .controller(exact_controller.clone())
        .into(),
        100.,
        100.,
    );
    assert_eq!(exact_controller.max_offset(), 3900.);
    let mut estimated = WidgetTree::new();
    let estimated_controller = ScrollController::new();
    mount_tight(
        &mut estimated,
        ListView::builder(100, |i| {
            Widget::box_(
                Size::new(80., if i % 2 == 0 { 30. } else { 50. }),
                Color::WHITE,
            )
        })
        .controller(estimated_controller.clone())
        .into(),
        100.,
        100.,
    );
    assert_ne!(
        estimated_controller.max_offset(),
        3900.,
        "default estimates must not already be exact"
    );
}

#[test]
fn scroll_paint_hit_semantics_agree_without_repaint() {
    use incular_core::Rect;
    use incular_semantics::SemanticScrollAxis;

    static LABELS: [&str; 3] = ["alpha", "beta", "gamma"];
    let labels = &LABELS;
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        ListView::builder(3, |index| {
            Semantics::new(Widget::box_(Size::new(80., 40.), Color::WHITE))
                .role(SemanticRole::Group)
                .label(labels[index])
        })
        .controller(controller.clone())
        .into(),
        100.,
        100.,
    );
    tree.update_compositor(Instant::now())
        .expect("compositor update");
    // Scroll translation rides a paint transform, so origins accumulate it
    // like the shared `rect_origins` helper.
    let paint_before: Vec<Offset> = rect_origins(&tree.paint())
        .into_iter()
        .filter(|origin| origin.x < 80.)
        .collect();
    tree.update_semantics();
    let snapshot = |tree: &WidgetTree, offset, expected: [(f32, f32); 3]| {
        let semantics = tree.semantics();
        let metrics = semantics
            .iter()
            .find_map(|(_, node)| node.state.scroll_metrics)
            .expect("structured viewport metrics");
        assert_eq!(metrics.axis, SemanticScrollAxis::Vertical);
        assert_eq!(
            (metrics.offset, metrics.minimum, metrics.maximum),
            (offset, 0., 20.)
        );
        assert_eq!(metrics.child_count, Some(3));
        assert_eq!(metrics.first_visible_index, Some(0));
        LABELS
            .into_iter()
            .zip(expected)
            .map(|(label, (top, height))| {
                let node = semantics
                    .iter()
                    .map(|(_, node)| node)
                    .find(|node| node.label.as_deref() == Some(label))
                    .unwrap_or_else(|| panic!("missing {label}: {}", tree.semantics_debug_dump()));
                assert_eq!(
                    node.bounds,
                    Rect::from_origin_size(Offset::new(0., top), Size::new(100., height))
                );
                node.id
            })
            .collect::<Vec<_>>()
    };
    let before = snapshot(&tree, 0., [(0., 40.), (40., 40.), (80., 20.)]);
    let elements: Vec<incular_widgets::internal::ElementId> =
        tree.children(root).expect("items").to_vec();
    assert_eq!(elements.len(), 3);
    let hit = |tree: &WidgetTree, point: Offset| {
        tree.hit_test(point)
            .and_then(|render| tree.element_for_render(render))
    };
    // Before scrolling, (40, 30) lands on the first box and (40, 70) on
    // the second.
    assert_eq!(hit(&tree, Offset::new(40., 30.)), Some(elements[0]));
    assert_eq!(hit(&tree, Offset::new(40., 70.)), Some(elements[1]));

    // Scroll half an item: paint shifts by exactly the offset, hits follow
    // the same elements, and semantics keep every node.
    let diagnostics_before = tree.diagnostics();
    assert!(controller.jump_to(20.));
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    tree.update_compositor(Instant::now())
        .expect("compositor update");
    let paint_after: Vec<Offset> = rect_origins(&tree.paint())
        .into_iter()
        .filter(|origin| origin.x < 80.)
        .collect();
    assert_eq!(
        paint_after,
        paint_before
            .iter()
            .map(|origin| *origin + Offset::new(0., -20.))
            .collect::<Vec<_>>()
    );
    assert_eq!(hit(&tree, Offset::new(40., 10.)), Some(elements[0]));
    assert_eq!(hit(&tree, Offset::new(40., 50.)), Some(elements[1]));
    tree.update_semantics();
    // Geometry is clipped for the platform tree while the underlying paint
    // and hit transforms still use the un-clipped element origin.
    let after = snapshot(&tree, 20., [(0., 20.), (20., 40.), (60., 40.)]);
    assert_eq!(after, before, "scroll keeps each semantic node's identity");
    // Retained pictures replay instead of rebuilding items.
    let diagnostics_after = tree.diagnostics();
    assert!(diagnostics_after.display_lists_reused > diagnostics_before.display_lists_reused);
    assert_eq!(
        diagnostics_after.items_built,
        diagnostics_before.items_built
    );
    assert_eq!(
        diagnostics_after.items_mounted,
        diagnostics_before.items_mounted
    );
}

#[test]
fn duplicate_viewport_attachment_is_rejected() {
    // W5.1 contract: one live viewport per ordinary controller. The
    // second viewport fails at layout before overwriting anything — with
    // both viewport identities — while the first keeps its geometry and
    // stays programmatically drivable.
    let controller = ScrollController::new();
    // V1: 100px viewport over 300px content (own max 200). V2: 150px
    // viewport over 500px content (own max 350).
    let scrolled1: Widget =
        SingleChildScrollView::new(Widget::box_(Size::new(200., 300.), Color::WHITE))
            .controller(controller.clone())
            .into();
    let v1: Widget = SizedBox::from_dimensions(Some(200.), Some(100.), Some(scrolled1)).into();
    let scrolled2: Widget =
        SingleChildScrollView::new(Widget::box_(Size::new(200., 500.), Color::BLACK))
            .controller(controller.clone())
            .into();
    let v2: Widget = SizedBox::from_dimensions(Some(200.), Some(150.), Some(scrolled2)).into();
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Column::new(vec![v1, v2]).into())
        .expect("mount defers attachment");
    let error = tree
        .layout(Constraints::tight(Size::new(200., 300.)))
        .unwrap_err();
    // Both viewport identities, with the first viewport owning.
    let kids = tree.children(root).expect("viewports").to_vec();
    assert_eq!(kids.len(), 2);
    let viewport_of =
        |sized: incular_widgets::internal::ElementId| tree.children(sized).expect("viewport")[0];
    match error {
        TreeError::DuplicateScrollAttachment {
            owner_tree,
            owner,
            attempted,
        } => {
            assert_eq!(owner_tree, tree.tree_id());
            assert_eq!(owner, Some(viewport_of(kids[0])));
            assert_eq!(attempted, viewport_of(kids[1]));
        }
        other => panic!("unexpected failure: {other:?}"),
    }
    // The first viewport laid out first and keeps its geometry exactly;
    // the rejected second wrote nothing.
    assert_eq!(controller.content_extent(), 300.);
    assert_eq!(controller.viewport_extent(), 100.);
    assert_eq!(controller.max_offset(), 200.);
    // Programmatic use of the shared handle still works (clones are not
    // attachments).
    assert!(controller.jump_to(200.));
    assert_eq!(controller.offset(), 200.);
}

#[test]
fn unmount_ends_open_activity() {
    // App-driven begin, then viewport detach: End fires on unmount, and
    // the next begin starts fresh — no stuck flag swallowing Starts.
    let controller = ScrollController::new();
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert!(controller.begin_activity());
    tree.update(root, Column::new(Vec::<Widget>::new()).into())
        .expect("unmount");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    assert_eq!(
        events.borrow().as_slice(),
        &[
            incular_scroll::ScrollNotificationType::Metrics,
            incular_scroll::ScrollNotificationType::Start,
            incular_scroll::ScrollNotificationType::End,
        ]
    );
    // Fresh start afterwards: the flag did not linger.
    assert!(controller.begin_activity());
    assert!(controller.end_activity());
    assert_eq!(events.borrow().len(), 5);
}

#[test]
fn reentrant_begin_during_detach_end_survives() {
    // Release runs before callbacks: a listener observing End sees no
    // owner (`metric_owner` already cleared) and may begin a new
    // activity on the spot — the trailing cleanup cancels nothing new.
    // Exact sequence: Start, End, then the nested Start.
    let controller = ScrollController::new();
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let saw_free = std::rc::Rc::new(std::cell::Cell::new(false));
    let events_for_listener = events.clone();
    let controller_for_listener = controller.clone();
    let saw_free_for_listener = saw_free.clone();
    let _subscription = controller.add_listener(move |notification| {
        use incular_scroll::ScrollNotificationType::End;
        events_for_listener.borrow_mut().push(notification.kind);
        if notification.kind == End {
            saw_free_for_listener.set(controller_for_listener.metric_owner().is_none());
            assert!(controller_for_listener.begin_activity());
        }
        false
    });
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert!(controller.begin_activity());
    tree.update(root, Column::new(Vec::<Widget>::new()).into())
        .expect("unmount");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    use incular_scroll::ScrollNotificationType::{End, Start};
    let framed: Vec<incular_scroll::ScrollNotificationType> = events
        .borrow()
        .iter()
        .copied()
        .filter(|kind| matches!(kind, Start | End))
        .collect();
    assert_eq!(framed.as_slice(), &[Start, End, Start]);
    assert!(saw_free.get(), "ownership released before callbacks");
    assert!(
        !controller.begin_activity(),
        "new activity survives cleanup"
    );
    assert!(controller.end_activity());
}

#[test]
fn detaching_end_listener_can_reattach_and_begin_fresh() {
    // Ownership commits before End dispatches: a listener observes a
    // free controller, attaches it, and begins a fresh activity — and
    // that activity survives the rest of detach.
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let tree_id = tree.tree_id();
    let reattached = std::rc::Rc::new(std::cell::RefCell::new(None));
    let reattached_for_listener = reattached.clone();
    let controller_for_listener = controller.clone();
    let _subscription = controller.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End
            && reattached_for_listener.borrow().is_none()
        {
            let handle = controller_for_listener
                .try_attach(incular_scroll::MetricOwner::of_tree(tree_id))
                .expect("ownership released before End");
            assert!(controller_for_listener.begin_activity());
            *reattached_for_listener.borrow_mut() = Some(handle);
        }
        false
    });
    let root = mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert!(controller.begin_activity());
    tree.update(root, Column::new(Vec::<Widget>::new()).into())
        .expect("unmount");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    let handle = reattached
        .borrow_mut()
        .take()
        .expect("listener reattached during End");
    assert_eq!(controller.metric_owner(), Some(tree_id));
    assert_eq!(controller.attachment_id(), Some(handle.id()));
    assert!(
        !controller.begin_activity(),
        "listener-started activity survives detach"
    );
    // Unsubscribe before cleanup: ending the fresh activity would
    // otherwise re-fire the listener, which is exactly what the guard
    // above no longer suppresses once the slot is taken.
    drop(_subscription);
    assert!(handle.release());
    assert!(controller.end_activity());
    assert_eq!(controller.metric_owner(), None);
}

#[test]
fn unwinding_through_detach_releases_remaining_leases_silently() {
    // A listener panicking during the first viewport's End aborts the
    // update midway — yet nothing leaks and nothing double-frees.
    // Ownership already committed before the callback, so the first
    // controller is free despite the unwind; the never-reached second
    // viewport stays mounted and owned with its activity open; dropping
    // the tree then tears its lease down silently.
    let first = ScrollController::new();
    let second = ScrollController::new();
    let first_ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let second_ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counted_first = first_ends.clone();
    let counted_second = second_ends.clone();
    let _first_subscription = first.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End {
            counted_first.set(counted_first.get() + 1);
            panic!("listener unwinds through detach");
        }
        false
    });
    let _second_subscription = second.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End {
            counted_second.set(counted_second.get() + 1);
        }
        false
    });
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        Column::new(vec![
            sized_viewport(first.clone(), 200., 100., 300.),
            sized_viewport(second.clone(), 200., 100., 300.),
        ])
        .into(),
        200.,
        300.,
    );
    assert!(first.begin_activity());
    assert!(second.begin_activity());
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        tree.update(root, Column::new(Vec::<Widget>::new()).into())
            .expect("unmount");
    }));
    assert!(outcome.is_err(), "listener panic propagates");
    // The first release committed before its End dispatched: free
    // despite the unwind, with exactly one End delivered.
    assert_eq!(
        (first.metric_owner(), first.attachment_id()),
        (None, None),
        "first state after unwind"
    );
    assert_eq!(first_ends.get(), 1, "first End dispatched before unwinding");
    // The aborted update never reached the second viewport: still
    // mounted and owned, activity open, undisturbed.
    assert_eq!(second.metric_owner(), Some(tree.tree_id()));
    assert!(second.attachment_id().is_some());
    assert!(
        !second.begin_activity(),
        "unreached viewport keeps its activity"
    );
    assert_eq!(second_ends.get(), 0);
    // Tree teardown releases the remaining lease silently. Drop the
    // subscriptions first: the panicking listener has served its
    // purpose, and final cleanup must not re-fire it.
    drop(_first_subscription);
    drop(_second_subscription);
    drop(tree);
    assert_eq!(second.metric_owner(), None);
    assert_eq!(second_ends.get(), 0, "remaining lease tears down silently");
    assert!(second.begin_activity());
    assert!(second.end_activity());
    assert!(first.begin_activity());
    assert!(first.end_activity());
}

#[test]
fn authority_boundary_lifecycle_end_to_end() {
    // The complete authority boundary through public paths only:
    // headless publication succeeds while free; an ordinary viewport
    // attaches; headless and second-viewport writes are rejected without
    // mutation; replacement succeeds transactionally; a wheel attaches
    // after release and publishes through its lease; explicit detach
    // notifies while implicit teardown stays silent; the retained
    // controller remounts successfully.
    let owned = ScrollController::new();
    let next = ScrollController::new();
    let owned_ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let next_ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counted_owned = owned_ends.clone();
    let counted_next = next_ends.clone();
    let _owned_subscription = owned.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End {
            counted_owned.set(counted_owned.get() + 1);
        }
        false
    });
    let _next_subscription = next.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End {
            counted_next.set(counted_next.get() + 1);
        }
        false
    });
    let wheel = |controller: ScrollController| -> Widget {
        let view: Widget = ListWheelScrollView::new(
            controller,
            20.0,
            WheelChildDelegate::children(
                (0..8)
                    .map(|index| {
                        Widget::box_(Size::new(80., 20.), Color::WHITE).with_key(index as u64)
                    })
                    .collect(),
            ),
        )
        .into();
        SizedBox::from_dimensions(Some(200.), Some(100.), Some(view)).into()
    };
    // 1. Unattached headless publication succeeds while free.
    owned
        .update_extents_with_physics(300., 100., ScrollPhysics::clamping())
        .expect("free controller accepts headless publication");
    assert_eq!(owned.max_offset(), 200.);
    // 2. An ordinary viewport attaches.
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(owned.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    let attachment = owned.attachment_id().expect("viewport owns");
    assert_eq!(owned.metric_owner(), Some(tree.tree_id()));
    // 3a. Headless publication is rejected without mutation.
    let revision = owned.revision();
    let error = owned
        .update_extents_with_physics(900., 50., ScrollPhysics::clamping())
        .unwrap_err();
    assert_eq!(error.owner_tree(), Some(tree.tree_id()));
    assert_eq!(owned.content_extent(), 300.);
    assert_eq!(owned.viewport_extent(), 100.);
    assert_eq!(owned.max_offset(), 200.);
    assert_eq!(owned.offset(), 0.);
    assert_eq!(owned.revision(), revision);
    assert_eq!(owned.attachment_id(), Some(attachment));
    // 3b. A second viewport is rejected without mutation.
    tree.update(
        root,
        Column::new(vec![
            sized_viewport(owned.clone(), 200., 100., 300.),
            sized_viewport(owned.clone(), 200., 100., 300.),
        ])
        .into(),
    )
    .expect("update");
    let error = tree
        .layout(Constraints::tight(Size::new(200., 300.)))
        .unwrap_err();
    let kids = tree.children(root).expect("viewports").to_vec();
    let viewport_of =
        |sized: incular_widgets::internal::ElementId| tree.children(sized).expect("viewport")[0];
    match error {
        TreeError::DuplicateScrollAttachment {
            owner_tree,
            owner,
            attempted,
        } => {
            assert_eq!(owner_tree, tree.tree_id());
            assert_eq!(owner, Some(viewport_of(kids[0])));
            assert_eq!(attempted, viewport_of(kids[1]));
        }
        other => panic!("unexpected failure: {other:?}"),
    }
    assert_eq!(owned.content_extent(), 300.);
    assert_eq!(owned.max_offset(), 200.);
    assert_eq!(owned.attachment_id(), Some(attachment));
    // 4. Replacement succeeds transactionally: the new controller takes
    // over with its geometry while the old tenure ends and goes free.
    assert!(owned.begin_activity());
    tree.update(
        root,
        Column::new(vec![sized_viewport(next.clone(), 200., 100., 500.)]).into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    assert_eq!(next.content_extent(), 500.);
    assert_eq!(next.max_offset(), 400.);
    assert_eq!(next.metric_owner(), Some(tree.tree_id()));
    assert_eq!(owned.metric_owner(), None);
    assert_eq!(owned_ends.get(), 1, "old tenure ended by the transfer");
    assert_eq!(owned.content_extent(), 300.);
    assert_eq!(owned.max_offset(), 200.);
    // 5. A wheel attaches after release and publishes through its lease.
    tree.update(
        root,
        Column::new(vec![
            sized_viewport(next.clone(), 200., 100., 500.),
            wheel(owned.clone()),
        ])
        .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 250.)))
        .expect("layout");
    assert_eq!(owned.metric_owner(), Some(tree.tree_id()));
    assert_eq!(owned.max_offset(), 140.);
    let wheel_attachment = owned.attachment_id().expect("wheel owns");
    assert_ne!(wheel_attachment, attachment);
    // 6a. Explicit detach notifies: open an activity, unmount the wheel.
    assert!(owned.begin_activity());
    tree.update(
        root,
        Column::new(vec![sized_viewport(next.clone(), 200., 100., 500.)]).into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    assert_eq!(owned.metric_owner(), None);
    assert_eq!(owned_ends.get(), 2, "explicit detach ends the open tenure");
    // 6b. Implicit teardown stays silent: drop the tree holding the next
    // controller with its activity open.
    assert!(next.begin_activity());
    drop(tree);
    assert_eq!(next.metric_owner(), None);
    assert_eq!(next_ends.get(), 0, "teardown emits no End");
    assert!(next.begin_activity());
    assert!(next.end_activity());
    // 7. The retained controller remounts successfully.
    let mut fresh = WidgetTree::new();
    mount_tight(
        &mut fresh,
        sized_viewport(next.clone(), 200., 100., 500.),
        200.,
        100.,
    );
    assert_eq!(next.content_extent(), 500.);
    assert_eq!(next.max_offset(), 400.);
    assert!(next.jump_to(100.));
}

#[test]
fn no_public_route_bypasses_attachment_authority() {
    // Attach an ordinary viewport, then attempt publication through every
    // legacy/model route: both controller entries, both wheel aliases,
    // the 2D pair helper and layout, the sheet inner write, and a second
    // viewport. Every route fails without changing geometry, offset,
    // revision, ownership, or notifications; the owner then publishes
    // normally through its lease.
    let owned = ScrollController::new();
    let free = ScrollController::new();
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = owned.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(owned.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert!(owned.jump_to(30.));
    let attachment = owned.attachment_id().expect("viewport owns");
    let revision = owned.revision();
    events.borrow_mut().clear();
    let wheel_children: Vec<Widget> = (0..8)
        .map(|index| Widget::box_(Size::new(80., 20.), Color::WHITE).with_key(index as u64))
        .collect();
    // Routes 1-2: controller entries.
    assert!(owned.update_extents(900., 50.).is_err());
    assert!(
        owned
            .update_extents_with_physics(900., 50., ScrollPhysics::clamping())
            .is_err()
    );
    // Routes 3-4: wheel aliases over the owned controller.
    let mut wheel = ListWheelViewport::new(
        owned.clone(),
        20.0,
        WheelChildDelegate::children(wheel_children),
    );
    assert!(wheel.layout(Size::new(100., 100.)).is_err());
    assert!(
        wheel
            .layout_with_measure(Size::new(100., 100.), |_, constraints| constraints
                .biggest())
            .is_err()
    );
    // Route 5: 2D pair helper spanning the owned axis.
    let scrollable = TwoDimensionalScrollable::new(owned.clone(), free.clone());
    assert!(scrollable.update_extents(1., 1., 1., 1.).is_err());
    // Route 6: 2D viewport layout over the owned axis.
    let mut grid = TwoDimensionalViewport::new(
        TwoDimensionalChildDelegate::new(10, 12, Some),
        owned.clone(),
        free.clone(),
        20.,
        30.,
    );
    assert!(grid.layout(Size::new(90., 60.)).is_err());
    // Route 7: sheet inner write against an owned inner controller. The
    // sheet builds its own inner handle, so ownership here is taken
    // directly — the refused call travels the same checked path an
    // attached inner list would enforce.
    let (state, _) =
        DraggableScrollableSheet::new(|_| Widget::box_(Size::new(80., 20.), Color::WHITE)).mount();
    let inner = state.inner_controller();
    let _inner_lease = inner
        .try_attach(incular_scroll::MetricOwner::of_tree(5))
        .expect("free inner attaches");
    assert!(state.set_inner_extents(500., 100.).is_err());
    // Route 8: a second viewport.
    let mut probe = WidgetTree::new();
    probe
        .mount(sized_viewport(owned.clone(), 200., 100., 300.))
        .expect("mount defers attachment");
    assert!(
        probe
            .layout(Constraints::tight(Size::new(200., 100.)))
            .is_err()
    );
    // Nothing moved anywhere: owned record intact, free axis untouched,
    // no notification emitted by any attempt.
    assert_eq!(owned.content_extent(), 300.);
    assert_eq!(owned.viewport_extent(), 100.);
    assert_eq!(owned.max_offset(), 200.);
    assert_eq!(owned.offset(), 30.);
    assert_eq!(owned.revision(), revision);
    assert_eq!(owned.attachment_id(), Some(attachment));
    assert_eq!(owned.metric_owner(), Some(tree.tree_id()));
    assert_eq!(free.max_offset(), 0.);
    assert_eq!(free.metric_owner(), None);
    assert!(events.borrow().is_empty(), "no route notifies");
    // The owner publishes normally afterward through its lease.
    tree.update(
        root,
        Column::new(vec![sized_viewport(owned.clone(), 200., 100., 320.)]).into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    assert_eq!(owned.content_extent(), 320.);
    assert_eq!(owned.max_offset(), 220.);
    assert_eq!(owned.attachment_id(), Some(attachment));
}

#[test]
fn wheel_sample_completion_preserves_reentrant_activity() {
    // The direction precedes a wheel bracket. A successor created by that
    // listener owns its own Start and End, while the stale sample writes
    // neither pixels nor an idle event into the successor.
    use incular_scroll::ScrollNotificationType::{End, Start, UserScroll};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let controller_for_listener = controller.clone();
    let taken_handle = std::rc::Rc::new(std::cell::RefCell::new(None));
    let taken_for_listener = taken_handle.clone();
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            if notification.kind == UserScroll && taken_for_listener.borrow().is_none() {
                // Take over mid-sample; the sample's own token goes stale.
                *taken_for_listener.borrow_mut() = Some(
                    controller_for_listener
                        .start_owned_activity(incular_scroll::ActivityOrigin::Wheel),
                );
            }
            false
        }
    });
    assert!(!tree.scroll_at(Offset::new(50., 50.), Offset::new(0., 20.)));
    assert_eq!(controller.offset(), 0.);
    assert_eq!(
        events.borrow().as_slice(),
        &[UserScroll, Start],
        "sample completion stays silent after takeover"
    );
    let taken = taken_handle
        .borrow_mut()
        .take()
        .expect("listener retained its takeover");
    assert!(!controller.begin_activity(), "newer bracket still open");
    assert!(taken.finish());
    assert_eq!(events.borrow().as_slice(), &[UserScroll, Start, End]);
}

fn touch(
    tree: &mut WidgetTree,
    pointer: u64,
    point: Offset,
    phase: incular_core::PointerPhase,
    millis: u64,
) {
    use std::time::{Duration, Instant};
    // Deterministic clock: tests advance a fixed origin instead of
    // sampling the wall clock per event.
    static ORIGIN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let base = *ORIGIN.get_or_init(Instant::now);
    tree.dispatch_gesture(incular_gestures::PointerEvent {
        pointer,
        position: point,
        phase,
        time: base + Duration::from_millis(millis),
    });
}

fn fling_touch(
    tree: &mut WidgetTree,
    base: std::time::Instant,
    pointer: u64,
    point: Offset,
    phase: incular_core::PointerPhase,
    millis: u64,
) {
    // Same dispatch with a caller-owned clock, so pump times share the
    // exact origin the release velocity was measured against.
    tree.dispatch_gesture(incular_gestures::PointerEvent {
        pointer,
        position: point,
        phase,
        time: base + std::time::Duration::from_millis(millis),
    });
}

#[test]
fn touch_down_without_accepted_drag_brackets_nothing() {
    // A plain scrollable is the only member of its arena, so it wins at the
    // press (Flutter 3.41.7 gestures/arena.dart _tryToResolveArena resolves a
    // sole member by default; gestures/monodrag.dart acceptGesture calls
    // _checkDrag, which starts the drag). A tap therefore brackets Start and
    // End (widgets/scroll_position_with_single_context.dart drag, then
    // goBallistic(0) at release) without moving the offset.
    use incular_core::PointerPhase::{Down, Up};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(100.));
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    touch(&mut tree, 1, Offset::new(50., 50.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 50.), Up, 10);
    assert_eq!(
        events.borrow().as_slice(),
        &[
            incular_scroll::ScrollNotificationType::Start,
            incular_scroll::ScrollNotificationType::End
        ]
    );
    assert_eq!(controller.offset(), 100.);
}

#[test]
fn accepted_touch_drag_brackets_moves() {
    // A sole scrollable accepts at the press (Flutter 3.41.7 gestures/arena.dart
    // _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag), so the
    // bracket opens at the press, then direction precedes the first Update. A second drag
    // afterwards brackets fresh — no orphaned entries.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(100.));
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    // Caller-owned clock, shared by the drags and the pumped frames.
    let base = Instant::now();
    fling_touch(&mut tree, base, 1, Offset::new(50., 30.), Down, 0);
    fling_touch(&mut tree, base, 1, Offset::new(50., 52.), Move, 10);
    fling_touch(&mut tree, base, 1, Offset::new(50., 74.), Move, 20);
    fling_touch(&mut tree, base, 1, Offset::new(50., 96.), Move, 30);
    fling_touch(&mut tree, base, 1, Offset::new(50., 96.), Up, 40);
    // The drag started at the press, so the moves to y=52, y=74 and y=96 each scroll by 22
    // (Flutter 3.41.7 widgets/scroll_activity.dart ScrollDragController.update).
    // 100 - 3 * 22 = 34.
    assert_eq!(controller.offset(), 34.);
    // The release is fast (22px per 10ms, about 2,200 px/s), so the live bracket transfers
    // into a ballistic fling (Flutter 3.41.7 widgets/scroll_activity.dart DragScrollActivity.end
    // -> goBallistic): no End at pointer up.
    assert_eq!(
        events.borrow().as_slice(),
        &[Start, UserScroll, Update, Update, Update]
    );
    // Pump frames until the fling settles; the one End closes the bracket.
    let mut frame = 1;
    while tree.pump_scroll_flings(base + Duration::from_millis(40 + 16 * frame), false) {
        frame += 1;
        assert!(frame < 600, "fling settles");
        assert!(
            (0. ..=controller.max_offset()).contains(&controller.offset()),
            "fling stays within bounds, got {}",
            controller.offset()
        );
    }
    let settled_ms = 40 + 16 * frame;
    assert!(controller.offset() < 34., "fling moves toward the start");
    assert!((0. ..=controller.max_offset()).contains(&controller.offset()));
    {
        // The fling's frames add Updates inside the same bracket; the bracket
        // still opens once and closes exactly once, at settle.
        let kinds = events.borrow();
        assert_eq!(&kinds[..5], &[Start, UserScroll, Update, Update, Update]);
        // Flutter's `setPixels` reports a clamped excess as Overscroll after the Update.
        assert!(kinds[5..kinds.len() - 2].iter().all(|kind| matches!(
            kind,
            Update | incular_scroll::ScrollNotificationType::Overscroll
        )));
        assert_eq!(
            &kinds[kinds.len() - 2..],
            &[End, UserScroll],
            "one close then idle"
        );
        assert_eq!(kinds.iter().filter(|kind| **kind == End).count(), 1);
    }
    assert!(!tree.pump_scroll_flings(base + Duration::from_millis(settled_ms + 1_000), false));

    // A second, slow drag (22px over one second, below kMinFlingVelocity 50 px/s) brackets
    // fresh and emits End at the moment of release, with no fling. It starts at the press and
    // its one move updates between direction and idle.
    let second = settled_ms + 1_000;
    fling_touch(&mut tree, base, 2, Offset::new(50., 52.), Down, second);
    fling_touch(
        &mut tree,
        base,
        2,
        Offset::new(50., 30.),
        Move,
        second + 1_000,
    );
    fling_touch(
        &mut tree,
        base,
        2,
        Offset::new(50., 30.),
        Up,
        second + 1_010,
    );
    {
        let kinds = events.borrow();
        assert_eq!(
            &kinds[kinds.len() - 5..],
            &[Start, UserScroll, Update, End, UserScroll]
        );
        assert_eq!(kinds.iter().filter(|kind| **kind == Start).count(), 2);
        assert_eq!(kinds.iter().filter(|kind| **kind == End).count(), 2);
    }
    assert!(!tree.pump_scroll_flings(base + Duration::from_millis(second + 5_000), false));
}

#[test]
fn touch_drag_cancel_closes_bracket() {
    // Cancellation ends the open bracket exactly like release.
    use incular_core::PointerPhase::{Cancel, Down, Move};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(100.));
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification);
            false
        }
    });
    touch(&mut tree, 1, Offset::new(50., 30.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 52.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 52.), Cancel, 20);
    // A sole scrollable starts its drag at the press (Flutter 3.41.7 gestures/arena.dart
    // _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag), so the move to
    // y=52 updates and the cancel closes the bracket.
    assert_eq!(
        events.borrow().iter().map(|n| n.kind).collect::<Vec<_>>(),
        [Start, UserScroll, Update, End, UserScroll]
    );
    assert_eq!(controller.offset(), 78.);
    let events = events.borrow();
    assert_eq!(events[1].delta, -22.);
    assert_eq!(events[4].delta, 0.);
    let Some(incular_widgets::ScrollDragDetails::End {
        global_position,
        local_position,
        velocity,
        ..
    }) = events[3].drag_details
    else {
        panic!("accepted cancel is a physical drag end: {:?}", events[3]);
    };
    assert_eq!(global_position, Offset::new(50., 52.));
    assert_eq!(local_position, global_position);
    assert_eq!(velocity, Offset::ZERO);
}

#[test]
fn touch_drag_replacement_keeps_the_original_contact_on_the_mounted_position() {
    use incular_core::PointerPhase::{Cancel, Down, Move};
    use incular_scroll::ScrollNotificationType::{End, Start, UserScroll};
    let controller = ScrollController::new();
    let replacement = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(100.));
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let (replacement_events, _replacement_subscription) = listen(&replacement);
    touch(&mut tree, 1, Offset::new(50., 30.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 52.), Move, 10);
    tree.update(
        root,
        Column::new(vec![sized_viewport(replacement.clone(), 200., 100., 300.)]).into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    let old_offset = controller.offset();
    assert_eq!(old_offset, 78.);
    assert_eq!(replacement.offset(), old_offset);
    assert!(replacement.is_scrolling());
    assert!(replacement_events.borrow().is_empty());
    let new_lease = controller
        .try_attach(incular_scroll::MetricOwner::of_tree(999))
        .unwrap();
    let new_activity = controller.start_owned_activity(incular_scroll::ActivityOrigin::Wheel);
    touch(&mut tree, 1, Offset::new(50., 74.), Move, 20);
    assert_eq!(replacement.offset(), 56.);
    touch(&mut tree, 1, Offset::new(50., 74.), Cancel, 120);

    // Flutter keeps the same mounted drag position: the old observer stops
    // at its last update (plus the unrelated Start we explicitly opened),
    // and the replacement receives no new Start for the original finger.
    assert_eq!(
        events.borrow().as_slice(),
        &[
            Start,
            UserScroll,
            incular_scroll::ScrollNotificationType::Update,
            Start
        ]
    );
    assert_eq!(
        replacement_events.borrow().as_slice(),
        &[
            incular_scroll::ScrollNotificationType::Update,
            End,
            UserScroll
        ]
    );
    assert_eq!(controller.offset(), old_offset);
    assert!(new_activity.is_current());
    new_activity.finish();
    drop(new_lease);
    assert_eq!(replacement.offset(), 56.);
    assert!(!replacement.is_scrolling());
}

#[test]
fn touch_drag_unmount_ends_bracket() {
    // Unmounting mid-drag ends the open bracket; the dead stream's
    // release afterwards is silent and panic-free.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, UserScroll};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(100.));
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    touch(&mut tree, 1, Offset::new(50., 30.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 52.), Move, 10);
    tree.update(root, Column::new(Vec::<Widget>::new()).into())
        .expect("unmount");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    // The sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart
    // _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag), the move to
    // y=52 updates, and unmount ends the bracket.
    assert_eq!(
        events.borrow().as_slice(),
        &[
            Start,
            UserScroll,
            incular_scroll::ScrollNotificationType::Update,
            End,
            UserScroll
        ]
    );
    assert_eq!(controller.metric_owner(), None);
    touch(&mut tree, 1, Offset::new(50., 74.), Up, 20);
    assert_eq!(
        events.borrow().as_slice(),
        &[
            Start,
            UserScroll,
            incular_scroll::ScrollNotificationType::Update,
            End,
            UserScroll
        ],
        "dead-stream release stays silent"
    );
}

#[test]
fn touch_drag_close_aborts_silently() {
    // Dropping the tree mid-drag aborts the bracket silently; the
    // retained controller drives fresh afterward.
    use incular_core::PointerPhase::{Down, Move};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(100.));
    let ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counted = ends.clone();
    let _subscription = controller.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End {
            counted.set(counted.get() + 1);
        }
        false
    });
    touch(&mut tree, 1, Offset::new(50., 30.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 52.), Move, 10);
    drop(tree);
    assert_eq!(ends.get(), 0);
    assert_eq!(controller.metric_owner(), None);
    assert!(controller.begin_activity());
    assert!(controller.end_activity());
}

#[test]
fn touch_drag_takeover_survives_release() {
    // A newer activity started mid-drag retires the drag's token: moves
    // keep driving, release stays silent, and the newer bracket stays
    // open.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(100.));
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let controller_for_listener = controller.clone();
    let taken_handle = std::rc::Rc::new(std::cell::RefCell::new(None));
    let taken_for_listener = taken_handle.clone();
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            if notification.kind == Update && taken_for_listener.borrow().is_none() {
                *taken_for_listener.borrow_mut() = Some(
                    controller_for_listener
                        .start_owned_activity(incular_scroll::ActivityOrigin::Drag),
                );
            }
            false
        }
    });
    touch(&mut tree, 1, Offset::new(50., 30.), Down, 0);
    // The sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag),
    // so the move to y=52 is the first update; the takeover on it is followed by two more
    // driving moves.
    touch(&mut tree, 1, Offset::new(50., 52.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 74.), Move, 20);
    touch(&mut tree, 1, Offset::new(50., 96.), Move, 25);
    touch(&mut tree, 1, Offset::new(50., 96.), Up, 30);
    assert_eq!(
        events.borrow().as_slice(),
        &[Start, UserScroll, Update, Update, Update],
        "stale release adds no End"
    );
    let taken = taken_handle
        .borrow_mut()
        .take()
        .expect("listener retained its takeover");
    assert!(!controller.begin_activity(), "newer bracket still open");
    assert!(taken.finish());
    assert_eq!(
        events.borrow().as_slice(),
        &[Start, UserScroll, Update, Update, Update, End, UserScroll]
    );
}

#[test]
fn touch_fling_moves_then_settles() {
    // A fast release transfers the live bracket into a ballistic tenure
    // with no End/Start churn; pumped frames move the offset in the
    // fling direction until decay settles, closing with exactly one End.
    // All clocks are explicit, so every offset below is deterministic.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let base = Instant::now();
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 50.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Move, 20);
    // The sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag),
    // so the moves to y=50 and y=30 each scroll by 20 (offset 40); the up at y=10 without a
    // move adds nothing.
    assert_eq!(controller.offset(), 40.);
    fling_touch(&mut tree, base, 7, Offset::new(50., 10.), Up, 30);
    // Transferred, not finished: still open, nothing emitted at release.
    assert_eq!(
        events.borrow().as_slice(),
        &[Start, UserScroll, Update, Update]
    );
    assert!(!controller.begin_activity());
    // First pumped frame moves deterministically: 2,000 px/s decaying
    // over 16 ms advances from 40. Flutter 3.41.7 widgets/scroll_physics.dart
    // ClampingScrollPhysics.createBallisticSimulation returns ClampingScrollSimulation
    // (widgets/scroll_simulation.dart, friction 0.015): at 2,000 px/s its first 16 ms travel
    // 31.55 px, so 40 + 31.55 = 71.55.
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(30), false));
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(46), false));
    let after_first = controller.offset();
    assert!(
        (after_first - 71.55).abs() < 0.5,
        "deterministic first step, got {after_first}"
    );
    // Keep pumping: strictly increasing until the clamp, then idle with
    // exactly one End closing the transferred bracket.
    let mut frames = 1;
    while tree.pump_scroll_flings(base + Duration::from_millis(46 + 16 * frames), false) {
        frames += 1;
        assert!(frames < 600, "fling settles");
        assert!(
            controller.offset() <= controller.max_offset(),
            "never past the edge"
        );
    }
    assert_eq!(controller.offset(), 200.);
    let kinds = events.borrow();
    assert_eq!(&kinds[..5], &[Start, UserScroll, Update, Update, Update]);
    assert_eq!(
        &kinds[kinds.len() - 2..],
        &[End, UserScroll],
        "one close then idle"
    );
    assert_eq!(kinds.iter().filter(|kind| **kind == Start).count(), 1);
    assert_eq!(kinds.iter().filter(|kind| **kind == End).count(), 1);
    drop(kinds);
    assert!(!tree.pump_scroll_flings(base + Duration::from_millis(10_000), false));
}

#[test]
fn slow_release_settles_without_fling() {
    // Below the fling threshold the release finishes normally: End at
    // release, no driver retained, later pumps idle and motionless.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    use std::time::Instant;
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let base = Instant::now();
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 50.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Move, 1_010);
    // 20 px over 1,000 ms: far below threshold.
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Up, 2_010);
    // The sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag);
    // the moves to y=50 and y=30 each update by 20 (offset 40).
    assert_eq!(
        events.borrow().as_slice(),
        &[Start, UserScroll, Update, Update, End, UserScroll]
    );
    assert!(!tree.pump_scroll_flings(base + std::time::Duration::from_millis(2_010), false));
    assert_eq!(controller.offset(), 40.);
}

#[test]
fn fling_interrupted_by_new_drag_continues() {
    // A new drag taking over mid-fling keeps motion continuous under the
    // new bracket: the stale driver drops silently at the next pump, and
    // release closes only the new tenure.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let base = Instant::now();
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 50.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Move, 20);
    fling_touch(&mut tree, base, 7, Offset::new(50., 10.), Up, 30);
    // Flutter 3.41.7 scheduler/ticker.dart Ticker._tick: the first frame after release only arms
    // the clock, so the 16 ms step is the next pump.
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(30), false));
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(46), false));
    let flung = controller.offset();
    // The release starts at offset 40 (both moves scroll: the sole scrollable starts at the
    // press, Flutter 3.41.7 gestures/arena.dart _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag),
    // so the first fling step moves past 40.
    assert!(flung > 40.);
    // A fresh pointer grabs mid-fling and keeps driving upward.
    fling_touch(&mut tree, base, 8, Offset::new(50., 70.), Down, 50);
    // Flutter 3.41.7 widgets/scrollable.dart _handleDragDown -> position.hold stops the fling
    // at pointer down: the old bracket closes with End at 50 ms, and no frames remain at 70 ms.
    // The new pointer is again a sole member and starts a fresh drag at the press; the move to
    // y=50 updates.
    fling_touch(&mut tree, base, 8, Offset::new(50., 50.), Move, 60);
    assert!(!tree.pump_scroll_flings(base + Duration::from_millis(70), false));
    // The first scrolling move comes after a pause: the velocity tracker drops samples
    // more than 100ms old, so the release has no fling and closes at pointer up.
    fling_touch(&mut tree, base, 8, Offset::new(50., 30.), Move, 200);
    assert!(
        controller.offset() > flung,
        "motion continues under takeover"
    );
    fling_touch(&mut tree, base, 8, Offset::new(50., 30.), Up, 210);
    // Two brackets: the held fling (Start, two drag Updates, one fling Update, End at the hold)
    // and the new drag (Start at the press, Updates at 60 and 200 ms, End at release).
    assert_eq!(
        events.borrow().as_slice(),
        &[
            Start, UserScroll, Update, Update, Update, End, UserScroll, Start, UserScroll, Update,
            Update, End, UserScroll
        ]
    );
    assert_eq!(
        events
            .borrow()
            .iter()
            .filter(|kind| **kind == Start)
            .count(),
        2
    );
    assert_eq!(
        events.borrow().iter().filter(|kind| **kind == End).count(),
        2
    );
}

#[test]
fn fling_into_bounds_clamps_and_settles() {
    // A fling aimed past the edge never overshoots: the bound holds,
    // and one End closes.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::End;
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(190.));
    let ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counted = ends.clone();
    let _subscription = controller.add_listener(move |notification| {
        if notification.kind == End {
            counted.set(counted.get() + 1);
        }
        false
    });
    let base = Instant::now();
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 50.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Move, 20);
    fling_touch(&mut tree, base, 7, Offset::new(50., 10.), Up, 30);
    let mut frames = 0;
    while tree.pump_scroll_flings(base + Duration::from_millis(30 + 16 * frames), false) {
        frames += 1;
        assert!(frames < 600, "clamped fling settles");
        assert_eq!(controller.offset(), 200.);
    }
    assert_eq!(ends.get(), 1);
}

#[test]
fn outward_fling_at_hard_boundary_stops_promptly() {
    // Pinned at the edge with the release aimed further outward, no
    // movement is possible: the first pump closes the tenure instead
    // of scheduling useless frames until the velocity decays. One
    // Start, one End, zero travel.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, UserScroll};
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(200.));
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let directions = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        let directions = directions.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            if notification.kind == UserScroll {
                let sign = if notification.delta == 0. {
                    0
                } else if notification.delta > 0. {
                    1
                } else {
                    -1
                };
                directions.borrow_mut().push(sign);
            }
            false
        }
    });
    let base = Instant::now();
    // Upward finger motion at the maximum offset: clamped in place, but
    // the release still carries outward (positive) velocity.
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 48.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 40.), Up, 20);
    assert_eq!(controller.offset(), 200.);
    assert!(
        !tree.pump_scroll_flings(base + Duration::from_millis(36), false),
        "no movement possible, no further frames"
    );
    assert_eq!(controller.offset(), 200.);
    // As the sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart
    // _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag),
    // the clamped outward move reports Overscroll (widgets/scroll_position.dart setPixels).
    assert_eq!(
        events.borrow().as_slice(),
        &[
            Start,
            UserScroll,
            incular_scroll::ScrollNotificationType::Overscroll,
            End,
            UserScroll
        ]
    );
    assert_eq!(directions.borrow().as_slice(), &[1, 0]);
}

#[test]
fn fling_arriving_at_upper_boundary_finishes_on_that_step() {
    // A fling step that carries the offset onto the boundary — with
    // movement — finishes the tenure on that same step: the final
    // position and its Update are preserved, exactly one End fires,
    // and no extra frame is demanded.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Overscroll, Start, Update, UserScroll};
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(150.));
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let directions = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        let directions = directions.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            if notification.kind == UserScroll {
                let sign = if notification.delta == 0. {
                    0
                } else if notification.delta > 0. {
                    1
                } else {
                    -1
                };
                directions.borrow_mut().push(sign);
            }
            false
        }
    });
    let base = Instant::now();
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 50.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Move, 20);
    // As the sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart
    // _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag),
    // both moves scroll: 150 + 20 + 20 = 190.
    assert_eq!(controller.offset(), 190.);
    fling_touch(&mut tree, base, 7, Offset::new(50., 10.), Up, 30);
    // Flutter 3.41.7 scheduler/ticker.dart Ticker._tick: the first frame after release only arms
    // the clock, so the 16 ms step is the next pump.
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(30), false));
    // The first 16 ms step travels ~31.55 px (ClampingScrollSimulation): 190 + 31.55 clamps onto 200 with movement, so this same pump must both arrive and finish.
    assert!(
        !tree.pump_scroll_flings(base + Duration::from_millis(46), false),
        "arrival step demands no further frame"
    );
    assert_eq!(controller.offset(), 200.);
    assert_eq!(
        events.borrow().as_slice(),
        &[
            Start, UserScroll, Update, Update, Update, Overscroll, End, UserScroll
        ],
        "final movement and its Update are preserved; the clamped excess reports Overscroll"
    );
    assert_eq!(directions.borrow().as_slice(), &[1, 0]);
}

#[test]
fn fling_arriving_at_lower_boundary_finishes_on_that_step() {
    // Mirror image toward zero: the arrival step moves 10 -> 0,
    // keeps its Update, closes with one End, demands nothing more.
    // As the sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart
    // _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag),
    // both moves scroll: 50 - 20 - 20 = 10.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Overscroll, Start, Update, UserScroll};
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(50.));
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let directions = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        let directions = directions.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            if notification.kind == UserScroll {
                let sign = if notification.delta == 0. {
                    0
                } else if notification.delta > 0. {
                    1
                } else {
                    -1
                };
                directions.borrow_mut().push(sign);
            }
            false
        }
    });
    let base = Instant::now();
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 50.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Move, 20);
    assert_eq!(controller.offset(), 10.);
    fling_touch(&mut tree, base, 7, Offset::new(50., 90.), Up, 30);
    // Flutter 3.41.7 scheduler/ticker.dart Ticker._tick (`_startTime ??= timeStamp`): the first
    // frame after release only arms the clock (elapsed 0), so the 16 ms step is the next pump.
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(30), false));
    // ClampingScrollSimulation from 10 at -2,000 px/s: the first step travels -31.55 and
    // clamps onto 0 with movement.
    assert!(
        !tree.pump_scroll_flings(base + Duration::from_millis(46), false),
        "arrival step demands no further frame"
    );
    assert_eq!(controller.offset(), 0.);
    assert_eq!(
        events.borrow().as_slice(),
        &[
            Start, UserScroll, Update, Update, Update, Overscroll, End, UserScroll
        ],
        "final movement and its Update are preserved; the clamped excess reports Overscroll"
    );
    assert_eq!(directions.borrow().as_slice(), &[-1, 0]);
}

#[test]
fn fling_interrupted_by_jump_between_ticks() {
    // A programmatic jump between frames takes visual control: the
    // next pump sees the offset/revision mismatch, closes the tenure
    // it still owns with End, and never writes over the jump.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, UserScroll};
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let base = Instant::now();
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 50.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Move, 20);
    fling_touch(&mut tree, base, 7, Offset::new(50., 10.), Up, 30);
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(46), false));
    assert!(controller.jump_to(150.));
    assert!(
        !tree.pump_scroll_flings(base + Duration::from_millis(62), false),
        "interrupted tenure retains nothing"
    );
    assert_eq!(controller.offset(), 150.);
    let kinds = events.borrow();
    assert_eq!(kinds.iter().filter(|kind| **kind == Start).count(), 1);
    assert_eq!(kinds.iter().filter(|kind| **kind == End).count(), 1);
    assert!(kinds.ends_with(&[End, UserScroll]));
}

#[test]
fn fling_interrupted_by_bounds_change_between_ticks() {
    // Shrinking the content between frames clamps the offset through
    // layout republication: the mismatch closes the tenure, and the
    // clamped position is preserved, never overwritten.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start};
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let base = Instant::now();
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 50.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Move, 20);
    fling_touch(&mut tree, base, 7, Offset::new(50., 10.), Up, 30);
    // Flutter 3.41.7 scheduler/ticker.dart Ticker._tick: the first frame after release only arms
    // the clock; the 16 ms step (ClampingScrollSimulation x(16 ms) = 51.55 from 20) is the next.
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(30), false));
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(46), false));
    let flung = controller.offset();
    assert!(flung > 40.);
    tree.update(
        root,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 120.)]).into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    assert_eq!(controller.offset(), 20., "layout clamps to the new range");
    assert!(
        !tree.pump_scroll_flings(base + Duration::from_millis(62), false),
        "interrupted tenure retains nothing"
    );
    assert_eq!(controller.offset(), 20.);
    let kinds = events.borrow();
    assert_eq!(kinds.iter().filter(|kind| **kind == Start).count(), 1);
    assert_eq!(kinds.iter().filter(|kind| **kind == End).count(), 1);
}

#[test]
fn released_fling_continues_on_the_mounted_position_after_controller_replacement() {
    // Flutter's compatible controller swap changes the observing handle,
    // not its mounted ballistic position or notification bracket.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start};
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let replacement = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let (replacement_events, _replacement_subscription) = listen(&replacement);
    let base = Instant::now();
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 50.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Move, 20);
    fling_touch(&mut tree, base, 7, Offset::new(50., 10.), Up, 30);
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(46), false));
    let swapped_at = controller.offset();
    tree.update(
        root,
        Column::new(vec![sized_viewport(replacement.clone(), 200., 100., 300.)]).into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    assert_eq!(replacement.offset(), swapped_at);
    assert!(replacement.is_scrolling());
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(62), false));
    assert!(replacement.offset() > swapped_at);
    assert_eq!(controller.offset(), swapped_at);
    for millis in [250, 500, 1000, 5000] {
        tree.pump_scroll_flings(base + Duration::from_millis(millis), false);
    }
    assert!(!replacement.is_scrolling());
    assert_eq!(
        events.borrow().iter().filter(|kind| **kind == End).count(),
        0
    );
    let replacement_events = replacement_events.borrow();
    assert_eq!(
        replacement_events
            .iter()
            .filter(|kind| **kind == Start)
            .count(),
        0
    );
    assert_eq!(
        replacement_events
            .iter()
            .filter(|kind| **kind == End)
            .count(),
        1
    );
    assert_eq!(controller.offset(), swapped_at);
    assert_eq!(replacement.offset(), 200.);
}

#[test]
fn fling_takeover_between_ticks_drops_silently() {
    // A directly started activity between frames takes ownership: the
    // next pump finds a stale token, drops without a sound, and the
    // newer bracket stays open until its own owner closes it.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::{
        ActivityOrigin,
        ScrollNotificationType::{End, Start, Update, UserScroll},
    };
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let base = Instant::now();
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 50.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Move, 20);
    fling_touch(&mut tree, base, 7, Offset::new(50., 10.), Up, 30);
    // Flutter 3.41.7 scheduler/ticker.dart Ticker._tick: the first frame after release only arms
    // the clock, so the 16 ms step is the next pump.
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(30), false));
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(46), false));
    let taken = controller.start_owned_activity(ActivityOrigin::Drag);
    assert!(
        !tree.pump_scroll_flings(base + Duration::from_millis(62), false),
        "stale driver retains nothing"
    );
    // As the sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart
    // _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag),
    // the bracket holds Start, the moves to y=50 and y=30 (two Updates), and the fling tick at
    // 46 ms.
    assert_eq!(
        events.borrow().as_slice(),
        &[Start, UserScroll, Update, Update, Update],
        "no End from the stale driver"
    );
    assert!(!controller.begin_activity(), "newer bracket still open");
    assert!(taken.finish());
    assert_eq!(
        events.borrow().as_slice(),
        &[Start, UserScroll, Update, Update, Update, End, UserScroll]
    );
}

#[test]
fn fling_interrupted_by_jump_there_and_back_again() {
    // Offset-equality alone is not continuity: jumping away and back
    // between frames restores the offset but not the revision, so the
    // tenure still closes instead of resuming from a position the
    // application visibly owned in between.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start};
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let base = Instant::now();
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 50.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Move, 20);
    fling_touch(&mut tree, base, 7, Offset::new(50., 10.), Up, 30);
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(46), false));
    let flung = controller.offset();
    assert!(controller.jump_to(150.));
    assert!(controller.jump_to(flung));
    assert_eq!(controller.offset(), flung);
    assert!(
        !tree.pump_scroll_flings(base + Duration::from_millis(62), false),
        "revision mismatch interrupts despite equal offsets"
    );
    assert_eq!(controller.offset(), flung);
    let kinds = events.borrow();
    assert_eq!(kinds.iter().filter(|kind| **kind == Start).count(), 1);
    assert_eq!(kinds.iter().filter(|kind| **kind == End).count(), 1);
}

#[test]
fn fling_survives_same_value_jump_between_ticks() {
    // A same-value jump is a no-op command: no write, no revision
    // bump, no notification — so the tenure continues undisturbed.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::End;
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let base = Instant::now();
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 50.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Move, 20);
    fling_touch(&mut tree, base, 7, Offset::new(50., 10.), Up, 30);
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(46), false));
    let flung = controller.offset();
    assert!(
        !controller.jump_to(controller.offset()),
        "same-value jump changes nothing"
    );
    assert!(
        tree.pump_scroll_flings(base + Duration::from_millis(62), false),
        "tenure continues"
    );
    assert!(
        controller.offset() > flung,
        "motion resumes after the no-op"
    );
    assert_eq!(
        events.borrow().iter().filter(|kind| **kind == End).count(),
        0
    );
}

fn sized_reversed_viewport(
    controller: ScrollController,
    width: f32,
    height: f32,
    content_height: f32,
) -> Widget {
    let scrolled: Widget =
        SingleChildScrollView::new(Widget::box_(Size::new(width, content_height), Color::WHITE))
            .controller(controller)
            .reverse(true)
            .into();
    SizedBox::from_dimensions(Some(width), Some(height), Some(scrolled)).into()
}

fn sized_horizontal_reversed_viewport(
    controller: ScrollController,
    width: f32,
    height: f32,
    content_width: f32,
) -> Widget {
    let scrolled: Widget =
        SingleChildScrollView::new(Widget::box_(Size::new(content_width, height), Color::WHITE))
            .controller(controller)
            .scroll_direction(Axis::Horizontal)
            .reverse(true)
            .into();
    SizedBox::from_dimensions(Some(width), Some(height), Some(scrolled)).into()
}

#[test]
fn reversed_vertical_touch_drag_moves_offset_with_finger() {
    // Independent derivation (not wheel-sign handling): the viewport
    // paints content at translation T = offset - max (physical origin
    // at the trailing edge), so content follows the finger exactly
    // when the logical offset moves WITH the finger. As
    // the sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart
    // _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag),
    // the moves to 52, 74 and 96 (+22 each) move it: 100 -> 166.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_reversed_viewport(
            controller.clone(),
            200.,
            100.,
            300.,
        )])
        .into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(100.));
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification);
            false
        }
    });
    touch(&mut tree, 1, Offset::new(50., 30.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 52.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 74.), Move, 20);
    touch(&mut tree, 1, Offset::new(50., 96.), Move, 30);
    touch(&mut tree, 1, Offset::new(50., 96.), Move, 1_000);
    touch(&mut tree, 1, Offset::new(50., 96.), Up, 2_000);
    let events = events.borrow();
    assert_eq!(
        events.iter().map(|n| n.kind).collect::<Vec<_>>(),
        [Start, UserScroll, Update, Update, Update, End, UserScroll]
    );
    assert_eq!(events[1].delta, 22.);
    assert_eq!(events.last().unwrap().delta, 0.);
    assert_eq!(
        events
            .iter()
            .filter(|n| n.kind == Update)
            .map(|n| n.metrics.pixels)
            .collect::<Vec<_>>(),
        [122.0, 144.0, 166.0],
    );
}

#[test]
fn reversed_horizontal_touch_drag_moves_offset_with_finger() {
    // Same derivation on the horizontal axis. As
    // the sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart
    // _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag),
    // the moves to x=48 and x=26 (finger left 22 each) move the offset with it: 100 -> 56.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_horizontal_reversed_viewport(
            controller.clone(),
            100.,
            40.,
            300.,
        )])
        .into(),
        100.,
        40.,
    );
    assert!(controller.jump_to(100.));
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification);
            false
        }
    });
    touch(&mut tree, 1, Offset::new(70., 20.), Down, 0);
    touch(&mut tree, 1, Offset::new(48., 20.), Move, 10);
    touch(&mut tree, 1, Offset::new(26., 20.), Move, 20);
    touch(&mut tree, 1, Offset::new(26., 20.), Move, 1_000);
    touch(&mut tree, 1, Offset::new(26., 20.), Up, 2_000);
    let events = events.borrow();
    assert_eq!(
        events.iter().map(|n| n.kind).collect::<Vec<_>>(),
        [Start, UserScroll, Update, Update, End, UserScroll]
    );
    assert_eq!(events[1].delta, -22.);
    assert_eq!(events.last().unwrap().delta, 0.);
    assert_eq!(
        events
            .iter()
            .filter(|n| n.kind == Update)
            .map(|n| n.metrics.pixels)
            .collect::<Vec<_>>(),
        [78.0, 56.0],
    );
}

#[test]
fn tap_child_taps_and_still_scrolls() {
    // An application tap recognizer on scrolled content must not
    // disable scrolling for the whole stream: a press-release taps
    // with no bracket, while a drag past slop scrolls without tapping.
    // Both share one arena stream; acceptance decides, not presence.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    let controller = ScrollController::new();
    let taps = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let content: Widget = GestureDetector::new(Widget::box_(Size::new(200., 300.), Color::WHITE))
        .on_tap({
            let taps = taps.clone();
            move || taps.set(taps.get() + 1)
        })
        .into();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![{
            let scrolled: Widget = SingleChildScrollView::new(content)
                .controller(controller.clone())
                .into();
            let sized: Widget =
                SizedBox::from_dimensions(Some(200.), Some(100.), Some(scrolled)).into();
            sized
        }])
        .into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(100.));
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    // Press-release: tap fires, scrolling brackets nothing.
    touch(&mut tree, 1, Offset::new(50., 30.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 30.), Up, 10);
    assert_eq!(taps.get(), 1);
    assert!(events.borrow().is_empty());
    assert_eq!(controller.offset(), 100.);
    // Drag past slop on the same child: scrolls, never taps. Flutter 3.41.7
    // gestures/monodrag.dart _checkDrag: the move to y=52 accepts (22 > touch hitSlop 18) with
    // Start and no update; only the move to y=74 updates (finger down 22, offset 100 - 22 = 78).
    touch(&mut tree, 2, Offset::new(50., 30.), Down, 20);
    touch(&mut tree, 2, Offset::new(50., 52.), Move, 30);
    touch(&mut tree, 2, Offset::new(50., 74.), Move, 40);
    touch(&mut tree, 2, Offset::new(50., 74.), Up, 2_000);
    assert_eq!(taps.get(), 1, "drag is not a tap");
    assert_eq!(controller.offset(), 78.);
    assert_eq!(
        events.borrow().as_slice(),
        &[Start, UserScroll, Update, End, UserScroll]
    );
}

#[test]
fn competing_drag_child_arbitrates_by_axis() {
    // A child handling horizontal drags coexists with a vertical
    // scrollable in one stream: horizontal motion drives the child
    // while the viewport stays put; vertical motion scrolls while the
    // child stays silent. Cross-axis movement never accepts through
    // the scroll member, so the arena decides per axis.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    let controller = ScrollController::new();
    let child_deltas = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let content: Widget = GestureDetector::new(Widget::box_(Size::new(200., 300.), Color::WHITE))
        .on_horizontal_drag_update({
            let child_deltas = child_deltas.clone();
            move |details: incular_widgets::DragUpdateDetails| {
                child_deltas.borrow_mut().push(details.delta)
            }
        })
        .into();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![{
            let scrolled: Widget = SingleChildScrollView::new(content)
                .controller(controller.clone())
                .into();
            let sized: Widget =
                SizedBox::from_dimensions(Some(200.), Some(100.), Some(scrolled)).into();
            sized
        }])
        .into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(100.));
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    // Horizontal: the child wins, the viewport never brackets.
    touch(&mut tree, 1, Offset::new(50., 30.), Down, 0);
    touch(&mut tree, 1, Offset::new(72., 30.), Move, 10);
    touch(&mut tree, 1, Offset::new(94., 30.), Move, 20);
    touch(&mut tree, 1, Offset::new(94., 30.), Up, 30);
    assert_eq!(controller.offset(), 100.);
    assert!(events.borrow().is_empty());
    // Flutter 3.41.7 gestures/monodrag.dart: the child's accepting move (x=72) starts the drag
    // with no update, so only the move to x=94 reaches the child: one delta of 22.
    assert_eq!(child_deltas.borrow().len(), 1);
    // Vertical: the viewport wins, the child never fires. The scrolling move comes after a
    // pause so the release has no fling (the velocity tracker drops samples over 40ms apart,
    // so the lone newest sample yields no velocity) and closes at pointer up.
    touch(&mut tree, 2, Offset::new(50., 30.), Down, 40);
    touch(&mut tree, 2, Offset::new(50., 52.), Move, 50);
    touch(&mut tree, 2, Offset::new(50., 74.), Move, 2_000);
    touch(&mut tree, 2, Offset::new(50., 74.), Up, 2_000);
    // The accepting move starts the drag with no update; the move to y=74 scrolls by 22.
    assert_eq!(controller.offset(), 78.);
    assert_eq!(child_deltas.borrow().len(), 1, "child stays silent");
    assert_eq!(
        events.borrow().as_slice(),
        &[Start, UserScroll, Update, End, UserScroll]
    );
}

#[test]
fn same_axis_competing_drag_goes_to_the_child() {
    // Both members accept the same vertical motion: the innermost
    // application recognizer registered first, so it wins the tie and
    // the scroll member loses silently — no bracket, no offset change.
    use incular_core::PointerPhase::{Down, Move, Up};
    let controller = ScrollController::new();
    let child_deltas = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let content: Widget = GestureDetector::new(Widget::box_(Size::new(200., 300.), Color::WHITE))
        .on_vertical_drag_update({
            let child_deltas = child_deltas.clone();
            move |_: incular_widgets::DragUpdateDetails| child_deltas.set(child_deltas.get() + 1)
        })
        .into();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![{
            let scrolled: Widget = SingleChildScrollView::new(content)
                .controller(controller.clone())
                .into();
            let sized: Widget =
                SizedBox::from_dimensions(Some(200.), Some(100.), Some(scrolled)).into();
            sized
        }])
        .into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(100.));
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    touch(&mut tree, 1, Offset::new(50., 30.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 52.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 74.), Move, 20);
    touch(&mut tree, 1, Offset::new(50., 74.), Up, 30);
    // Flutter 3.41.7 gestures/monodrag.dart _checkDrag: the child accepts on the move to y=52
    // (22 > touch hitSlop 18) with start and no update, so only the move to y=74 is an update.
    assert_eq!(
        child_deltas.get(),
        1,
        "child drives the move after its acceptance"
    );
    assert_eq!(controller.offset(), 100., "scroll loses the tie");
    assert!(events.borrow().is_empty());
}

#[test]
fn cross_axis_movement_brackets_nothing() {
    // Horizontal motion over a plain vertical viewport never scrolls:
    // the bracket opens at the press and closes at release, with no update.
    use incular_core::PointerPhase::{Down, Move, Up};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(100.));
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    touch(&mut tree, 1, Offset::new(50., 30.), Down, 0);
    touch(&mut tree, 1, Offset::new(72., 30.), Move, 10);
    touch(&mut tree, 1, Offset::new(94., 30.), Move, 20);
    touch(&mut tree, 1, Offset::new(94., 30.), Up, 30);
    assert_eq!(controller.offset(), 100.);
    // The sole vertical recognizer still wins at the press (Flutter 3.41.7
    // gestures/arena.dart _tryToResolveArena; gestures/monodrag.dart acceptGesture ->
    // _checkDrag), so the bracket opens and closes; horizontal moves have a zero primary
    // delta and never update (widgets/scroll_activity.dart ScrollDragController.update).
    assert_eq!(
        events.borrow().as_slice(),
        &[
            incular_scroll::ScrollNotificationType::Start,
            incular_scroll::ScrollNotificationType::End
        ]
    );
}

/// Outer vertical scrollable (200x100 viewport, 190 px of content)
/// containing an inner vertical scrollable (200x150 viewport, 300 px
/// of content): inner range 150, outer range 90. Both non-reverse.
fn nested_basic_viewports(outer: ScrollController, inner: ScrollController) -> Widget {
    let inner_scroll: Widget =
        SingleChildScrollView::new(Widget::box_(Size::new(200., 300.), Color::WHITE))
            .controller(inner)
            .into();
    let inner_sized: Widget =
        SizedBox::from_dimensions(Some(200.), Some(150.), Some(inner_scroll)).into();
    let outer_content = Column::new(vec![
        Widget::box_(Size::new(200., 40.), Color::WHITE),
        inner_sized,
    ]);
    let outer_scroll: Widget = SingleChildScrollView::new(outer_content)
        .controller(outer)
        .into();
    Column::new(vec![{
        let sized: Widget =
            SizedBox::from_dimensions(Some(200.), Some(100.), Some(outer_scroll)).into();
        sized
    }])
    .into()
}

fn listen(
    controller: &ScrollController,
) -> (
    std::rc::Rc<std::cell::RefCell<Vec<incular_scroll::ScrollNotificationType>>>,
    incular_scroll::ScrollNotificationSubscription,
) {
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            // These tests check the drag brackets; boundary Overscroll
            // notifications are asserted separately.
            if notification.kind != incular_scroll::ScrollNotificationType::Overscroll {
                events.borrow_mut().push(notification.kind);
            }
            false
        }
    });
    (events, subscription)
}

#[test]
fn nested_drag_inner_consumes_all() {
    // Small drag, room everywhere: the inner viewport consumes the
    // whole increment, the remainder is zero, and the outer viewport
    // never opens an activity — no Start, no events, offset untouched.
    // Flutter 3.41.7 gestures/monodrag.dart: the accepting move (y=48) starts the drag with no
    // update, so the move to y=26 is the first update; the release comes after a pause so no
    // fling is sampled.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    let outer = ScrollController::new();
    let inner = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        nested_basic_viewports(outer.clone(), inner.clone()),
        200.,
        100.,
    );
    let (inner_events, _inner_guard) = listen(&inner);
    let (outer_events, _outer_guard) = listen(&outer);
    touch(&mut tree, 1, Offset::new(50., 70.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 48.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 26.), Move, 2_000);
    touch(&mut tree, 1, Offset::new(50., 26.), Up, 2_000);
    assert_eq!(inner.offset(), 22.);
    assert_eq!(outer.offset(), 0.);
    assert_eq!(
        inner_events.borrow().as_slice(),
        &[Start, UserScroll, Update, End, UserScroll]
    );
    assert!(outer_events.borrow().is_empty());
}

#[test]
fn nested_drag_partial_then_boundary_spills_outward() {
    // Inner has 10 px of room. Flutter 3.41.7 gestures/monodrag.dart _checkDrag: the move to
    // y=48 accepts both nested drags (22 > touch hitSlop 18) with Start and no update, so the
    // extra trailing move to y=4 restores two updates. The first update (y=26) consumes 10 inside
    // and spills 12 outside; the second (y=4) spills all 22. Input (-44) equals consumed (-10,
    // -34) plus remainder (0): every pixel is accounted, each viewport under its own activity.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    let outer = ScrollController::new();
    let inner = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        nested_basic_viewports(outer.clone(), inner.clone()),
        200.,
        100.,
    );
    assert!(inner.jump_to(140.));
    let (inner_events, _inner_guard) = listen(&inner);
    let (outer_events, _outer_guard) = listen(&outer);
    touch(&mut tree, 1, Offset::new(50., 70.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 48.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 26.), Move, 20);
    touch(&mut tree, 1, Offset::new(50., 4.), Move, 30);
    touch(&mut tree, 1, Offset::new(50., 4.), Up, 2_000);
    assert_eq!(inner.offset(), 150.);
    assert_eq!(outer.offset(), 34.);
    assert_eq!(
        (inner.offset() - 140.) + (outer.offset() - 0.),
        44.,
        "input displacement is fully consumed"
    );
    assert_eq!(
        inner_events.borrow().as_slice(),
        &[Start, UserScroll, Update, End, UserScroll]
    );
    assert_eq!(
        outer_events.borrow().as_slice(),
        &[Start, Update, Update, End]
    );
}

fn square_nested_viewports(
    outer: ScrollController,
    inner: ScrollController,
    axis: Axis,
    reverse: bool,
    physics: ScrollPhysics,
) -> Widget {
    use incular_widgets::Stack;
    let inner_view: Widget =
        SingleChildScrollView::new(Widget::box_(Size::new(150., 300.), Color::WHITE))
            .controller(inner)
            .into();
    let fixed: Widget = SizedBox::from_dimensions(Some(150.), Some(150.), Some(inner_view)).into();
    SingleChildScrollView::new(Stack::new([
        Widget::box_(Size::new(350., 350.), Color::WHITE),
        fixed,
    ]))
    .scroll_direction(axis)
    .reverse(reverse)
    .physics(physics)
    .controller(outer)
    .into()
}

#[test]
fn nested_drag_drops_an_outer_route_that_changes_axis() {
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Metrics, Start, Update};

    let outer = ScrollController::new();
    let inner = ScrollController::new();
    let view = |axis| {
        square_nested_viewports(
            outer.clone(),
            inner.clone(),
            axis,
            false,
            ScrollPhysics::clamping(),
        )
    };
    let mut tree = WidgetTree::new();
    let root = mount_tight(&mut tree, view(Axis::Vertical), 200., 200.);
    assert!(inner.jump_to(140.));
    let (outer_events, _guard) = listen(&outer);
    touch(&mut tree, 1, Offset::new(90., 70.), Down, 0);
    touch(&mut tree, 1, Offset::new(90., 48.), Move, 10);
    touch(&mut tree, 1, Offset::new(90., 26.), Move, 20);
    assert_eq!(inner.offset(), 150.);
    assert_eq!(
        outer.offset(),
        12.,
        "the original same-axis route accepts the remainder"
    );
    assert_eq!(outer_events.borrow().as_slice(), &[Start, Update]);
    let inner_activity = inner.current_activity_id().expect("inner drag started");

    tree.update(root, view(Axis::Horizontal))
        .expect("reorient outer");
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    assert_eq!(inner.current_activity_id(), Some(inner_activity));
    assert_eq!(
        outer.viewport_axis_context(),
        Some((Axis::Horizontal, false))
    );
    let horizontal_offset = outer.offset();
    assert_eq!(inner.max_offset(), 150., "same cross-axis constraints");
    assert!(outer.max_offset() > horizontal_offset + 25.);

    assert_eq!(
        outer_events
            .borrow()
            .iter()
            .copied()
            .filter(|kind| *kind != Metrics)
            .collect::<Vec<_>>(),
        [Start, Update, End],
        "retiring the ancestor's route balances its activity immediately"
    );
    assert!(outer.current_activity_id().is_none());
    touch(&mut tree, 1, Offset::new(90., 4.), Move, 30);
    assert_eq!(
        outer.offset(),
        horizontal_offset,
        "vertical remainder cannot scroll a horizontal ancestor"
    );
    touch(&mut tree, 1, Offset::new(90., 29.), Move, 40);
    assert_eq!(
        inner.offset(),
        125.,
        "the still-captured inner drag can move back"
    );
    assert_eq!(inner.current_activity_id(), Some(inner_activity));
    touch(&mut tree, 1, Offset::new(90., 29.), Up, 2_000);
    assert!(inner.current_activity_id().is_none());
    assert!(outer.current_activity_id().is_none());

    touch(&mut tree, 2, Offset::new(90., 70.), Down, 3_000);
    touch(&mut tree, 2, Offset::new(65., 70.), Move, 3_010);
    touch(&mut tree, 2, Offset::new(40., 70.), Move, 3_020);
    touch(&mut tree, 2, Offset::new(40., 70.), Up, 5_000);
    assert_eq!(
        outer.offset(),
        horizontal_offset + 25.,
        "a fresh horizontal drag still works"
    );
}

#[test]
fn pending_nested_cross_drag_cannot_drive_a_reoriented_ancestor() {
    use incular_core::PointerPhase::{Down, Move, Up};

    for restore_old_axis in [false, true] {
        let outer = ScrollController::new();
        let inner = ScrollController::new();
        let view = |axis| {
            square_nested_viewports(
                outer.clone(),
                inner.clone(),
                axis,
                false,
                ScrollPhysics::clamping(),
            )
        };
        let mut tree = WidgetTree::new();
        let root = mount_tight(&mut tree, view(Axis::Horizontal), 200., 200.);

        touch(&mut tree, 1, Offset::new(90., 70.), Down, 0);
        tree.update(root, view(Axis::Vertical))
            .expect("reorient outer");
        let constraints = Constraints::tight(Size::new(200., 200.));
        tree.layout(constraints).expect("layout");
        if restore_old_axis {
            tree.update(root, view(Axis::Horizontal))
                .expect("restore axis");
            tree.layout(constraints).expect("layout");
        }
        assert!(outer.max_offset() > 50.);
        let offset = outer.offset();

        touch(&mut tree, 1, Offset::new(65., 70.), Move, 10);
        touch(&mut tree, 1, Offset::new(40., 70.), Move, 20);
        assert_eq!(
            outer.offset(),
            offset,
            "the press-time horizontal route was retired"
        );
        assert_eq!(inner.offset(), 0.);
        touch(&mut tree, 1, Offset::new(40., 70.), Up, 2_000);
        assert!(outer.current_activity_id().is_none());

        if restore_old_axis {
            touch(&mut tree, 2, Offset::new(90., 70.), Down, 3_000);
            touch(&mut tree, 2, Offset::new(65., 70.), Move, 3_010);
            touch(&mut tree, 2, Offset::new(40., 70.), Move, 3_020);
            touch(&mut tree, 2, Offset::new(40., 70.), Up, 5_000);
            assert_eq!(
                outer.offset(),
                offset + 25.,
                "the current route accepts a fresh contact"
            );
        }
    }
}

#[test]
fn live_nested_remainder_uses_the_ancestors_current_direction() {
    use incular_core::PointerPhase::{Down, Move, Up};

    let outer = ScrollController::new();
    let inner = ScrollController::new();
    let view = |reverse| {
        square_nested_viewports(
            outer.clone(),
            inner.clone(),
            Axis::Vertical,
            reverse,
            ScrollPhysics::clamping(),
        )
    };
    let mut tree = WidgetTree::new();
    let root = mount_tight(&mut tree, view(false), 200., 200.);
    assert!(inner.jump_to(140.));
    touch(&mut tree, 1, Offset::new(90., 70.), Down, 0);
    touch(&mut tree, 1, Offset::new(90., 48.), Move, 10);
    touch(&mut tree, 1, Offset::new(90., 26.), Move, 20);
    assert_eq!(inner.offset(), 150.);
    assert_eq!(outer.offset(), 12.);
    let outer_activity = outer
        .current_activity_id()
        .expect("parent owns the remainder");
    let inner_activity = inner.current_activity_id().expect("child owns the gesture");
    let constraints = Constraints::tight(Size::new(200., 200.));

    for (reverse, y, expected) in [(true, 18., 4.), (false, 10., 12.)] {
        tree.update(root, view(reverse)).expect("change direction");
        tree.layout(constraints).expect("layout");
        assert_eq!(
            outer.viewport_axis_context(),
            Some((Axis::Vertical, reverse))
        );
        touch(
            &mut tree,
            1,
            Offset::new(90., y),
            Move,
            if reverse { 30 } else { 40 },
        );
        assert_eq!(
            outer.offset(),
            expected,
            "remaining motion follows the live parent direction"
        );
        assert_eq!(inner.offset(), 150.);
        assert_eq!(outer.current_activity_id(), Some(outer_activity));
        assert_eq!(inner.current_activity_id(), Some(inner_activity));
    }
    touch(&mut tree, 1, Offset::new(90., 10.), Up, 2_000);
    assert!(inner.current_activity_id().is_none());
    assert!(outer.current_activity_id().is_none());
}

#[test]
fn nested_drag_drops_a_live_ancestor_when_user_scrolling_is_disabled() {
    use incular_core::PointerPhase::{Down, Move, Up};

    for move_while_disabled in [true, false] {
        let outer = ScrollController::new();
        let inner = ScrollController::new();
        let view = |physics| {
            square_nested_viewports(outer.clone(), inner.clone(), Axis::Vertical, false, physics)
        };
        let enabled = ScrollPhysics::clamping();
        let disabled = enabled.never_scrollable();
        let constraints = Constraints::tight(Size::new(200., 200.));
        let mut tree = WidgetTree::new();
        let root = mount_tight(&mut tree, view(enabled), 200., 200.);
        assert!(inner.jump_to(140.));
        touch(&mut tree, 1, Offset::new(90., 90.), Down, 0);
        touch(&mut tree, 1, Offset::new(90., 68.), Move, 10);
        touch(&mut tree, 1, Offset::new(90., 46.), Move, 20);
        assert_eq!(inner.offset(), 150.);
        assert_eq!(outer.offset(), 12.);
        let inner_activity = inner.current_activity_id().expect("inner activity");
        assert!(outer.current_activity_id().is_some());

        tree.update(root, view(disabled))
            .expect("disable user scrolling");
        tree.layout(constraints).expect("layout");
        assert!(!outer.accepts_viewport_drag());
        assert!(
            outer.current_activity_id().is_none(),
            "disabling ends the ancestor activity immediately"
        );
        if move_while_disabled {
            touch(&mut tree, 1, Offset::new(90., 24.), Move, 30);
            assert_eq!(
                outer.offset(),
                12.,
                "disabled parent must not take a remainder"
            );
        }
        assert_eq!(inner.current_activity_id(), Some(inner_activity));

        tree.update(root, view(enabled))
            .expect("restore user scrolling");
        tree.layout(constraints).expect("layout");
        touch(&mut tree, 1, Offset::new(90., 2.), Move, 40);
        assert_eq!(
            outer.offset(),
            12.,
            "restoring policy must not revive the old route"
        );
        touch(&mut tree, 1, Offset::new(90., 2.), Up, 2_000);

        touch(&mut tree, 2, Offset::new(90., 90.), Down, 3_000);
        touch(&mut tree, 2, Offset::new(90., 68.), Move, 3_010);
        touch(&mut tree, 2, Offset::new(90., 46.), Move, 3_020);
        touch(&mut tree, 2, Offset::new(90., 46.), Up, 5_000);
        assert_eq!(
            outer.offset(),
            34.,
            "a fresh contact can share the remainder"
        );
    }
}

#[test]
fn disabling_user_scroll_finishes_a_direct_drag_before_another_event() {
    use incular_core::PointerPhase::{Down, Move, Up};

    let controller = ScrollController::new();
    let view = |physics| {
        SingleChildScrollView::new(Widget::box_(Size::new(100., 500.), Color::WHITE))
            .physics(physics)
            .controller(controller.clone())
            .into()
    };
    let enabled = ScrollPhysics::clamping();
    let disabled = enabled.never_scrollable();
    let mut tree = WidgetTree::new();
    let root = mount_tight(&mut tree, view(enabled), 100., 200.);
    let constraints = Constraints::tight(Size::new(100., 200.));
    assert!(controller.jump_to(40.));

    touch(&mut tree, 1, Offset::new(50., 130.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 108.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 86.), Move, 20);
    assert_eq!(controller.offset(), 84.);
    assert!(controller.current_activity_id().is_some());
    tree.update(root, view(disabled)).expect("disable");
    tree.layout(constraints).expect("disabled layout");
    assert!(controller.current_activity_id().is_none());

    tree.update(root, view(enabled)).expect("enable");
    tree.layout(constraints).expect("enabled layout");
    touch(&mut tree, 1, Offset::new(50., 64.), Move, 30);
    touch(&mut tree, 1, Offset::new(50., 64.), Up, 2_000);
    assert_eq!(controller.offset(), 84.);
    assert!(controller.current_activity_id().is_none());

    touch(&mut tree, 2, Offset::new(50., 130.), Down, 3_000);
    touch(&mut tree, 2, Offset::new(50., 108.), Move, 3_010);
    touch(&mut tree, 2, Offset::new(50., 86.), Move, 3_020);
    touch(&mut tree, 2, Offset::new(50., 86.), Up, 5_000);
    assert_eq!(controller.offset(), 128.);
}

#[test]
fn nested_drag_inner_at_boundary_spills_all_outward() {
    // Inner pinned at its bound: the spill travels whole to the outer,
    // which moves 0 -> 22 under its own bracket while the inner bracket
    // opens and closes with no Updates of its own. The accepting move
    // (y=48) starts both drags with no update (Flutter 3.41.7
    // gestures/monodrag.dart), so the single update is the move to y=26.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    let outer = ScrollController::new();
    let inner = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        nested_basic_viewports(outer.clone(), inner.clone()),
        200.,
        100.,
    );
    assert!(inner.jump_to(150.), "inner pinned at its bound");
    let (inner_events, _inner_guard) = listen(&inner);
    let (outer_events, _outer_guard) = listen(&outer);
    touch(&mut tree, 1, Offset::new(50., 70.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 48.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 26.), Move, 2_000);
    touch(&mut tree, 1, Offset::new(50., 26.), Up, 2_000);
    assert_eq!(inner.offset(), 150.);
    assert_eq!(outer.offset(), 22.);
    assert_eq!(
        inner_events.borrow().as_slice(),
        &[Start, UserScroll, End, UserScroll]
    );
    assert_eq!(outer_events.borrow().as_slice(), &[Start, Update, End]);
}

#[test]
fn nested_drag_both_pinned_moves_nothing_but_brackets_both() {
    // Inner and outer both pinned against the drag direction: every
    // increment spills through and drops at the end of the chain, yet
    // both viewports bracketed explicitly — Start then End, zero
    // travel, zero Updates. Acceptance brackets; consumption is a
    // separate fact.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, UserScroll};
    let outer = ScrollController::new();
    let inner = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        nested_basic_viewports(outer.clone(), inner.clone()),
        200.,
        100.,
    );
    assert!(inner.jump_to(150.), "inner pinned at its bound");
    assert!(outer.jump_to(90.), "outer pinned at its bound");
    let (inner_events, _inner_guard) = listen(&inner);
    let (outer_events, _outer_guard) = listen(&outer);
    touch(&mut tree, 1, Offset::new(50., 70.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 48.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 26.), Move, 20);
    touch(&mut tree, 1, Offset::new(50., 26.), Up, 2_000);
    assert_eq!(inner.offset(), 150.);
    assert_eq!(outer.offset(), 90.);
    assert_eq!(
        inner_events.borrow().as_slice(),
        &[Start, UserScroll, End, UserScroll]
    );
    assert_eq!(outer_events.borrow().as_slice(), &[Start, End]);
}

#[test]
fn nested_drag_reversed_pair_converts_signs_once() {
    // Both viewports reversed: each logical unit equals one physical unit, and the spill crosses
    // with no double negation — inner 130 -> 150, outer 0 -> 24. Flutter 3.41.7
    // gestures/monodrag.dart _checkDrag: the move to y=92 accepts both nested drags (22 > touch
    // hitSlop 18) with Start and no update, so the updates are the moves to y=114 and y=136
    // (finger down 22 each).
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    let outer = ScrollController::new();
    let inner = ScrollController::new();
    let inner_scroll: Widget =
        SingleChildScrollView::new(Widget::box_(Size::new(200., 300.), Color::WHITE))
            .controller(inner.clone())
            .reverse(true)
            .into();
    let inner_sized: Widget =
        SizedBox::from_dimensions(Some(200.), Some(150.), Some(inner_scroll)).into();
    let outer_content = Column::new(vec![
        Widget::box_(Size::new(200., 40.), Color::WHITE),
        inner_sized,
    ]);
    let outer_scroll: Widget = SingleChildScrollView::new(outer_content)
        .controller(outer.clone())
        .reverse(true)
        .into();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![{
            let sized: Widget =
                SizedBox::from_dimensions(Some(200.), Some(100.), Some(outer_scroll)).into();
            sized
        }])
        .into(),
        200.,
        100.,
    );
    assert!(inner.jump_to(130.));
    let (inner_events, _inner_guard) = listen(&inner);
    let (outer_events, _outer_guard) = listen(&outer);
    touch(&mut tree, 1, Offset::new(50., 70.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 92.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 114.), Move, 20);
    touch(&mut tree, 1, Offset::new(50., 136.), Move, 30);
    touch(&mut tree, 1, Offset::new(50., 136.), Up, 2_000);
    assert_eq!(inner.offset(), 150.);
    assert_eq!(outer.offset(), 24.);
    assert_eq!(
        (inner.offset() - 130.) + (outer.offset() - 0.),
        44.,
        "reversed units convert exactly once per viewport"
    );
    assert_eq!(
        inner_events.borrow().as_slice(),
        &[Start, UserScroll, Update, End, UserScroll]
    );
    assert_eq!(
        outer_events.borrow().as_slice(),
        &[Start, Update, Update, End]
    );
}

#[test]
fn nested_drag_mixed_reversal_spills_with_opposite_sign() {
    // Inner reversed and pinned, outer normal: finger down spills a
    // positive physical remainder that the outer viewport reads as a
    // negative logical delta — outer 50 -> 28 while content follows
    // the finger downward on screen.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    let outer = ScrollController::new();
    let inner = ScrollController::new();
    let inner_scroll: Widget =
        SingleChildScrollView::new(Widget::box_(Size::new(200., 300.), Color::WHITE))
            .controller(inner.clone())
            .reverse(true)
            .into();
    let inner_sized: Widget =
        SizedBox::from_dimensions(Some(200.), Some(150.), Some(inner_scroll)).into();
    let outer_content = Column::new(vec![
        Widget::box_(Size::new(200., 40.), Color::WHITE),
        inner_sized,
    ]);
    let outer_scroll: Widget = SingleChildScrollView::new(outer_content)
        .controller(outer.clone())
        .into();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![{
            let sized: Widget =
                SizedBox::from_dimensions(Some(200.), Some(100.), Some(outer_scroll)).into();
            sized
        }])
        .into(),
        200.,
        100.,
    );
    assert!(inner.jump_to(150.), "reversed inner pinned at its bound");
    assert!(outer.jump_to(50.));
    let (inner_events, _inner_guard) = listen(&inner);
    let (outer_events, _outer_guard) = listen(&outer);
    // The accepting move (y=92) starts both drags with no update; the single update is the move
    // to y=114 (Flutter 3.41.7 gestures/monodrag.dart), and the release follows a pause.
    touch(&mut tree, 1, Offset::new(50., 70.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 92.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 114.), Move, 2_000);
    touch(&mut tree, 1, Offset::new(50., 114.), Up, 2_000);
    assert_eq!(inner.offset(), 150.);
    assert_eq!(outer.offset(), 28.);
    assert_eq!(
        inner_events.borrow().as_slice(),
        &[Start, UserScroll, End, UserScroll]
    );
    assert_eq!(outer_events.borrow().as_slice(), &[Start, Update, End]);
}

#[test]
fn nested_drag_incompatible_axis_outer_untouched() {
    // A vertical inner viewport inside a horizontal outer viewport:
    // vertical remainder cannot address the horizontal axis, so the
    // outer link is skipped before any ownership is taken — no Start,
    // no events, offset untouched, remainder dropped at the chain end.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_widgets::Row;
    let outer = ScrollController::new();
    let inner = ScrollController::new();
    let inner_scroll: Widget =
        SingleChildScrollView::new(Widget::box_(Size::new(150., 300.), Color::WHITE))
            .controller(inner.clone())
            .into();
    let inner_sized: Widget =
        SizedBox::from_dimensions(Some(150.), Some(100.), Some(inner_scroll)).into();
    let outer_content = Row::new(vec![
        Widget::box_(Size::new(40., 100.), Color::WHITE),
        inner_sized,
    ])
    .text_direction(incular_widgets::TextDirection::Ltr);
    let outer_scroll: Widget = SingleChildScrollView::new(outer_content)
        .controller(outer.clone())
        .scroll_direction(Axis::Horizontal)
        .into();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![{
            let sized: Widget =
                SizedBox::from_dimensions(Some(100.), Some(100.), Some(outer_scroll)).into();
            sized
        }])
        .into(),
        100.,
        100.,
    );
    assert!(inner.jump_to(200.), "inner pinned at its bound");
    let (outer_events, _outer_guard) = listen(&outer);
    touch(&mut tree, 1, Offset::new(70., 50.), Down, 0);
    touch(&mut tree, 1, Offset::new(70., 28.), Move, 10);
    touch(&mut tree, 1, Offset::new(70., 6.), Move, 20);
    touch(&mut tree, 1, Offset::new(70., 6.), Up, 2_000);
    assert_eq!(inner.offset(), 200.);
    assert_eq!(outer.offset(), 0.);
    assert!(outer_events.borrow().is_empty());
}

#[test]
fn nested_drag_cancel_closes_every_bracket() {
    // Cancellation ends each stream-opened tenure exactly once: the
    // propagated outer bracket first, then the gesture's own — spilled
    // offsets stay, nothing flings, later pumps idle.
    use incular_core::PointerPhase::{Cancel, Down, Move};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    use std::time::Duration;
    let outer = ScrollController::new();
    let inner = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        nested_basic_viewports(outer.clone(), inner.clone()),
        200.,
        100.,
    );
    assert!(inner.jump_to(150.), "inner pinned at its bound");
    let (inner_events, _inner_guard) = listen(&inner);
    let (outer_events, _outer_guard) = listen(&outer);
    let base = Instant::now();
    // The accepting move (y=48) starts both drags with no update; the move to y=26 spills 22
    // outward (Flutter 3.41.7 gestures/monodrag.dart), then cancel closes the brackets.
    fling_touch(&mut tree, base, 1, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 1, Offset::new(50., 48.), Move, 10);
    fling_touch(&mut tree, base, 1, Offset::new(50., 26.), Move, 20);
    fling_touch(&mut tree, base, 1, Offset::new(50., 26.), Cancel, 30);
    assert_eq!(inner.offset(), 150.);
    assert_eq!(outer.offset(), 22.);
    assert_eq!(
        inner_events.borrow().as_slice(),
        &[Start, UserScroll, End, UserScroll]
    );
    assert_eq!(outer_events.borrow().as_slice(), &[Start, Update, End]);
    assert!(!tree.pump_scroll_flings(base + Duration::from_millis(46), false));
}

#[test]
fn nested_drag_unmount_inner_midstream_completes_coherently() {
    // Removing the inner viewport between moves prunes the whole
    // stream: both tenures close exactly once with their spilled
    // offsets intact, and later moves and release stay silent without
    // panicking.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    let outer = ScrollController::new();
    let inner = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        nested_basic_viewports(outer.clone(), inner.clone()),
        200.,
        100.,
    );
    assert!(inner.jump_to(150.), "inner pinned at its bound");
    let (inner_events, _inner_guard) = listen(&inner);
    let (outer_events, _outer_guard) = listen(&outer);
    touch(&mut tree, 1, Offset::new(50., 70.), Down, 0);
    // Flutter 3.41.7 gestures/monodrag.dart _checkDrag: the move to y=48 accepts both nested
    // drags (22 > touch hitSlop 18) with Start and no update. The move to y=26 is the first
    // update, and the pinned inner viewport spills all 22 to the outer viewport.
    touch(&mut tree, 1, Offset::new(50., 48.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 26.), Move, 20);
    assert_eq!(outer.offset(), 22.);
    // Unmount the inner viewport; the outer viewport and its spilled
    // offset survive, the stream does not.
    let outer_only = Column::new(vec![Widget::box_(Size::new(200., 190.), Color::WHITE)]);
    let outer_scroll: Widget = SingleChildScrollView::new(outer_only)
        .controller(outer.clone())
        .into();
    tree.update(
        root,
        Column::new(vec![{
            let sized: Widget =
                SizedBox::from_dimensions(Some(200.), Some(100.), Some(outer_scroll)).into();
            sized
        }])
        .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    touch(&mut tree, 1, Offset::new(50., 4.), Move, 30);
    touch(&mut tree, 1, Offset::new(50., 4.), Up, 2_000);
    assert_eq!(inner.offset(), 150.);
    assert_eq!(outer.offset(), 22., "spilled offset survives");
    assert_eq!(
        inner_events.borrow().as_slice(),
        &[Start, UserScroll, End, UserScroll]
    );
    assert_eq!(outer_events.borrow().as_slice(), &[Start, Update, End]);
}

#[test]
fn nested_drag_outer_replacement_stops_routing() {
    // Swapping the outer viewport's controller between moves detaches
    // the old tenure through the replacement path; the press-time link
    // resolves to a different controller, so the link drops — closing
    // the stream's tenure on the detached handle with its End — instead
    // of resurrecting activity there. The remainder stops, the inner
    // viewport keeps driving.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, UserScroll};
    let outer = ScrollController::new();
    let fresh_outer = ScrollController::new();
    let inner = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        nested_basic_viewports(outer.clone(), inner.clone()),
        200.,
        100.,
    );
    assert!(inner.jump_to(150.), "inner pinned at its bound");
    let (inner_events, _inner_guard) = listen(&inner);
    let (outer_events, _outer_guard) = listen(&outer);
    // Flutter 3.41.7 gestures/monodrag.dart: the accepting move (y=48) starts the drags with no
    // update, so the first spill is the move to y=26, made before the swap.
    touch(&mut tree, 1, Offset::new(50., 70.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 48.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 26.), Move, 20);
    assert_eq!(outer.offset(), 22.);
    tree.update(
        root,
        nested_basic_viewports(fresh_outer.clone(), inner.clone()),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    touch(&mut tree, 1, Offset::new(50., 4.), Move, 2_000);
    touch(&mut tree, 1, Offset::new(50., 4.), Up, 2_000);
    assert_eq!(outer.offset(), 22., "detached handle never moves again");
    assert_eq!(inner.offset(), 150.);
    assert_eq!(
        outer_events
            .borrow()
            .iter()
            .filter(|kind| **kind == End)
            .count(),
        1
    );
    assert_eq!(
        inner_events.borrow().as_slice(),
        &[Start, UserScroll, End, UserScroll]
    );
}

#[test]
fn nested_drag_shared_controller_rejected_and_inert() {
    // Attachment rules forbid live controller sharing: pointing both
    // viewports at the inner controller fails layout with
    // DuplicateScrollAttachment, and the failed pass leaves the
    // replaced renders without geometry — the press resolves to no
    // hit, so no stream opens, nothing moves, and no tenure opens on
    // either record. The rejected outer viewport carries bouncing
    // physics so that any path reaching it would overshoot the bound
    // and report Overscroll instead of clamping: staying exactly
    // clamped with no notifications proves only lease holders ever
    // drive, which the chain's live-lease check enforces
    // structurally. Recovering with distinct controllers then drives
    // normally, proving the rejected pass stuck nothing.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    let outer = ScrollController::new();
    let inner = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        nested_basic_viewports(outer.clone(), inner.clone()),
        200.,
        100.,
    );
    assert!(inner.jump_to(150.), "inner pinned at its bound");
    let inner_scroll: Widget =
        SingleChildScrollView::new(Widget::box_(Size::new(200., 300.), Color::WHITE))
            .controller(inner.clone())
            .into();
    let inner_sized: Widget =
        SizedBox::from_dimensions(Some(200.), Some(150.), Some(inner_scroll)).into();
    let outer_content = Column::new(vec![
        Widget::box_(Size::new(200., 40.), Color::WHITE),
        inner_sized,
    ]);
    let outer_scroll: Widget = SingleChildScrollView::new(outer_content)
        .controller(inner.clone())
        .physics(ScrollPhysics::clamping().bouncing())
        .into();
    tree.update(
        root,
        Column::new(vec![{
            let sized: Widget =
                SizedBox::from_dimensions(Some(200.), Some(100.), Some(outer_scroll)).into();
            sized
        }])
        .into(),
    )
    .expect("update");
    let error = tree
        .layout(Constraints::tight(Size::new(200., 100.)))
        .unwrap_err();
    match error {
        TreeError::DuplicateScrollAttachment {
            owner_tree,
            owner,
            attempted,
        } => {
            assert_eq!(owner_tree, tree.tree_id());
            assert!(owner.is_some());
            assert_ne!(owner, Some(attempted));
        }
        other => panic!("unexpected failure: {other:?}"),
    }
    let (inner_events, _inner_guard) = listen(&inner);
    let (outer_events, _outer_guard) = listen(&outer);
    let hit = tree.dispatch_gesture(incular_gestures::PointerEvent {
        pointer: 1,
        position: Offset::new(50., 70.),
        phase: Down,
        time: std::time::Instant::now(),
    });
    assert!(hit.is_none(), "failed pass resolves no hit");
    touch(&mut tree, 1, Offset::new(50., 48.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 26.), Move, 20);
    touch(&mut tree, 1, Offset::new(50., 26.), Up, 2_000);
    assert_eq!(inner.offset(), 150., "shared record never driven");
    assert_eq!(outer.offset(), 0., "detached handle never moves");
    assert!(inner_events.borrow().is_empty());
    assert!(outer_events.borrow().is_empty());
    // Recovery with distinct controllers drives normally: inner stays
    // pinned while the full spill lands on the outer under one tenure
    // each — the rejected pass stuck nothing.
    tree.update(root, nested_basic_viewports(outer.clone(), inner.clone()))
        .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    touch(&mut tree, 1, Offset::new(50., 70.), Down, 3_000);
    // Flutter 3.41.7 gestures/monodrag.dart _checkDrag: the move to y=48 accepts (22 > touch
    // hitSlop 18) with Start and no update, so the updates are the moves to y=26 and y=4.
    touch(&mut tree, 1, Offset::new(50., 48.), Move, 3_010);
    touch(&mut tree, 1, Offset::new(50., 26.), Move, 3_020);
    touch(&mut tree, 1, Offset::new(50., 4.), Move, 3_030);
    touch(&mut tree, 1, Offset::new(50., 4.), Up, 5_000);
    assert_eq!(inner.offset(), 150.);
    assert_eq!(outer.offset(), 44.);
    assert_eq!(
        inner_events.borrow().as_slice(),
        &[Start, UserScroll, End, UserScroll]
    );
    assert_eq!(
        outer_events.borrow().as_slice(),
        &[Start, Update, Update, End]
    );
}
#[test]
fn nested_drag_outer_start_listener_jump_keeps_one_tenure() {
    // An application Start listener that repositions the outer
    // viewport mid-drag takes nothing: jump_to emits Update only, so
    // the stream's still-current tenure survives the jump and the
    // spill keeps driving under it. One Start, one End, and the final
    // offset composes the jump with the remaining spill exactly.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    let outer = ScrollController::new();
    let inner = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        nested_basic_viewports(outer.clone(), inner.clone()),
        200.,
        100.,
    );
    assert!(inner.jump_to(150.), "inner pinned at its bound");
    assert!(outer.jump_to(90.), "outer pinned at its bound");
    let _takeover = outer.add_listener({
        let outer = outer.clone();
        move |notification| {
            if notification.kind == Start {
                outer.jump_to(0.);
            }
            false
        }
    });
    let (inner_events, _inner_guard) = listen(&inner);
    let (outer_events, _outer_guard) = listen(&outer);
    // The accepting move (y=48) starts both drags with no update; the release follows a pause.
    touch(&mut tree, 1, Offset::new(50., 70.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 48.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 26.), Move, 2_000);
    touch(&mut tree, 1, Offset::new(50., 26.), Up, 2_000);
    // The first spill opens the outer tenure: the listener jumps 90 -> 0,
    // then the same sample drives 0 -> 22 under the undisturbed tenure.
    // The jump's Update sorts before Start in this log because listeners
    // run in subscription order: the reentrant jump completes before the
    // recorder observes the Start that caused it.
    assert_eq!(outer.offset(), 22.);
    assert_eq!(
        outer_events.borrow().as_slice(),
        &[Update, Start, Update, End]
    );
    assert_eq!(
        inner_events.borrow().as_slice(),
        &[Start, UserScroll, End, UserScroll]
    );
}

#[test]
fn nested_drag_outer_start_takeover_survives_stream_release() {
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::{
        ActivityOrigin,
        ScrollNotificationType::{End, Start, Update},
    };
    let outer = ScrollController::new();
    let inner = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        nested_basic_viewports(outer.clone(), inner.clone()),
        200.,
        100.,
    );
    inner.jump_to(150.);
    let token = Rc::new(RefCell::new(None));
    let _takeover = outer.add_listener({
        let outer = outer.clone();
        let token = token.clone();
        move |event| {
            if event.kind == Start {
                *token.borrow_mut() = Some(outer.start_owned_activity(ActivityOrigin::Wheel));
            }
            false
        }
    });
    let (events, _guard) = listen(&outer);
    // The accepting move (y=48) starts both drags with no update; the release follows a pause.
    touch(&mut tree, 1, Offset::new(50., 70.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 48.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 26.), Move, 2_000);
    touch(&mut tree, 1, Offset::new(50., 26.), Up, 2_000);
    assert_eq!(outer.offset(), 22.);
    assert_eq!(*events.borrow(), vec![Start, Update]);
    assert!(token.borrow().as_ref().unwrap().is_current());
    token.borrow_mut().take().unwrap().finish();
    assert_eq!(*events.borrow(), vec![Start, Update, End]);
}

/// Independent extent arithmetic for mutation tests: plain sums and
/// clamps over an explicit extent list — no production code paths,
/// just the definitions of total content, scroll range, and a clamped
/// offset. Tests compare controller state against this model after
/// each retained mutation.
struct ExtentModel {
    extents: Vec<f32>,
    viewport: f32,
}

impl ExtentModel {
    fn total(&self) -> f32 {
        self.extents.iter().sum()
    }
    fn max(&self) -> f32 {
        (self.total() - self.viewport).max(0.)
    }
    fn clamp(&self, offset: f32) -> f32 {
        offset.clamp(0., self.max())
    }
}

fn forty_px_rows(count: usize) -> ListView {
    ListView::builder(count, |_| Widget::box_(Size::new(200., 40.), Color::WHITE)).item_extent(40.)
}

#[test]
fn list_insert_during_drag_keeps_offset_and_continues() {
    // Growing the content mid-drag preserves the offset (still in
    // range), widens the range per the model, and the same stream
    // keeps driving afterward — one bracket throughout.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Update, UserScroll};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        forty_px_rows(5).controller(controller.clone()).into(),
        200.,
        100.,
    );
    let model = ExtentModel {
        extents: vec![40.; 5],
        viewport: 100.,
    };
    assert_eq!(controller.max_offset(), model.max());
    assert!(controller.jump_to(56.));
    touch(&mut tree, 1, Offset::new(50., 70.), Down, 0);
    // The sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart
    // _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag),
    // so the move to y=48 scrolls by 22: 56 -> 78.
    touch(&mut tree, 1, Offset::new(50., 48.), Move, 10);
    assert_eq!(controller.offset(), 78.);
    let grown = ExtentModel {
        extents: vec![40.; 8],
        viewport: 100.,
    };
    tree.update(root, forty_px_rows(8).controller(controller.clone()).into())
        .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    assert_eq!(controller.max_offset(), grown.max());
    assert_eq!(controller.offset(), grown.clamp(78.));
    let (events, _guard) = listen(&controller);
    // The next update (+22) lands after the insert; the release follows a pause.
    touch(&mut tree, 1, Offset::new(50., 26.), Move, 2_000);
    touch(&mut tree, 1, Offset::new(50., 26.), Up, 2_000);
    assert_eq!(controller.offset(), 100.);
    assert_eq!(controller.max_offset(), grown.max());
    assert_eq!(events.borrow().as_slice(), &[Update, End, UserScroll]);
    assert!(controller.begin_activity());
    assert!(controller.end_activity());
}

#[test]
fn list_remove_visible_head_during_drag_clamps_coherently() {
    // Removing rows above the viewport mid-drag clamps the offset
    // into the new range through layout, keeps paint/hit coherent
    // with the clamped position, and the release still closes the
    // one bracket.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, UserScroll};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        forty_px_rows(8).controller(controller.clone()).into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(100.));
    touch(&mut tree, 1, Offset::new(50., 70.), Down, 0);
    // The sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart
    // _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag),
    // so the moves to y=48 and y=26 each scroll by 22: 100 -> 144.
    touch(&mut tree, 1, Offset::new(50., 48.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 26.), Move, 20);
    assert_eq!(controller.offset(), 144.);
    // Drop the first three rows (120 px): content 320 -> 200.
    let shrunk = ExtentModel {
        extents: vec![40.; 5],
        viewport: 100.,
    };
    tree.update(root, forty_px_rows(5).controller(controller.clone()).into())
        .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    assert_eq!(controller.max_offset(), shrunk.max());
    assert_eq!(controller.offset(), shrunk.clamp(144.));
    let (events, _guard) = listen(&controller);
    // A further +22 against the 100 max clamps: no movement, clean close. The move follows a
    // pause so no fling is sampled.
    touch(&mut tree, 1, Offset::new(50., 4.), Move, 2_000);
    touch(&mut tree, 1, Offset::new(50., 4.), Up, 2_000);
    assert_eq!(controller.offset(), 100.);
    assert_eq!(events.borrow().as_slice(), &[End, UserScroll]);
    // Paint and hit agree with the clamped offset: the first row sits
    // exactly one viewport above the visible origin, and the middle
    // of the viewport hits content.
    let kids = tree.children(root).expect("items").to_vec();
    assert!(!kids.is_empty());
    assert_eq!(
        tree.element_bounds(kids[0]).expect("bounds").origin.y,
        -100.
    );
    assert!(tree.hit_test(Offset::new(50., 50.)).is_some());
    assert!(controller.begin_activity());
    assert!(controller.end_activity());
}

#[test]
fn sliver_reorder_during_drag_reuses_identities() {
    // Reversing keyed rows mid-drag keeps every element (identity
    // reuse, no rebuild), the same total keeps the offset, and the
    // stream drives on afterward.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Update, UserScroll};
    use incular_widgets::internal::ElementId;
    fn keyed_slivers(order: Vec<usize>) -> Vec<Box<dyn Sliver>> {
        vec![Box::new(SliverList::builder(order.len(), move |position| {
            Widget::box_(Size::new(80., 40.), Color::WHITE).with_key(order[position] as u64)
        })) as Box<dyn Sliver>]
    }
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        CustomScrollView::new(keyed_slivers(vec![0, 1, 2, 3, 4]))
            .controller(controller.clone())
            .into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(40.));
    let before: std::collections::BTreeSet<ElementId> = tree
        .children(root)
        .expect("items")
        .iter()
        .copied()
        .collect();
    touch(&mut tree, 1, Offset::new(50., 70.), Down, 0);
    // The sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart
    // _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag),
    // so the moves to y=48 and y=26 each scroll by 22: 40 -> 84.
    touch(&mut tree, 1, Offset::new(50., 48.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 26.), Move, 15);
    assert_eq!(controller.offset(), 84.);
    tree.update(
        root,
        CustomScrollView::new(keyed_slivers(vec![4, 3, 2, 1, 0]))
            .controller(controller.clone())
            .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    let after: std::collections::BTreeSet<ElementId> = tree
        .children(root)
        .expect("items")
        .iter()
        .copied()
        .collect();
    assert_eq!(before, after, "reorder reuses identities");
    assert_eq!(controller.offset(), 84.);
    assert_eq!(controller.max_offset(), 100.);
    let (events, _guard) = listen(&controller);
    touch(&mut tree, 1, Offset::new(50., 4.), Move, 20);
    touch(&mut tree, 1, Offset::new(50., 4.), Up, 2_000);
    assert_eq!(controller.offset(), 100.);
    assert_eq!(events.borrow().as_slice(), &[Update, End, UserScroll]);
    assert!(controller.begin_activity());
    assert!(controller.end_activity());
}

#[test]
fn viewport_resize_during_drag_re_ranges_coherently() {
    // Shrinking the viewport mid-drag widens the range around a kept
    // offset with every retained child alive, and driving continues
    // into the new range.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Update, UserScroll};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        forty_px_rows(5).controller(controller.clone()).into(),
        200.,
        100.,
    );
    let kids = tree.children(root).expect("items").to_vec();
    assert!(controller.jump_to(60.));
    touch(&mut tree, 1, Offset::new(50., 70.), Down, 0);
    // The sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart
    // _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag),
    // so the moves to y=48 and y=26 each scroll by 22: 60 -> 82 -> 100 (max).
    touch(&mut tree, 1, Offset::new(50., 48.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 26.), Move, 15);
    assert_eq!(controller.offset(), 100.);
    tree.layout(Constraints::tight(Size::new(200., 60.)))
        .expect("layout");
    // Flutter 3.41.7 widgets/scroll_physics.dart:577-645
    // (RangeMaintainingScrollPhysics.adjustPositionForNewDimensions): an
    // in-range position keeps its pixels and is only clamped to the new
    // extents, so the shrink does not follow the trailing edge to 140.
    assert_eq!(controller.offset(), 100.);
    assert_eq!(controller.max_offset(), 140.);
    for kid in &kids {
        assert!(tree.element_exists(*kid), "resize retains children");
    }
    let (events, _guard) = listen(&controller);
    touch(&mut tree, 1, Offset::new(50., 4.), Move, 20);
    touch(&mut tree, 1, Offset::new(50., 4.), Up, 2_000);
    assert_eq!(controller.offset(), 122.);
    assert_eq!(events.borrow().as_slice(), &[Update, End, UserScroll]);
    assert!(controller.begin_activity());
    assert!(controller.end_activity());
}

#[test]
fn range_maintaining_growth_at_edge_keeps_pixels_during_drag() {
    // Flutter 3.41.7 widgets/scroll_physics.dart:577-645
    // (RangeMaintainingScrollPhysics.adjustPositionForNewDimensions): content
    // appended below a pinned trailing edge keeps the position's pixels (it
    // does not follow the new max) mid-drag; the bracket never closes and
    // the release ends it exactly once.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, UserScroll};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        forty_px_rows(5)
            .controller(controller.clone())
            .physics(ScrollPhysics::clamping().range_maintaining())
            .into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(100.));
    touch(&mut tree, 1, Offset::new(50., 70.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 48.), Move, 10);
    // Upward finger at the max clamps: bracket open, offset pinned.
    assert_eq!(controller.offset(), 100.);
    tree.update(
        root,
        forty_px_rows(7)
            .controller(controller.clone())
            .physics(ScrollPhysics::clamping().range_maintaining())
            .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    assert_eq!(controller.max_offset(), 180.);
    assert_eq!(controller.offset(), 100., "in-range pixels are kept");
    assert!(
        !controller.begin_activity(),
        "bracket still open after the growth"
    );
    let (events, _guard) = listen(&controller);
    touch(&mut tree, 1, Offset::new(50., 92.), Up, 2_000);
    assert_eq!(events.borrow().as_slice(), &[End, UserScroll]);
    assert_eq!(controller.offset(), 100.);
}

#[test]
fn variable_extent_change_during_drag_updates_metrics() {
    // Measurements win over seeds: widening item zero's real widget
    // mid-drag re-measures it, updating total and max per the model
    // while the offset and the open bracket survive. The seed tracks
    // the same shared heights so unmeasured content stays consistent.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Update, UserScroll};
    let heights = std::rc::Rc::new(std::cell::RefCell::new(vec![30., 50., 30., 50., 30., 50.]));
    let build_list = |heights: std::rc::Rc<std::cell::RefCell<Vec<f32>>>| {
        let widget_heights = heights.clone();
        let seed_heights = heights.clone();
        ListView::builder(6, move |index| {
            Widget::box_(
                Size::new(200., widget_heights.borrow()[index]),
                Color::WHITE,
            )
        })
        .item_extent_builder(move |index| seed_heights.borrow()[index])
    };
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        build_list(heights.clone())
            .controller(controller.clone())
            .into(),
        200.,
        100.,
    );
    let model = ExtentModel {
        extents: vec![30., 50., 30., 50., 30., 50.],
        viewport: 100.,
    };
    assert_eq!(controller.max_offset(), model.max());
    assert!(controller.jump_to(60.));
    touch(&mut tree, 1, Offset::new(50., 70.), Down, 0);
    // The sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart
    // _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag),
    // so the moves to y=48 and y=26 each scroll by 22: 60 -> 104.
    touch(&mut tree, 1, Offset::new(50., 48.), Move, 10);
    touch(&mut tree, 1, Offset::new(50., 26.), Move, 15);
    assert_eq!(controller.offset(), 104.);
    heights.borrow_mut()[0] = 70.;
    let grown = ExtentModel {
        extents: vec![70., 50., 30., 50., 30., 50.],
        viewport: 100.,
    };
    tree.update(
        root,
        build_list(heights.clone())
            .controller(controller.clone())
            .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    assert_eq!(controller.max_offset(), grown.max());
    assert_eq!(controller.offset(), grown.clamp(104.));
    let (events, _guard) = listen(&controller);
    touch(&mut tree, 1, Offset::new(50., 4.), Move, 20);
    touch(&mut tree, 1, Offset::new(50., 4.), Up, 2_000);
    assert_eq!(controller.offset(), 126.);
    assert_eq!(events.borrow().as_slice(), &[Update, End, UserScroll]);
    assert!(controller.begin_activity());
    assert!(controller.end_activity());
}

#[test]
fn lazy_head_removal_during_drag_stays_lazy_and_coherent() {
    // One hundred rows materialize lazily; removing forty head rows
    // mid-drag keeps the offset, keeps materialization lazy (no full
    // build as a workaround), and the stream closes exactly once.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Update, UserScroll};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        forty_px_rows(100).controller(controller.clone()).into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(2000.));
    let materialized_before = tree.children(root).expect("items").len();
    assert!(
        materialized_before < 100,
        "lazy before mutation: {materialized_before}"
    );
    touch(&mut tree, 1, Offset::new(50., 70.), Down, 0);
    // The sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart
    // _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag),
    // so the move to y=48 scrolls by 22: 2000 -> 2022.
    touch(&mut tree, 1, Offset::new(50., 48.), Move, 10);
    assert_eq!(controller.offset(), 2022.);
    tree.update(
        root,
        forty_px_rows(60).controller(controller.clone()).into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    let model = ExtentModel {
        extents: vec![40.; 60],
        viewport: 100.,
    };
    assert_eq!(controller.max_offset(), model.max());
    assert_eq!(controller.offset(), model.clamp(2022.));
    let materialized_after = tree.children(root).expect("items").len();
    assert!(
        materialized_after < 60,
        "lazy after mutation: {materialized_after}"
    );
    let (events, _guard) = listen(&controller);
    // The next update (+22) follows the layout; the release comes after a pause.
    touch(&mut tree, 1, Offset::new(50., 26.), Move, 2_000);
    touch(&mut tree, 1, Offset::new(50., 26.), Up, 2_000);
    assert_eq!(controller.offset(), 2044.);
    assert_eq!(events.borrow().as_slice(), &[Update, End, UserScroll]);
    assert!(controller.begin_activity());
    assert!(controller.end_activity());
}

#[test]
fn list_shrink_during_fling_ends_tenure_coherently() {
    // A retained sliver viewport leaves live ballistic pixels alone on
    // the shrink frame and retargets the motion to the new trailing edge.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::End;
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        forty_px_rows(10).controller(controller.clone()).into(),
        200.,
        100.,
    );
    let ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counted = ends.clone();
    let _subscription = controller.add_listener(move |notification| {
        if notification.kind == End {
            counted.set(counted.get() + 1);
        }
        false
    });
    let base = Instant::now();
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 50.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Move, 20);
    fling_touch(&mut tree, base, 7, Offset::new(50., 10.), Up, 30);
    // Flutter 3.41.7 scheduler/ticker.dart Ticker._tick: the first frame after release only arms
    // the clock, so the 16 ms step is the next pump.
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(30), false));
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(46), false));
    // The sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart
    // _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag), so both moves
    // scroll (40) before the fling carries it further.
    let flung = controller.offset();
    assert!(flung > 40.);
    // Three rows (120 px) give a 20 px range, below the flung offset.
    tree.update(root, forty_px_rows(3).controller(controller.clone()).into())
        .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    assert_eq!(controller.max_offset(), 20.);
    assert_eq!(
        controller.offset(),
        flung,
        "the sliver keeps the live sample during layout"
    );
    assert!(controller.is_scrolling());
    tree.update_compositor(base + Duration::from_millis(46))
        .unwrap();
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(62), false));
    let first_spring_sample = controller.offset();
    assert!(first_spring_sample < flung && first_spring_sample > 20.);
    for millis in [78, 178, 278, 1278] {
        tree.pump_scroll_flings(base + Duration::from_millis(millis), false);
    }
    assert_eq!(controller.offset(), 20.);
    assert!(!controller.is_scrolling());
    assert_eq!(ends.get(), 1);
    let kids = tree.children(root).expect("items").to_vec();
    assert!(!kids.is_empty());
    assert!(tree.hit_test(Offset::new(50., 50.)).is_some());
    tree.update_semantics();
    let _ = tree.semantics_debug_dump();
}

#[test]
fn programmatic_jump_during_fling_ends_it() {
    // An external position change takes visual control: the next pump
    // sees the mismatch, closes the tenure with End, and never writes
    // over the jumped position.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::End;
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    let ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counted = ends.clone();
    let _subscription = controller.add_listener(move |notification| {
        if notification.kind == End {
            counted.set(counted.get() + 1);
        }
        false
    });
    let base = Instant::now();
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 50.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Move, 20);
    fling_touch(&mut tree, base, 7, Offset::new(50., 10.), Up, 30);
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(46), false));
    assert!(controller.jump_to(150.));
    assert!(!tree.pump_scroll_flings(base + Duration::from_millis(62), false));
    assert_eq!(ends.get(), 1);
    assert_eq!(controller.offset(), 150.);
    assert!(!tree.pump_scroll_flings(base + Duration::from_millis(78), false));
}

#[test]
fn fling_update_listener_jump_away_never_resumes() {
    // Interference *during* the fling step's own `Update` callbacks —
    // not a between-frames mismatch — must not become the driver's new
    // baseline: the driver committed past 20, the listener jumped to 150,
    // and the tenure closes without writing over 150 or resuming.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, Update, UserScroll};
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let armed = std::rc::Rc::new(std::cell::Cell::new(false));
    let jumped = std::rc::Rc::new(std::cell::Cell::new(false));
    let _subscription = controller.add_listener({
        let events = events.clone();
        let armed = armed.clone();
        let jumped = jumped.clone();
        let controller = controller.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            if notification.kind == Update && armed.get() {
                armed.set(false);
                jumped.set(controller.jump_to(150.));
            }
            false
        }
    });
    let base = Instant::now();
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 50.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Move, 20);
    // The sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart
    // _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag),
    // so both moves scroll: 0 + 20 + 20 = 40.
    assert_eq!(controller.offset(), 40.);
    fling_touch(&mut tree, base, 7, Offset::new(50., 10.), Up, 30);
    // Flutter 3.41.7 scheduler/ticker.dart Ticker._tick: the first frame after release only arms
    // the clock (no Update, so the listener stays armed); the 16 ms step is the next pump.
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(30), false));
    armed.set(true);
    assert!(!tree.pump_scroll_flings(base + Duration::from_millis(46), false));
    assert!(jumped.get(), "listener jump ran inside the step");
    assert_eq!(controller.offset(), 150.);
    // Start, the two moves' Updates, the fling step's Update, the listener's jump Update, End.
    assert_eq!(
        events.borrow().as_slice(),
        &[
            Start, UserScroll, Update, Update, Update, Update, End, UserScroll
        ],
        "driver step, listener jump, then close — no resume"
    );
    assert!(!tree.pump_scroll_flings(base + Duration::from_millis(62), false));
    assert_eq!(controller.offset(), 150., "stale driver writes nothing");
    assert_eq!(
        events.borrow().iter().filter(|kind| **kind == End).count(),
        1
    );
}

#[test]
fn fling_update_listener_same_value_jump_continues() {
    // A listener jumping to the already-current position is a no-op
    // command (same revision, no notification): the tenure survives it
    // and settles normally with one Start and one End.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::{End, Start, Update};
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let armed = std::rc::Rc::new(std::cell::Cell::new(false));
    let noop = std::rc::Rc::new(std::cell::Cell::new(true));
    let _subscription = controller.add_listener({
        let events = events.clone();
        let armed = armed.clone();
        let noop = noop.clone();
        let controller = controller.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            if notification.kind == Update && armed.get() {
                armed.set(false);
                noop.set(controller.jump_to(controller.offset()));
            }
            false
        }
    });
    let base = Instant::now();
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 50.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Move, 20);
    fling_touch(&mut tree, base, 7, Offset::new(50., 10.), Up, 30);
    // Flutter 3.41.7 scheduler/ticker.dart Ticker._tick: the first frame after release only arms
    // the clock (no Update, so the listener stays armed); the 16 ms step is the next pump.
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(30), false));
    armed.set(true);
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(46), false));
    assert!(!noop.get(), "same-value jump is a no-op command");
    let mut frames = 1;
    while tree.pump_scroll_flings(base + Duration::from_millis(46 + 16 * frames), false) {
        frames += 1;
        assert!(frames < 600, "fling settles");
    }
    assert_eq!(controller.offset(), controller.max_offset());
    assert_eq!(
        events
            .borrow()
            .iter()
            .filter(|kind| **kind == Start)
            .count(),
        1
    );
    assert_eq!(
        events.borrow().iter().filter(|kind| **kind == End).count(),
        1
    );
}

#[test]
fn fling_update_listener_takeover_leaves_new_activity_intact() {
    // A listener starting another activity mid-drive takes ownership:
    // the fling driver goes stale and drops silently at the same pump
    // — no End for the old tenure, no touch of the new one — and the
    // retained token still closes its bracket exactly once.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::{
        ActivityOrigin,
        ScrollNotificationType::{End, Start, Update, UserScroll},
    };
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let armed = std::rc::Rc::new(std::cell::Cell::new(false));
    let taken = std::rc::Rc::new(std::cell::RefCell::new(None));
    let _subscription = controller.add_listener({
        let events = events.clone();
        let armed = armed.clone();
        let taken = taken.clone();
        let controller = controller.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            if notification.kind == Update && armed.get() {
                armed.set(false);
                *taken.borrow_mut() = Some(controller.start_owned_activity(ActivityOrigin::Drag));
            }
            false
        }
    });
    let base = Instant::now();
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 50.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Move, 20);
    fling_touch(&mut tree, base, 7, Offset::new(50., 10.), Up, 30);
    // Flutter 3.41.7 scheduler/ticker.dart Ticker._tick: the first frame after release only arms
    // the clock (no Update, so the listener stays armed); the 16 ms step is the next pump.
    assert!(tree.pump_scroll_flings(base + Duration::from_millis(30), false));
    armed.set(true);
    assert!(
        !tree.pump_scroll_flings(base + Duration::from_millis(46), false),
        "stale driver retains nothing"
    );
    // The sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart
    // _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag),
    // so the bracket holds Start, the moves to y=50 and y=30 (Updates), and the fling step
    // (Update).
    assert_eq!(
        events.borrow().as_slice(),
        &[Start, UserScroll, Update, Update, Update],
        "no End from the stale driver"
    );
    assert!(!controller.begin_activity(), "newer bracket still open");
    let owned = taken.borrow_mut().take().expect("listener took over");
    assert!(owned.is_current());
    assert!(owned.finish());
    assert_eq!(
        events.borrow().as_slice(),
        &[Start, UserScroll, Update, Update, Update, End, UserScroll]
    );
}

#[test]
fn unmount_mid_fling_cancels_silently() {
    // Tearing the viewport down mid-fling ends the tenure through the
    // normal detach; the orphaned driver drops silently at the next
    // pump with no second End.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::End;
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    let ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counted = ends.clone();
    let _subscription = controller.add_listener(move |notification| {
        if notification.kind == End {
            counted.set(counted.get() + 1);
        }
        false
    });
    let base = Instant::now();
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 50.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Move, 20);
    fling_touch(&mut tree, base, 7, Offset::new(50., 10.), Up, 30);
    tree.update(root, Column::new(Vec::<Widget>::new()).into())
        .expect("unmount");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    assert_eq!(ends.get(), 1);
    assert!(!tree.pump_scroll_flings(base + Duration::from_millis(46), false));
    assert_eq!(ends.get(), 1, "orphaned driver stays silent");
}

#[test]
fn reduced_motion_settles_without_motion() {
    // Reduced motion finishes the transferred tenure in place: one End,
    // zero travel, pump idle immediately.
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_scroll::ScrollNotificationType::End;
    use std::time::{Duration, Instant};
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    let ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counted = ends.clone();
    let _subscription = controller.add_listener(move |notification| {
        if notification.kind == End {
            counted.set(counted.get() + 1);
        }
        false
    });
    let base = Instant::now();
    fling_touch(&mut tree, base, 7, Offset::new(50., 70.), Down, 0);
    fling_touch(&mut tree, base, 7, Offset::new(50., 50.), Move, 10);
    fling_touch(&mut tree, base, 7, Offset::new(50., 30.), Move, 20);
    fling_touch(&mut tree, base, 7, Offset::new(50., 10.), Up, 30);
    // The sole scrollable starts at the press (Flutter 3.41.7 gestures/arena.dart
    // _tryToResolveArena; gestures/monodrag.dart acceptGesture -> _checkDrag),
    // so both moves update by 20 (offset 40).
    assert_eq!(controller.offset(), 40.);
    assert!(!tree.pump_scroll_flings(base + Duration::from_millis(46), true));
    assert_eq!(ends.get(), 1);
    assert_eq!(controller.offset(), 40.);
}

#[test]
fn dropping_tree_with_open_activity_stays_silent_and_reusable() {
    // Teardown policy: dropping the tree releases ownership and clears
    // the open activity with no End notification — then the retained
    // controller remounts and drives normally.
    let controller = ScrollController::new();
    let ends = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counted = ends.clone();
    let _subscription = controller.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End {
            counted.set(counted.get() + 1);
        }
        false
    });
    {
        let mut tree = WidgetTree::new();
        mount_tight(
            &mut tree,
            sized_viewport(controller.clone(), 200., 100., 300.),
            200.,
            100.,
        );
        assert!(controller.begin_activity());
    }
    assert_eq!(ends.get(), 0, "teardown emits no End");
    assert_eq!(controller.metric_owner(), None);
    assert!(controller.begin_activity());
    assert!(controller.end_activity());
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        sized_viewport(controller.clone(), 200., 150., 500.),
        200.,
        150.,
    );
    assert_eq!(controller.max_offset(), 350.);
    assert!(controller.jump_to(100.));
}

#[test]
fn sliver_unmount_ends_open_activity() {
    // Same through a sliver viewport render kind.
    let controller = ScrollController::new();
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let mut tree = WidgetTree::new();
    let slivers: Widget = CustomScrollView::new(slivers(3))
        .controller(controller.clone())
        .into();
    // Column leaves non-flex children unbounded along its main axis.
    let bounded = Widget::from(SizedBox::new().height(200.).child(slivers));
    let root = mount_tight(&mut tree, Column::new(vec![bounded]).into(), 200., 200.);
    assert!(controller.begin_activity());
    tree.update(root, Column::new(Vec::<Widget>::new()).into())
        .expect("unmount");
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let kinds: Vec<_> = events
        .borrow()
        .iter()
        .map(|kind| format!("{kind:?}"))
        .collect();
    assert!(
        kinds.ends_with(&["Start".to_owned(), "End".to_owned()]),
        "unmount ends the open activity: {kinds:?}"
    );
    assert!(controller.begin_activity());
    assert!(controller.end_activity());
}

#[test]
fn cross_tree_duplicate_attachment_is_rejected() {
    // Two trees, one controller, different geometry: the second tree's
    // viewport fails naming the owning tree (arena indices may overlap
    // across trees, so the tree id carries identity). The legitimate
    // owner's metrics, offset, and activity stay exactly intact, and the
    // rejected tree recovers with its own controller.
    let controller = ScrollController::new();
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let mut tree1 = WidgetTree::new();
    let mut tree2 = WidgetTree::new();
    assert_ne!(tree1.tree_id(), tree2.tree_id());
    mount_tight(
        &mut tree1,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    // Mount defers attachment: only layout claims.
    let root2 = tree2
        .mount(Column::new(vec![sized_viewport(controller.clone(), 200., 150., 500.)]).into())
        .expect("mount defers attachment");
    assert!(controller.jump_to(150.));
    assert!(controller.begin_activity());
    // Re-layout: tree1 converges (same pair reclaims); tree2 fails naming
    // tree1 as the owner with no element (foreign elements are opaque).
    tree1
        .layout(Constraints::tight(Size::new(200., 100.)))
        .expect("owner re-layout converges");
    let error = tree2
        .layout(Constraints::tight(Size::new(200., 150.)))
        .unwrap_err();
    let kids = tree2.children(root2).expect("viewports").to_vec();
    let attempted = tree2.children(kids[0]).expect("viewport")[0];
    match error {
        TreeError::DuplicateScrollAttachment {
            owner_tree,
            owner,
            attempted: got,
        } => {
            assert_eq!(owner_tree, tree1.tree_id());
            assert_eq!(owner, None);
            assert_eq!(got, attempted);
        }
        other => panic!("unexpected failure: {other:?}"),
    }
    // Legitimate owner untouched: metrics, offset, and activity.
    assert_eq!(controller.content_extent(), 300.);
    assert_eq!(controller.viewport_extent(), 100.);
    assert_eq!(controller.max_offset(), 200.);
    assert_eq!(controller.offset(), 150.);
    assert!(!controller.begin_activity(), "still active, not disturbed");
    assert!(controller.end_activity());
    let framed: Vec<incular_scroll::ScrollNotificationType> = events
        .borrow()
        .iter()
        .copied()
        .filter(|kind| {
            matches!(
                kind,
                incular_scroll::ScrollNotificationType::Start
                    | incular_scroll::ScrollNotificationType::End
            )
        })
        .collect();
    assert_eq!(
        framed.as_slice(),
        // The jump to 150 brackets itself first (Flutter 3.41.7
        // widgets/scroll_position_with_single_context.dart jumpTo: didStartScroll, then
        // didEndScroll), then the one balanced activity around the rejection.
        &[
            incular_scroll::ScrollNotificationType::Start,
            incular_scroll::ScrollNotificationType::End,
            incular_scroll::ScrollNotificationType::Start,
            incular_scroll::ScrollNotificationType::End,
        ],
        "the jump's bracket, then exactly one balanced activity around the rejection"
    );
    // The rejected tree recovers with its own controller.
    let other = ScrollController::new();
    tree2
        .update(
            root2,
            Column::new(vec![sized_viewport(other.clone(), 200., 150., 500.)]).into(),
        )
        .expect("update");
    tree2
        .layout(Constraints::tight(Size::new(200., 150.)))
        .expect("layout");
    assert_eq!(other.max_offset(), 350.);
}

#[test]
fn replacement_detaches_the_old_tenure_activity() {
    // Viewport-tenure policy: an open activity belongs to the viewport
    // driving the controller. Replacing the controller ends the old
    // tenure with `End` — after the new attachment commits — instead of
    // stranding its flag to brick the handle's next tenure. The incoming
    // tenure starts fresh, and the replaced-away handle reattaches
    // cleanly elsewhere with its metrics intact.
    let old = ScrollController::new();
    let new = ScrollController::new();
    let log_old = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let log_new = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut subscriptions = Vec::new();
    for (controller, log) in [(&old, &log_old), (&new, &log_new)] {
        let log = log.clone();
        subscriptions.push(controller.add_listener(move |notification| {
            log.borrow_mut().push(notification.kind);
            false
        }));
    }
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(old.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert_eq!(old.max_offset(), 200.);
    assert!(old.begin_activity());
    tree.update(
        root,
        Column::new(vec![sized_viewport(new.clone(), 200., 100., 500.)]).into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    assert_eq!(new.content_extent(), 500.);
    assert_eq!(new.max_offset(), 400.);
    // Ownership moved; the old handle is free with metrics intact.
    assert_eq!(old.metric_owner(), None);
    assert_eq!(new.metric_owner(), Some(tree.tree_id()));
    assert_eq!(old.content_extent(), 300.);
    assert_eq!(old.max_offset(), 200.);
    // The transfer closed the old tenure: its only End is accounted for
    // here, so a further end finds nothing and a fresh begin succeeds.
    assert!(!old.end_activity());
    assert!(old.begin_activity());
    assert!(old.end_activity());
    // The new tenure starts fresh.
    assert!(new.begin_activity());
    use incular_scroll::ScrollNotificationType::{End, Start};
    let framed =
        |log: &std::rc::Rc<std::cell::RefCell<Vec<incular_scroll::ScrollNotificationType>>>| {
            log.borrow()
                .iter()
                .copied()
                .filter(|kind| matches!(kind, Start | End))
                .collect::<Vec<_>>()
        };
    assert_eq!(framed(&log_old).as_slice(), &[Start, End, Start, End]);
    assert_eq!(framed(&log_new).as_slice(), &[Start]);
    assert!(new.end_activity());
    drop(subscriptions);
    // The replaced-away handle reattaches cleanly elsewhere.
    let mut abroad = WidgetTree::new();
    mount_tight(
        &mut abroad,
        sized_viewport(old.clone(), 200., 100., 300.),
        200.,
        100.,
    );
    assert_eq!(old.max_offset(), 200.);
    assert!(old.begin_activity());
    assert!(old.end_activity());
    // Repeated unchanged layouts stay clean and stable.
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    assert_eq!(new.max_offset(), 400.);
    assert_eq!(new.offset(), 0.);
}

#[test]
fn reentrant_attach_during_replacement_end_survives() {
    // During the transfer's End on the old controller, a listener
    // attaches it and begins a fresh tenure — no trailing cleanup
    // cancels what the listener starts.
    let old = ScrollController::new();
    let new = ScrollController::new();
    let mut tree = WidgetTree::new();
    let tree_id = tree.tree_id();
    let reattached = std::rc::Rc::new(std::cell::RefCell::new(None));
    let reattached_for_listener = reattached.clone();
    let old_for_listener = old.clone();
    let _subscription = old.add_listener(move |notification| {
        if notification.kind == incular_scroll::ScrollNotificationType::End
            && reattached_for_listener.borrow().is_none()
        {
            let handle = old_for_listener
                .try_attach(incular_scroll::MetricOwner::of_tree(tree_id))
                .expect("tenure released before End");
            assert!(old_for_listener.begin_activity());
            *reattached_for_listener.borrow_mut() = Some(handle);
        }
        false
    });
    let root = mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(old.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert!(old.begin_activity());
    tree.update(
        root,
        Column::new(vec![sized_viewport(new.clone(), 200., 100., 500.)]).into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    // The listener's tenure on the old controller is live and open;
    // the new controller drives the viewport with no activity yet.
    let handle = reattached
        .borrow_mut()
        .take()
        .expect("listener attached during transfer End");
    assert_eq!(old.metric_owner(), Some(tree_id));
    assert_eq!(old.attachment_id(), Some(handle.id()));
    assert!(!old.begin_activity());
    assert_eq!(new.metric_owner(), Some(tree_id));
    assert!(new.begin_activity());
    assert!(new.end_activity());
    drop(_subscription);
    assert!(handle.release());
    assert!(old.end_activity());
    assert_eq!(old.metric_owner(), None);
}

#[test]
fn failed_replacement_preserves_owner_against_local_conflict() {
    // Acquire-before-release, local shape:
    // 1. Viewport A owns X with an active activity; viewport B owns Y.
    // 2. Replace A's controller with Y. 3. The layout fails. 4. A still
    // owns X: attachment identity, owner, activity, and metrics all
    // unchanged — offsets alone would not prove ownership. 5. A third
    // tree attempting X is rejected by the live owner. 6. Repair resumes
    // normal operation, and same-controller updates disturb nothing.
    let owned = ScrollController::new();
    let rival = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        Column::new(vec![
            sized_viewport(owned.clone(), 200., 100., 300.),
            sized_viewport(rival.clone(), 200., 100., 500.),
        ])
        .into(),
        200.,
        300.,
    );
    assert!(owned.jump_to(30.));
    assert!(owned.begin_activity());
    let attachment = owned.attachment_id().expect("A owns X");
    assert_eq!(owned.metric_owner(), Some(tree.tree_id()));
    tree.update(
        root,
        Column::new(vec![
            sized_viewport(rival.clone(), 200., 100., 300.),
            sized_viewport(rival.clone(), 200., 100., 500.),
        ])
        .into(),
    )
    .expect("update");
    let error = tree
        .layout(Constraints::tight(Size::new(200., 300.)))
        .unwrap_err();
    let kids = tree.children(root).expect("viewports").to_vec();
    let viewport_of =
        |sized: incular_widgets::internal::ElementId| tree.children(sized).expect("viewport")[0];
    match error {
        TreeError::DuplicateScrollAttachment {
            owner_tree,
            owner,
            attempted,
        } => {
            assert_eq!(owner_tree, tree.tree_id());
            assert_eq!(owner, Some(viewport_of(kids[1])));
            assert_eq!(attempted, viewport_of(kids[0]));
        }
        other => panic!("unexpected failure: {other:?}"),
    }
    assert_eq!(owned.attachment_id(), Some(attachment));
    assert_eq!(owned.metric_owner(), Some(tree.tree_id()));
    assert!(!owned.begin_activity());
    assert_eq!(owned.offset(), 30.);
    assert_eq!(owned.content_extent(), 300.);
    assert_eq!(owned.max_offset(), 200.);
    let mut probe = WidgetTree::new();
    probe
        .mount(sized_viewport(owned.clone(), 200., 100., 300.))
        .expect("mount defers attachment");
    match probe
        .layout(Constraints::tight(Size::new(200., 100.)))
        .unwrap_err()
    {
        TreeError::DuplicateScrollAttachment {
            owner_tree,
            owner,
            attempted: _,
        } => {
            assert_eq!(owner_tree, tree.tree_id());
            assert_eq!(owner, None);
        }
        other => panic!("unexpected failure: {other:?}"),
    }
    tree.update(
        root,
        Column::new(vec![
            sized_viewport(owned.clone(), 200., 100., 300.),
            sized_viewport(rival.clone(), 200., 100., 500.),
        ])
        .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 300.)))
        .expect("layout");
    assert_eq!(owned.attachment_id(), Some(attachment));
    assert_eq!(owned.max_offset(), 200.);
    assert!(owned.end_activity());
    assert!(owned.begin_activity());
    tree.update(
        root,
        Column::new(vec![
            sized_viewport(owned.clone(), 200., 100., 300.),
            sized_viewport(rival.clone(), 200., 100., 500.),
        ])
        .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 300.)))
        .expect("layout");
    assert_eq!(owned.attachment_id(), Some(attachment));
    assert!(!owned.begin_activity());
    assert!(owned.jump_to(60.));
    assert_eq!(owned.offset(), 60.);
    assert!(owned.end_activity());
}

#[test]
fn failed_replacement_preserves_owner_against_foreign_conflict() {
    // Acquire-before-release, foreign shape: Y is owned abroad, so the
    // failure names the foreign tree with no element. X stays fully
    // owned here, a third tree is still rejected, and the failure
    // persists on relayout until the widget changes back — then normal
    // operation resumes.
    let owned = ScrollController::new();
    let abroad = ScrollController::new();
    let mut foreign = WidgetTree::new();
    mount_tight(
        &mut foreign,
        sized_viewport(abroad.clone(), 200., 100., 500.),
        200.,
        100.,
    );
    let mut tree = WidgetTree::new();
    assert_ne!(foreign.tree_id(), tree.tree_id());
    let root = mount_tight(
        &mut tree,
        sized_viewport(owned.clone(), 200., 100., 300.),
        200.,
        100.,
    );
    assert!(owned.jump_to(30.));
    assert!(owned.begin_activity());
    let attachment = owned.attachment_id().expect("owns X");
    tree.update(root, sized_viewport(abroad.clone(), 200., 100., 300.))
        .expect("update");
    let error = tree
        .layout(Constraints::tight(Size::new(200., 100.)))
        .unwrap_err();
    match error {
        TreeError::DuplicateScrollAttachment {
            owner_tree,
            owner,
            attempted: _,
        } => {
            assert_eq!(owner_tree, foreign.tree_id());
            assert_eq!(owner, None);
        }
        other => panic!("unexpected failure: {other:?}"),
    }
    assert_eq!(owned.attachment_id(), Some(attachment));
    assert_eq!(owned.metric_owner(), Some(tree.tree_id()));
    assert!(!owned.begin_activity());
    assert_eq!(owned.offset(), 30.);
    assert_eq!(owned.max_offset(), 200.);
    let mut probe = WidgetTree::new();
    probe
        .mount(sized_viewport(owned.clone(), 200., 100., 300.))
        .expect("mount defers attachment");
    match probe
        .layout(Constraints::tight(Size::new(200., 100.)))
        .unwrap_err()
    {
        TreeError::DuplicateScrollAttachment {
            owner_tree,
            owner,
            attempted: _,
        } => {
            assert_eq!(owner_tree, tree.tree_id());
            assert_eq!(owner, None);
        }
        other => panic!("unexpected failure: {other:?}"),
    }
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect_err("still owned abroad");
    tree.update(root, sized_viewport(owned.clone(), 200., 100., 300.))
        .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    assert_eq!(owned.attachment_id(), Some(attachment));
    assert_eq!(owned.max_offset(), 200.);
    assert!(owned.end_activity());
    assert!(owned.begin_activity());
    assert!(owned.jump_to(60.));
    assert_eq!(owned.offset(), 60.);
    assert!(owned.end_activity());
}

#[test]
fn rejected_viewport_unmount_keeps_owner_activity() {
    // Only an owned lease triggers detach behavior: unmounting the
    // rejected second viewport must not end the owner's open activity,
    // disturb its metrics, or poison later layouts.
    let controller = ScrollController::new();
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Column::new(vec![
                sized_viewport(controller.clone(), 200., 100., 300.),
                sized_viewport(controller.clone(), 200., 150., 500.),
            ])
            .into(),
        )
        .expect("mount defers attachment");
    assert!(controller.begin_activity());
    tree.layout(Constraints::tight(Size::new(200., 300.)))
        .expect_err("second viewport rejected");
    // Unmount the rejected viewport: the owner's activity survives.
    tree.update(
        root,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 300.)))
        .expect("layout");
    assert!(!controller.begin_activity(), "owner activity untouched");
    assert_eq!(controller.max_offset(), 200.);
    assert!(controller.end_activity());
    use incular_scroll::ScrollNotificationType::{End, Start};
    let framed: Vec<incular_scroll::ScrollNotificationType> = events
        .borrow()
        .iter()
        .copied()
        .filter(|kind| matches!(kind, Start | End))
        .collect();
    assert_eq!(framed.as_slice(), &[Start, End]);
}

fn sized_viewport(
    controller: ScrollController,
    width: f32,
    height: f32,
    content_height: f32,
) -> Widget {
    let scrolled: Widget =
        SingleChildScrollView::new(Widget::box_(Size::new(width, content_height), Color::WHITE))
            .controller(controller)
            .into();
    SizedBox::from_dimensions(Some(width), Some(height), Some(scrolled)).into()
}

#[test]
fn replaced_controller_frees_the_old_handle() {
    // Replacement swaps the driver: the viewport follows the new
    // controller's geometry, and the old handle attaches cleanly
    // elsewhere — no record lingers.
    let old = ScrollController::new();
    let new = ScrollController::new();
    let mut tree = WidgetTree::new();
    // Stable wrappers (reconciliation matches element kinds): only the
    // controllers and contents change across updates.
    let root = mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(old.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert_eq!(old.max_offset(), 200.);
    tree.update(
        root,
        Column::new(vec![sized_viewport(new.clone(), 200., 100., 500.)]).into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    assert_eq!(new.max_offset(), 400.);
    // The old handle is free: a second viewport takes it without error.
    tree.update(
        root,
        Column::new(vec![
            sized_viewport(new.clone(), 200., 100., 500.),
            sized_viewport(old.clone(), 200., 100., 300.),
        ])
        .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 300.)))
        .expect("layout");
    assert_eq!(new.max_offset(), 400.);
    assert_eq!(old.max_offset(), 200.);
}

#[test]
fn unmount_releases_attachment_for_remount() {
    // Deterministic release: unmounting drops the claim, so the same
    // controller remounts elsewhere with the new geometry.
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert_eq!(controller.max_offset(), 200.);
    tree.update(root, Column::new(Vec::<Widget>::new()).into())
        .expect("unmount");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    tree.update(
        root,
        Column::new(vec![sized_viewport(controller.clone(), 200., 150., 500.)]).into(),
    )
    .expect("remount");
    tree.layout(Constraints::tight(Size::new(200., 150.)))
        .expect("layout");
    assert_eq!(controller.content_extent(), 500.);
    assert_eq!(controller.viewport_extent(), 150.);
    assert_eq!(controller.max_offset(), 350.);
}

#[test]
fn failed_update_preserves_attachment() {
    // A rejected update changes nothing, including the attachment map: a
    // duplicate-key failure elsewhere leaves the viewport driving, and a
    // valid retry works without spurious conflicts.
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        Column::new(vec![
            sized_viewport(controller.clone(), 200., 100., 300.),
            Widget::box_(Size::new(200., 40.), Color::WHITE),
        ])
        .into(),
        200.,
        300.,
    );
    assert_eq!(controller.max_offset(), 200.);
    tree.update(
        root,
        Column::new(vec![
            sized_viewport(controller.clone(), 200., 100., 300.),
            Widget::box_(Size::new(200., 40.), Color::WHITE).with_key(7_u64),
            Widget::box_(Size::new(200., 40.), Color::BLACK).with_key(7_u64),
        ])
        .into(),
    )
    .expect_err("duplicate keys fail before mutation");
    tree.layout(Constraints::tight(Size::new(200., 300.)))
        .expect("layout still clean");
    assert_eq!(controller.max_offset(), 200.);
    assert!(controller.jump_to(200.));
    tree.layout(Constraints::tight(Size::new(200., 300.)))
        .expect("retry works");
    assert_eq!(controller.offset(), 200.);
}

#[test]
fn scrollbar_and_app_clones_are_not_attachments() {
    // Read-only coordination never claims: a headless scrollbar sharing
    // the controller plus programmatic jumps compose with a mounted
    // viewport without conflict.
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        sized_viewport(controller.clone(), 200., 100., 300.),
        200.,
        100.,
    );
    let alias = controller.clone();
    assert!(alias.jump_to(50.));
    let bar = RawScrollbar::new(controller.clone());
    let geometry = bar.geometry(Size::new(120., 100.));
    assert!(geometry.thumb.size.height > 0.);
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    assert_eq!(controller.offset(), 50.);
    assert_eq!(alias.offset(), 50.);
}

#[test]
fn deferred_jump_applies_on_first_attached_layout() {
    // Programmatic use before attachment: the deferred request survives
    // until the first layout establishes bounds, then applies.
    let controller = ScrollController::new();
    assert!(controller.deferred_jump_to(80.));
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        sized_viewport(controller.clone(), 200., 100., 300.),
        200.,
        100.,
    );
    assert_eq!(controller.offset(), 80.);
}

#[test]
fn steady_layout_reuses_its_lease() {
    // The stored lease is the attachment: repeated layouts neither
    // re-acquire nor disturb ownership — the attachment identity stays
    // put while geometry keeps refreshing. The viewport is built from a
    // clone, proving clones configure the same attachment.
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        sized_viewport(controller.clone(), 200., 100., 300.),
        200.,
        100.,
    );
    let first = controller.attachment_id().expect("attached");
    assert_eq!(controller.metric_owner(), Some(tree.tree_id()));
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("second layout");
    assert_eq!(controller.attachment_id(), Some(first));
    assert_eq!(controller.metric_owner(), Some(tree.tree_id()));
    assert_eq!(controller.max_offset(), 200.);
    // A clone observes the same live attachment without claiming.
    assert_eq!(controller.clone().attachment_id(), Some(first));
}

#[test]
fn unattached_publication_rejected_while_viewport_owns() {
    // The checked headless path refuses an owned controller with full
    // preservation, then succeeds once the viewport detaches: ownership
    // gates publication, detachment restores headless access.
    let controller = ScrollController::new();
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        move |notification| {
            events.borrow_mut().push(notification.kind);
            false
        }
    });
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        Column::new(vec![sized_viewport(controller.clone(), 200., 100., 300.)]).into(),
        200.,
        100.,
    );
    assert!(controller.jump_to(30.));
    let attachment = controller.attachment_id().expect("viewport owns");
    let revision = controller.revision();
    events.borrow_mut().clear();
    let error = controller
        .update_extents_with_physics(900., 50., ScrollPhysics::clamping())
        .unwrap_err();
    assert_eq!(error.owner_tree(), Some(tree.tree_id()));
    assert_eq!(controller.content_extent(), 300.);
    assert_eq!(controller.viewport_extent(), 100.);
    assert_eq!(controller.max_offset(), 200.);
    assert_eq!(controller.offset(), 30.);
    assert_eq!(controller.revision(), revision);
    assert_eq!(controller.attachment_id(), Some(attachment));
    assert!(events.borrow().is_empty(), "rejection emits nothing");
    tree.update(root, Column::new(Vec::<Widget>::new()).into())
        .expect("unmount");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    controller
        .update_extents_with_physics(900., 50., ScrollPhysics::clamping())
        .expect("freed controller accepts headless publication");
    assert_eq!(controller.max_offset(), 850.);
}

#[test]
fn dropped_tree_releases_attachments() {
    // Window-teardown shape: dropping the whole tree releases every
    // claim, so the app-owned controller mounts cleanly in a fresh tree.
    let controller = ScrollController::new();
    {
        let mut tree = WidgetTree::new();
        mount_tight(
            &mut tree,
            sized_viewport(controller.clone(), 200., 100., 300.),
            200.,
            100.,
        );
        assert_eq!(controller.max_offset(), 200.);
    }
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        sized_viewport(controller.clone(), 200., 150., 500.),
        200.,
        150.,
    );
    assert_eq!(controller.content_extent(), 500.);
    assert_eq!(controller.viewport_extent(), 150.);
    assert_eq!(controller.max_offset(), 350.);
}

#[test]
fn nested_scroll_view_drag_collapses_the_header_then_scrolls_the_body() {
    // Flutter 3.41.7 widgets/nested_scroll_view.dart applyUserOffset
    // (1057-1116); scenario scroll__nested_scroll_view__drag_offsets. The
    // body fills the remaining viewport (`_buildSlivers`, SliverFillRemaining).
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_widgets::{NestedScrollView, Sliver, SliverToBoxAdapter};
    let outer = ScrollController::new();
    let inner = ScrollController::new().with_nested_scope_participation(true);
    let header: Vec<Box<dyn Sliver>> = vec![Box::new(SliverToBoxAdapter::new(Widget::box_(
        Size::new(200., 50.),
        Color::WHITE,
    )))];
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        NestedScrollView::new(header, forty_px_rows(20).controller(inner.clone()))
            .controller(outer.clone())
            .into(),
        200.,
        100.,
    );
    assert_eq!(outer.max_offset(), 50., "header 50 + body 100 in 100");
    touch(&mut tree, 1, Offset::new(50., 90.), Down, 0);
    // The pair competes as one scrollable, so the first move already drives.
    touch(&mut tree, 1, Offset::new(50., 60.), Move, 16);
    assert_eq!((outer.offset(), inner.offset()), (30., 0.));
    touch(&mut tree, 1, Offset::new(50., 20.), Move, 32);
    assert_eq!((outer.offset(), inner.offset()), (50., 20.));
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    touch(&mut tree, 1, Offset::new(50., 50.), Move, 48);
    assert_eq!((outer.offset(), inner.offset()), (40., 0.));
    touch(&mut tree, 1, Offset::new(50., 50.), Up, 2_000);
}

#[test]
fn draggable_sheet_grows_under_a_drag_from_its_list() {
    // Flutter 3.41.7 widgets/draggable_scrollable_sheet.dart
    // `_DraggableScrollableSheetScrollPosition.applyUserOffset`; scenario
    // scroll__draggable_sheet__drag_extent.
    use incular_core::PointerPhase::{Down, Move, Up};
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None::<ScrollController>));
    let seen = slot.clone();
    let sheet = DraggableScrollableSheet::new(move |inner: &ScrollController| -> Widget {
        *seen.borrow_mut() = Some(inner.clone());
        forty_px_rows(20).controller(inner.clone()).into()
    })
    .extents(0.25, 1.0, 0.5);
    let controller = sheet.controller();
    let mut tree = WidgetTree::new();
    mount_tight(&mut tree, sheet.into(), 200., 400.);
    let inner = slot.borrow().clone().expect("built");
    touch(&mut tree, 1, Offset::new(50., 350.), Down, 0);
    touch(&mut tree, 1, Offset::new(50., 310.), Move, 16);
    assert_eq!(controller.size(), Some(0.6), "40 px of 400 grow the sheet");
    assert_eq!(
        inner.offset(),
        0.,
        "the list does not move while the sheet grows"
    );
    tree.layout(Constraints::tight(Size::new(200., 400.)))
        .expect("layout");
    touch(&mut tree, 1, Offset::new(50., 310.), Up, 2_000);
}
