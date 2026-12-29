//! PageView and sliver-only animated/reorderable list coverage.
//!
//! Third scrolling group: `PageView`, `SliverAnimatedList` with
//! `SliverAnimatedListController`, `SliverAnimatedGrid` with
//! `SliverAnimatedGridController`, and `SliverReorderableList` with
//! `SliverReorderController`. Offset ownership stays with the scroll
//! controllers and structure ownership with the collection controllers;
//! retained layout stays in Widgets. Drag-path reorder callbacks are
//! covered by the existing `reorderable` suite and referenced, not
//! duplicated. No second scroll engine or attachment model is added:
//! one controller across unrelated viewports stays a W5 gap.

mod common;

use common::*;
use incular_config::{Axis, Constraints};
use incular_core::{Color, Offset, Size};
use incular_scroll::ScrollPhysics;
use incular_semantics::SemanticRole;
use incular_widgets::{
    PageView, Semantics, SliverAnimatedGrid, SliverAnimatedGridController, SliverAnimatedList,
    SliverAnimatedListController, SliverGridDelegate, SliverReorderController,
    SliverReorderableList,
};
use std::time::{Duration, Instant};

fn pages() -> Vec<Widget> {
    vec![
        Widget::box_(Size::new(20., 20.), Color::WHITE),
        Widget::box_(Size::new(20., 20.), Color::BLACK),
    ]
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

fn mounted_page_viewport(
    tree: &WidgetTree,
    root: incular_widgets::internal::ElementId,
) -> incular_widgets::internal::ElementId {
    let mut stack = vec![root];
    while let Some(element) = stack.pop() {
        if matches!(
            tree.render_id(element)
                .and_then(|render| tree.render_object_kind(render)),
            Some(incular_widgets::internal::RenderKind::SliverViewport { .. })
        ) {
            return element;
        }
        stack.extend(
            tree.children(element)
                .unwrap_or_default()
                .iter()
                .rev()
                .copied(),
        );
    }
    panic!("PageView did not mount a sliver viewport");
}

fn descriptions(tree: &mut WidgetTree) -> Vec<String> {
    tree.update_semantics();
    tree.semantics()
        .iter()
        .filter_map(|(_, node)| node.description.clone())
        .collect()
}

#[test]
fn page_view_builder_defaults_match_new() {
    let mut via_builder = WidgetTree::new();
    let builder_root = mount_tight(
        &mut via_builder,
        PageView::typed_builder().children(pages()).build().into(),
        100.,
        40.,
    );
    let mut via_ctor = WidgetTree::new();
    let ctor_root = mount_tight(&mut via_ctor, PageView::new(pages()).into(), 100., 40.);
    assert_eq!(
        subtree_geometry(&via_builder, builder_root),
        subtree_geometry(&via_ctor, ctor_root)
    );
}

#[test]
fn page_view_pages_fill_viewport() {
    // Flutter 3.41.7 widgets/page_view.dart: cacheExtent is 0.0 (viewport style) unless
    // allowImplicitScrolling, so only the visible page is built at offset 0:
    // rendering/sliver_fixed_extent_list.dart targetLastIndex =
    // getMaxChildIndexForScrollOffset(0 + 100) = 0.
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        PageView::new(pages()).controller(controller.clone()).into(),
        100.,
        40.,
    );
    let kids = tree
        .children(mounted_page_viewport(&tree, root))
        .expect("pages")
        .to_vec();
    assert_eq!(kids.len(), 1);
    assert_eq!(
        tree.element_bounds(kids[0]).expect("bounds").size,
        Size::new(100., 40.)
    );
    assert_eq!(
        tree.element_bounds(kids[0]).expect("bounds").origin,
        Offset::new(0., 0.)
    );
    // The second page materializes once the viewport scrolls to it.
    assert!(controller.jump_to(100.));
    tree.layout(Constraints::tight(Size::new(100., 40.)))
        .expect("layout");
    let kids = tree
        .children(mounted_page_viewport(&tree, root))
        .expect("pages")
        .to_vec();
    assert_eq!(kids.len(), 1);
    assert_eq!(
        tree.element_bounds(kids[0]).expect("bounds").origin,
        Offset::new(0., 0.)
    );
}

#[test]
fn page_view_viewport_fraction_sizes_pages() {
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        PageView::new(pages()).viewport_fraction(0.5).into(),
        100.,
        40.,
    );
    let kids = tree
        .children(mounted_page_viewport(&tree, root))
        .expect("pages")
        .to_vec();
    assert_eq!(
        tree.element_bounds(kids[0]).expect("bounds").size,
        Size::new(50., 40.)
    );
    // Flutter 3.41 `SliverFillViewport.padEnds` (default true) insets the
    // pages by `_SliverFractionalPadding`: 100 * (1 - 0.5) / 2 = 25, so the
    // first page is centered and the second starts at 25 + 50.
    assert_eq!(
        tree.element_bounds(kids[0]).expect("bounds").origin,
        Offset::new(25., 0.)
    );
    assert_eq!(
        tree.element_bounds(kids[1]).expect("bounds").origin,
        Offset::new(75., 0.)
    );
    // Without padding the pages start at the leading edge.
    let mut flush = WidgetTree::new();
    let flush_root = mount_tight(
        &mut flush,
        PageView::new(pages())
            .viewport_fraction(0.5)
            .pad_ends(false)
            .into(),
        100.,
        40.,
    );
    let flush_kids = flush
        .children(mounted_page_viewport(&flush, flush_root))
        .expect("pages")
        .to_vec();
    assert_eq!(
        flush.element_bounds(flush_kids[0]).expect("bounds").origin,
        Offset::new(0., 0.)
    );
    assert_eq!(
        flush.element_bounds(flush_kids[1]).expect("bounds").origin,
        Offset::new(50., 0.)
    );
    // Degenerate fractions floor at 0.01 rather than collapsing.
    assert_eq!(
        PageView::new(pages())
            .viewport_fraction(0.)
            .viewport_fraction_value(),
        0.01
    );
}

#[test]
fn page_view_builder_matches_children() {
    // Flutter 3.41.7 widgets/page_view.dart cacheExtent 0.0 (viewport style): at each
    // offset the builder and children forms build the same number of pages, one visible
    // page at a time, rendering/sliver_fixed_extent_list.dart targetLastIndex.
    let builder_controller = ScrollController::new();
    let mut via_builder = WidgetTree::new();
    let builder_root = mount_tight(
        &mut via_builder,
        PageView::builder(2, |_| Widget::box_(Size::new(20., 20.), Color::WHITE))
            .controller(builder_controller.clone())
            .into(),
        100.,
        40.,
    );
    let children_controller = ScrollController::new();
    let mut via_children = WidgetTree::new();
    let children_root = mount_tight(
        &mut via_children,
        PageView::new(pages())
            .controller(children_controller.clone())
            .into(),
        100.,
        40.,
    );
    assert_eq!(
        via_builder
            .children(mounted_page_viewport(&via_builder, builder_root))
            .expect("pages")
            .len(),
        1
    );
    assert_eq!(
        via_builder
            .children(mounted_page_viewport(&via_builder, builder_root))
            .expect("pages")
            .len(),
        via_children
            .children(mounted_page_viewport(&via_children, children_root))
            .expect("pages")
            .len()
    );

    assert!(builder_controller.jump_to(100.));
    via_builder
        .layout(Constraints::tight(Size::new(100., 40.)))
        .expect("layout");
    assert!(children_controller.jump_to(100.));
    via_children
        .layout(Constraints::tight(Size::new(100., 40.)))
        .expect("layout");
    let builder_pages = via_builder
        .children(mounted_page_viewport(&via_builder, builder_root))
        .expect("pages")
        .to_vec();
    let children_pages = via_children
        .children(mounted_page_viewport(&via_children, children_root))
        .expect("pages")
        .to_vec();
    assert_eq!(builder_pages.len(), 1);
    assert_eq!(builder_pages.len(), children_pages.len());
    assert_eq!(
        via_builder
            .element_bounds(builder_pages[0])
            .expect("bounds")
            .origin,
        via_children
            .element_bounds(children_pages[0])
            .expect("bounds")
            .origin
    );
}

#[test]
fn page_view_controller_replacement_isolates_old() {
    let first = ScrollController::new();
    let second = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        PageView::new(pages()).controller(first.clone()).into(),
        100.,
        40.,
    );
    assert_eq!(first.max_offset(), 100.);
    assert!(first.jump_to(100.));
    tree.layout(Constraints::tight(Size::new(100., 40.)))
        .expect("layout");
    // Flutter cache 0: at offset 100 only page 1 is built.
    assert_eq!(
        tree.children(mounted_page_viewport(&tree, root))
            .expect("pages")
            .len(),
        1
    );

    tree.update(
        root,
        PageView::new(pages()).controller(second.clone()).into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(100., 40.)))
        .expect("layout");
    // Flutter Scrollable detaches and reattaches the same position
    // when only the controller instance changes.
    assert!(!first.has_clients());
    assert!(second.has_clients());
    assert_eq!(second.offset(), 100.);
    tree.layout(Constraints::tight(Size::new(100., 40.)))
        .expect("layout");
    // The attached controller now drives the view; the detached one must not.
    let kids = tree
        .children(mounted_page_viewport(&tree, root))
        .expect("pages")
        .to_vec();
    assert_eq!(kids.len(), 1);
    assert!(first.jump_to(0.));
    tree.layout(Constraints::tight(Size::new(100., 40.)))
        .expect("layout");
    assert_eq!(first.offset(), 0.);
    assert_eq!(second.offset(), 100.);
    assert_eq!(
        tree.children(mounted_page_viewport(&tree, root))
            .expect("pages")
            .to_vec(),
        kids
    );
    assert!(second.jump_to(0.));
    tree.layout(Constraints::tight(Size::new(100., 40.)))
        .expect("new controller drives viewport");
    assert_ne!(
        tree.children(mounted_page_viewport(&tree, root))
            .expect("pages")
            .to_vec(),
        kids
    );
}

#[test]
fn page_view_reverse_change_anchors_trailing_edge() {
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        PageView::new(pages()).controller(controller.clone()).into(),
        200.,
        40.,
    );
    // Flutter 3.41.7 widgets/page_view.dart cacheExtent 0.0: only page 0 is built at offset 0.
    let kids = tree
        .children(mounted_page_viewport(&tree, root))
        .expect("pages")
        .to_vec();
    assert_eq!(kids.len(), 1);
    assert_eq!(
        tree.element_bounds(kids[0]).expect("bounds").origin,
        Offset::new(0., 0.)
    );
    tree.update(
        root,
        PageView::new(pages())
            .reverse(true)
            .controller(controller.clone())
            .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 40.)))
        .expect("layout");
    let after = tree
        .children(mounted_page_viewport(&tree, root))
        .expect("pages")
        .to_vec();
    assert_eq!(after.len(), 1);
    // Flutter 3.41.7 widgets/page_view.dart builds Scrollable -> Viewport -> SliverFillViewport
    // with no child keys. A reverse change updates the built page in place.
    assert!(
        tree.element_exists(kids[0]),
        "reverse change keeps the built page element (Flutter updates children in place)"
    );
    // Flutter 3.41.7 rendering/viewport.dart computeAbsolutePaintOffset, AxisDirection.left:
    // x = size.width - layoutOffset - paintExtent. Page 0 at layoutOffset 0 gives
    // 200 - 0 - 200 = 0, so the offset-0 page stays at the origin. The trailing page
    // (layoutOffset 200) would sit at -200, which is outside the viewport and not built.
    assert_eq!(
        tree.element_bounds(kids[0]).expect("bounds").origin,
        Offset::new(0., 0.)
    );
    // At offset 200 the trailing page is the visible one: x = 200 - (200 - 200) - 200 = 0.
    assert!(controller.jump_to(200.));
    tree.layout(Constraints::tight(Size::new(200., 40.)))
        .expect("layout");
    let kids = tree
        .children(mounted_page_viewport(&tree, root))
        .expect("pages")
        .to_vec();
    assert_eq!(kids.len(), 1);
    assert_eq!(
        tree.element_bounds(kids[0]).expect("bounds").origin,
        Offset::new(0., 0.)
    );
}

#[test]
fn page_view_axis_change_reflows() {
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        PageView::new(pages()).controller(controller.clone()).into(),
        100.,
        40.,
    );
    // Flutter 3.41.7 widgets/page_view.dart cacheExtent 0.0: only page 0 is built at offset 0.
    let kids = tree
        .children(mounted_page_viewport(&tree, root))
        .expect("pages")
        .to_vec();
    assert_eq!(kids.len(), 1);
    assert_eq!(
        tree.element_bounds(kids[0]).expect("bounds").origin,
        Offset::new(0., 0.)
    );
    tree.update(
        root,
        PageView::new(pages())
            .scroll_direction(Axis::Vertical)
            .controller(controller.clone())
            .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(100., 40.)))
        .expect("layout");
    // Vertical pages are 40px tall: two pages give a max offset of 40.
    assert_eq!(controller.max_offset(), 40.);
    assert!(controller.jump_to(40.));
    tree.layout(Constraints::tight(Size::new(100., 40.)))
        .expect("layout");
    // Page 1 is now the visible page on the vertical axis: y = 40 - 40 = 0.
    let kids = tree
        .children(mounted_page_viewport(&tree, root))
        .expect("pages")
        .to_vec();
    assert_eq!(kids.len(), 1);
    assert_eq!(
        tree.element_bounds(kids[0]).expect("bounds").origin,
        Offset::new(0., 0.)
    );
    assert_eq!(
        tree.element_bounds(kids[0]).expect("bounds").size,
        Size::new(100., 40.)
    );
}

#[test]
fn page_view_resize_retains_offset_and_pages() {
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        PageView::new(pages()).controller(controller.clone()).into(),
        100.,
        40.,
    );
    assert!(controller.jump_to(100.));
    tree.layout(Constraints::tight(Size::new(200., 40.)))
        .expect("layout");
    // The wider viewport widens the range and pages, and the view stays on
    // the last page: Flutter's `_PagePosition` keeps page 1, at 1 x 200.
    assert_eq!(controller.offset(), 200.);
    assert_eq!(controller.max_offset(), 200.);
    let kids = tree
        .children(mounted_page_viewport(&tree, root))
        .expect("pages")
        .to_vec();
    for kid in &kids {
        assert!(tree.element_exists(*kid));
    }
    assert_eq!(
        tree.element_bounds(kids[0]).expect("bounds").size,
        Size::new(200., 40.)
    );
}

#[test]
fn page_view_snapping_settles_and_releases() {
    // Snapping pages settle a mid-page offset to the boundary while a
    // non-snapping view keeps it; the snap policy rides the viewport.
    let snapping = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = mount_tight(
        &mut tree,
        PageView::new([
            Widget::box_(Size::new(20., 20.), Color::WHITE),
            Widget::box_(Size::new(20., 20.), Color::BLACK),
            Widget::box_(Size::new(20., 20.), Color::WHITE),
        ])
        .controller(snapping.clone())
        .into(),
        100.,
        40.,
    );
    assert!(snapping.jump_to(30.));
    assert!(snapping.settle_physics(ScrollPhysics::clamping().page(), 0.));
    assert_eq!(snapping.offset(), 0.);
    let viewport = mounted_page_viewport(&tree, root);
    let render = tree.render_id(viewport).expect("render");
    assert!(matches!(
        tree.render_object_kind(render).expect("kind"),
        incular_widgets::internal::RenderKind::SliverViewport { .. }
    ));

    let plain = ScrollController::new();
    let mut tree = WidgetTree::new();
    mount_tight(
        &mut tree,
        PageView::new(pages())
            .page_snapping(false)
            .controller(plain.clone())
            .into(),
        100.,
        40.,
    );
    assert!(plain.jump_to(30.));
    assert!(!plain.settle_physics(ScrollPhysics::clamping(), 0.));
    assert_eq!(plain.offset(), 30.);
}

#[test]
fn page_view_page_identity_survives_updates() {
    let mut tree = WidgetTree::new();
    let root = mount_tight(&mut tree, PageView::new(pages()).into(), 100., 40.);
    let kids = tree
        .children(mounted_page_viewport(&tree, root))
        .expect("pages")
        .to_vec();
    assert_eq!(kids.len(), 1);
    tree.update(root, PageView::new(pages()).viewport_fraction(0.5).into())
        .expect("update");
    tree.layout(Constraints::tight(Size::new(100., 40.)))
        .expect("layout");
    // Halved pages are 50px, inset by the 25px `padEnds` padding: the
    // second page starts at 75 and is partly visible at offset 0.
    // Flutter 3.41.7 rendering/sliver_fixed_extent_list.dart targetLastIndex =
    // getMaxChildIndexForScrollOffset(100 - 25) with itemExtent 50 gives 1.
    // The page already built is resized, not rebuilt; the second page is new.
    let after = tree
        .children(mounted_page_viewport(&tree, root))
        .expect("pages")
        .to_vec();
    assert_eq!(after.len(), 2);
    assert_eq!(after[0], kids[0]);
    assert_eq!(
        tree.element_bounds(after[0]).expect("bounds").size,
        Size::new(50., 40.)
    );
    assert_eq!(
        tree.element_bounds(after[1]).expect("bounds").origin,
        Offset::new(75., 0.)
    );
}

#[test]
fn page_view_unmount_releases_pages() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(incular_widgets::ClipRect::new(PageView::new(pages())).into())
        .expect("mount");
    tree.layout(Constraints::tight(Size::new(100., 40.)))
        .expect("layout");
    let before = tree.diagnostics().elements_removed;
    tree.update(
        root,
        incular_widgets::ClipRect::new(Widget::box_(Size::new(100., 40.), Color::WHITE)).into(),
    )
    .expect("unmount");
    tree.layout(Constraints::tight(Size::new(100., 40.)))
        .expect("layout");
    assert!(tree.diagnostics().elements_removed > before);
}

#[test]
fn sliver_animated_list_controller_tracks_structure() {
    let controller = SliverAnimatedListController::new(3);
    assert_eq!(controller.item_count(), 3);
    let timed = SliverAnimatedListController::with_duration(2, Duration::from_millis(300));
    assert_eq!(timed.item_count(), 2);
    assert_eq!(timed.duration(), Duration::from_millis(300));
    let start_revision = controller.revision();
    assert!(controller.insert(1));
    assert!(controller.is_animating());
    assert_eq!(controller.item_count(), 4);
    assert!(controller.revision() > start_revision);
    assert!(controller.tick(Instant::now() + Duration::from_secs(60)));
    assert!(!controller.is_animating());
    assert!(controller.remove(0));
    assert_eq!(controller.item_count(), 4);
    assert!(controller.tick(Instant::now() + Duration::from_secs(120)));
    assert_eq!(controller.item_count(), 3);
}

#[test]
fn sliver_animated_list_insert_tick_remove_releases() {
    let controller = SliverAnimatedListController::new(3);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            CustomScrollView::new(vec![Box::new(
                SliverAnimatedList::new(3, |index| {
                    Semantics::new(Widget::box_(Size::new(80., 40.), Color::WHITE))
                        .role(SemanticRole::Group)
                        .label(["item-zero", "item-one", "item-two"][index])
                })
                .controller(controller.clone()),
            ) as Box<dyn Sliver>])
            .into(),
        )
        .expect("mount");
    tree.layout(Constraints::tight(Size::new(100., 200.)))
        .expect("layout");
    assert_eq!(tree.children(root).expect("items").len(), 3);

    let start = Instant::now();
    assert!(controller.insert_at(1, start));
    tree.layout(Constraints::tight(Size::new(100., 200.)))
        .expect("layout");
    // The incoming item mounts and animates; the count grows.
    assert_eq!(controller.item_count(), 4);
    assert_eq!(tree.children(root).expect("items").len(), 4);
    assert!(controller.tick(start + Duration::from_secs(60)));
    tree.layout(Constraints::tight(Size::new(100., 200.)))
        .expect("layout");
    assert!(!controller.is_animating());

    // Removing keeps the outgoing item mounted through its exit lifetime.
    let removed = tree.children(root).expect("items")[0];
    assert!(controller.remove_at(0, start + Duration::from_secs(60)));
    tree.layout(Constraints::tight(Size::new(100., 200.)))
        .expect("layout");
    assert_eq!(controller.item_count(), 4);
    assert!(tree.element_exists(removed));
    // Past the exit lifetime the item releases everywhere: no element,
    // no semantic node, and no hit target.
    assert!(controller.tick(start + Duration::from_secs(120)));
    tree.layout(Constraints::tight(Size::new(100., 200.)))
        .expect("layout");
    assert_eq!(controller.item_count(), 3);
    assert_eq!(tree.children(root).expect("items").len(), 3);
    assert!(!tree.element_exists(removed));
    assert!(
        !descriptions(&mut tree)
            .iter()
            .any(|description| description.contains("item-zero"))
    );
    let hit = tree
        .hit_test(Offset::new(40., 180.))
        .and_then(|render| tree.element_for_render(render));
    assert_ne!(hit, Some(removed));
}

#[test]
fn sliver_animated_list_controller_replacement_isolates_old() {
    let first = SliverAnimatedListController::new(2);
    let second = SliverAnimatedListController::new(3);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            CustomScrollView::new(vec![Box::new(
                SliverAnimatedList::new(2, |_| Widget::box_(Size::new(80., 40.), Color::WHITE))
                    .controller(first.clone()),
            ) as Box<dyn Sliver>])
            .into(),
        )
        .expect("mount");
    tree.layout(Constraints::tight(Size::new(100., 200.)))
        .expect("layout");
    assert_eq!(tree.children(root).expect("items").len(), 2);
    tree.update(
        root,
        CustomScrollView::new(vec![Box::new(
            SliverAnimatedList::new(2, |_| Widget::box_(Size::new(80., 40.), Color::WHITE))
                .controller(second.clone()),
        ) as Box<dyn Sliver>])
        .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(100., 200.)))
        .expect("layout");
    // The viewport follows the attached controller; edits through the
    // detached handle never reach it.
    assert_eq!(tree.children(root).expect("items").len(), 3);
    first.insert(0);
    tree.layout(Constraints::tight(Size::new(100., 200.)))
        .expect("layout");
    assert_eq!(first.item_count(), 3);
    assert_eq!(second.item_count(), 3);
    assert_eq!(tree.children(root).expect("items").len(), 3);
}

#[test]
fn sliver_animated_grid_insert_tick_and_replacement() {
    let controller = SliverAnimatedGridController::new(4);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            CustomScrollView::new(vec![Box::new(
                SliverAnimatedGrid::new(4, SliverGridDelegate::fixed_cross_axis_count(2), |_| {
                    Widget::box_(Size::new(80., 40.), Color::WHITE)
                })
                .controller(controller.clone()),
            ) as Box<dyn Sliver>])
            .into(),
        )
        .expect("mount");
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    assert_eq!(tree.children(root).expect("items").len(), 4);
    let start = Instant::now();
    controller.insert(0, start);
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    assert_eq!(tree.children(root).expect("items").len(), 5);
    controller.tick(start + Duration::from_secs(60));
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    assert!(!controller.is_animating());

    let replacement = SliverAnimatedGridController::new(2);
    tree.update(
        root,
        CustomScrollView::new(vec![Box::new(
            SliverAnimatedGrid::new(4, SliverGridDelegate::fixed_cross_axis_count(2), |_| {
                Widget::box_(Size::new(80., 40.), Color::WHITE)
            })
            .controller(replacement.clone()),
        ) as Box<dyn Sliver>])
        .into(),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    assert_eq!(tree.children(root).expect("items").len(), 2);
}

#[test]
fn sliver_reorder_controller_tracks_order() {
    let controller = SliverReorderController::new(4);
    assert_eq!(controller.order(), vec![0, 1, 2, 3]);
    assert_eq!(controller.item_at(2), Some(2));
    assert_eq!(controller.position_of(2), Some(2));
    let start_revision = controller.revision();
    assert!(controller.reorder(0, 2));
    assert_eq!(controller.order(), vec![1, 0, 2, 3]);
    assert_eq!(controller.item_at(0), Some(1));
    assert_eq!(controller.position_of(0), Some(1));
    assert!(controller.revision() > start_revision);
    assert!(controller.move_item(3, 0));
    assert_eq!(controller.order(), vec![3, 1, 0, 2]);
    controller.set_item_count(2);
    assert_eq!(controller.order(), vec![3, 1]);
}

#[test]
fn sliver_reorderable_list_reorder_permutes_identity() {
    let controller = SliverReorderController::new(4);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            CustomScrollView::new(vec![Box::new(
                SliverReorderableList::new(4, |item| {
                    Widget::box_(Size::new(80., 40.), Color::rgba(item as u8 * 60, 0, 0, 255))
                        .with_key(item as u64)
                })
                .controller(controller.clone()),
            ) as Box<dyn Sliver>])
            .into(),
        )
        .expect("mount");
    tree.layout(Constraints::tight(Size::new(100., 200.)))
        .expect("layout");
    let before = tree.children(root).expect("items").to_vec();
    assert_eq!(before.len(), 4);

    // Reordering permutes retained identities in place: the same element
    // set moves slots, so logical item identity — not position — owns
    // each element.
    assert!(controller.reorder(0, 2));
    tree.layout(Constraints::tight(Size::new(100., 200.)))
        .expect("layout");
    let after = tree.children(root).expect("items").to_vec();
    assert_eq!(after.len(), 4);
    let mut sorted_before = before.clone();
    let mut sorted_after = after.clone();
    sorted_before.sort();
    sorted_after.sort();
    assert_eq!(sorted_before, sorted_after);
    assert_eq!(after[0], before[1]);
    assert_eq!(after[1], before[0]);
    // Drag-path callbacks stay covered by the existing reorderable suite.
}

#[test]
fn reordered_heights_follow_items_across_drops_and_resizes() {
    let controller = SliverReorderController::new(8);
    let mut tree = WidgetTree::new();
    let height = |item: usize| 15.25 + 3.5 * item as f32;
    let list = SliverReorderableList::new(8, move |item| {
        Widget::box_(Size::new(80., height(item)), Color::WHITE).with_key(item as u64)
    })
    .controller(controller.clone());
    let root = tree
        .mount(CustomScrollView::new(vec![Box::new(list) as Box<dyn Sliver>]).into())
        .unwrap();
    let view = Constraints::tight(Size::new(100., 500.));
    tree.layout(view).unwrap();
    let original = tree.children(root).unwrap().to_vec();
    let mut check = |items: &[usize]| {
        tree.layout(view).unwrap();
        assert_eq!(controller.order(), items);
        let children = tree.children(root).unwrap();
        assert_eq!(children.len(), items.len());
        let mut top = 0.;
        for (&item, &child) in items.iter().zip(children) {
            if let Some(&before) = original.get(item) {
                assert_eq!(child, before);
            }
            let rect = tree.element_bounds(child).unwrap();
            assert_eq!(rect.origin.y, top);
            assert_eq!(rect.size.height, height(item));
            top += height(item);
        }
    };

    assert!(controller.move_item(0, 7));
    check(&[1, 2, 3, 4, 5, 6, 7, 0]);
    assert!(controller.move_item(7, 1));
    check(&[1, 0, 2, 3, 4, 5, 6, 7]);

    // Two moves before the next frame, followed by a single move.
    assert!(controller.move_item(4, 1));
    assert!(controller.move_item(7, 0));
    check(&[7, 1, 4, 0, 2, 3, 5, 6]);
    assert!(controller.reorder(0, 4));
    check(&[1, 4, 0, 7, 2, 3, 5, 6]);

    controller.set_item_count(5);
    check(&[1, 4, 0, 7, 2]);
    controller.set_item_count(7);
    assert!(controller.move_item(6, 2));
    check(&[1, 4, 9, 0, 7, 2, 8]);
    assert!(controller.move_item(2, 6));
    check(&[1, 4, 0, 7, 2, 8, 9]);
}

#[test]
fn sliver_reorderable_list_extents_and_replacement() {
    let row_key = |index: usize| incular_widgets::internal::Key::Value(850_100 + index as u64);
    let row = move |index| Widget::box_(Size::new(80., 40.), Color::WHITE).with_key(row_key(index));
    let rows = |tree: &WidgetTree| {
        (0..5)
            .filter_map(|index| tree.element_with_key(&row_key(index)))
            .collect::<Vec<_>>()
    };
    // Probe the actual rows, not the viewport children that also contain
    // the prototype measurement subtree.
    for (list, heights) in [
        (
            SliverReorderableList::new(3, row).item_extent(50.),
            [50., 50., 50.],
        ),
        (
            SliverReorderableList::new(3, row)
                .item_extent_builder(|index| 40. + index as f32 * 10.),
            [40., 50., 60.],
        ),
        (
            SliverReorderableList::new(3, row).prototype_item(
                Widget::box_(Size::new(80., 60.), Color::WHITE).with_key("prototype"),
            ),
            [60., 60., 60.],
        ),
    ] {
        let mut tree = WidgetTree::new();
        tree.mount(CustomScrollView::new(vec![Box::new(list) as Box<dyn Sliver>]).into())
            .unwrap();
        tree.layout(Constraints::tight(Size::new(100., 300.)))
            .unwrap();
        let items = rows(&tree);
        assert_eq!(items.len(), 3);
        let mut top = 0.;
        for (item, height) in items.into_iter().zip(heights) {
            let bounds = tree.element_bounds(item).unwrap();
            assert_eq!(bounds.origin.y, top);
            assert_eq!(bounds.size.height, height);
            top += height;
        }
    }
    // Controller replacement swaps the attached order source.
    let first = SliverReorderController::new(3);
    let second = SliverReorderController::new(2);
    let scene = |controller: &SliverReorderController| {
        CustomScrollView::new(vec![Box::new(
            SliverReorderableList::new(3, row).controller(controller.clone()),
        ) as Box<dyn Sliver>])
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(&first)).unwrap();
    tree.layout(Constraints::tight(Size::new(100., 300.)))
        .unwrap();
    assert_eq!(rows(&tree).len(), 3);
    tree.update(root, scene(&second)).unwrap();
    tree.layout(Constraints::tight(Size::new(100., 300.)))
        .unwrap();
    let retained = rows(&tree);
    assert_eq!(retained.len(), 2);
    first.set_item_count(5);
    tree.layout(Constraints::tight(Size::new(100., 300.)))
        .unwrap();
    assert_eq!(rows(&tree), retained);
}

#[test]
fn sliver_animated_list_builder_receives_the_item_animation() {
    // Flutter 3.41.7 widgets/animated_scroll_view.dart:899-900
    // (`AnimatedItemBuilder(context, index, animation)`): the item builder
    // sees its insertion progress and is rebuilt as it advances.
    use incular_widgets::{AnimatedItem, AnimatedItemPhase};
    let controller = SliverAnimatedListController::new(2);
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::<AnimatedItem>::new()));
    let record = seen.clone();
    let mut tree = WidgetTree::new();
    tree.mount(
        CustomScrollView::new(vec![Box::new(
            SliverAnimatedList::animated(2, move |_, item| {
                record.borrow_mut().push(item);
                Widget::box_(Size::new(80., 40.), Color::WHITE)
            })
            .controller(controller.clone()),
        ) as Box<dyn Sliver>])
        .into(),
    )
    .expect("mount");
    tree.layout(Constraints::tight(Size::new(100., 200.)))
        .expect("layout");
    assert!(
        seen.borrow()
            .iter()
            .all(|item| item.phase == AnimatedItemPhase::Stable && item.value == 1.)
    );
    let start = Instant::now();
    assert!(controller.insert_at(0, start));
    seen.borrow_mut().clear();
    tree.layout(Constraints::tight(Size::new(100., 200.)))
        .expect("layout");
    let id = seen
        .borrow()
        .iter()
        .find(|item| item.phase == AnimatedItemPhase::Incoming)
        .map(|item| item.id)
        .expect("the inserted item is built as incoming");
    assert!(controller.animation_for_id(id).is_some());
    assert!(controller.tick(start + Duration::from_millis(125)));
    seen.borrow_mut().clear();
    tree.layout(Constraints::tight(Size::new(100., 200.)))
        .expect("layout");
    let midway = seen
        .borrow()
        .iter()
        .find(|item| item.id == id)
        .copied()
        .expect("rebuilt as the animation advances");
    assert!(midway.value > 0. && midway.value < 1.);
}
