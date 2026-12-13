//! Flutter's `SliverChildBuilderDelegate` and `SliverChildListDelegate`:
//! child counts, and the semantic indexes their wrappers give children.

use incular_config::{Constraints, EdgeInsets};
use incular_core::{Color, Size};
use incular_semantics::SemanticRole;
use incular_widgets::internal::WidgetTree;
use incular_widgets::{
    CustomScrollView, Directionality, GridView, IndexedSemantics, ListView, MediaQuery,
    MediaQueryData, PageController, PageView, Semantics, SizedBox, SliverChildBuilderDelegate,
    SliverChildDelegate, SliverChildListDelegate, SliverGridDelegate, SliverList, TextDirection,
    Widget,
};

fn row(index: usize) -> Widget {
    Semantics::new(Widget::box_(Size::new(100., 20.), Color::WHITE))
        .role(SemanticRole::ListItem)
        .label(format!("row {index}"))
        .into()
}

#[test]
fn a_builder_without_a_count_ends_at_the_first_missing_child() {
    let delegate = SliverChildBuilderDelegate::new(|index| (index < 7).then(|| row(index)));
    assert_eq!(delegate.estimated_child_count(), 7);
    assert!(delegate.build(6).is_some());
    assert!(delegate.build(7).is_none());
    let counted = SliverChildBuilderDelegate::new(|index| Some(row(index))).child_count(3);
    assert_eq!(counted.estimated_child_count(), 3);
    assert!(counted.build(3).is_none());
}

#[test]
fn a_list_delegate_counts_its_children() {
    let delegate = SliverChildListDelegate::new((0..4).map(row));
    assert_eq!(delegate.estimated_child_count(), 4);
    assert!(delegate.build(4).is_none());
}

/// The semantic item indexes of the rows laid out in a 100 px viewport.
fn item_indexes(list: SliverList) -> Vec<Option<usize>> {
    scene_indexes(CustomScrollView::new(vec![
        Box::new(list) as Box<dyn incular_widgets::Sliver>
    ]))
}

fn scene_indexes(scene: impl Into<Widget>) -> Vec<Option<usize>> {
    let mut tree = WidgetTree::new();
    tree.mount(scene.into()).expect("mount");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    tree.update_semantics();
    let mut indexes: Vec<(String, Option<usize>)> = tree
        .semantics()
        .iter()
        .filter(|(_, node)| node.role == SemanticRole::ListItem)
        .map(|(_, node)| {
            (
                node.label.clone().unwrap_or_default(),
                node.state.item_index,
            )
        })
        .collect();
    indexes.sort();
    indexes
        .into_iter()
        .map(|(_, index)| index)
        .take(3)
        .collect()
}

#[test]
fn semantic_indexes_follow_the_callback_and_offset() {
    let plain =
        SliverList::delegate(SliverChildBuilderDelegate::new(|i| Some(row(i))).child_count(10));
    assert_eq!(item_indexes(plain), [Some(0), Some(1), Some(2)]);
    let offset = SliverList::delegate(
        SliverChildBuilderDelegate::new(|i| Some(row(i)))
            .child_count(10)
            .semantic_index_offset(5),
    );
    assert_eq!(item_indexes(offset), [Some(5), Some(6), Some(7)]);
    // A callback can skip children, as separators are skipped in Flutter.
    let callback = SliverList::delegate(
        SliverChildBuilderDelegate::new(|i| Some(row(i)))
            .child_count(10)
            .semantic_index_callback(|_, index| index.is_multiple_of(2).then_some(index / 2)),
    );
    assert_eq!(item_indexes(callback), [Some(0), None, Some(1)]);
}

#[test]
fn disabling_generated_indexes_keeps_only_explicit_indexes() {
    let make = |index| {
        if index == 2 {
            IndexedSemantics::new(42, row(index)).into()
        } else {
            row(index)
        }
    };
    let builder = SliverList::delegate(
        SliverChildBuilderDelegate::new(move |index| Some(make(index)))
            .child_count(3)
            .add_semantic_indexes(false),
    );
    assert_eq!(item_indexes(builder), [None, None, Some(42)]);
    let list = SliverList::delegate(
        SliverChildListDelegate::new((0..3).map(make)).add_semantic_indexes(false),
    );
    assert_eq!(item_indexes(list), [None, None, Some(42)]);
}

#[test]
fn list_media_padding_does_not_restore_omitted_indexes() {
    let list = ListView::custom(
        SliverChildBuilderDelegate::new(|index| Some(row(index)))
            .child_count(3)
            .semantic_index_callback(|_, index| index.is_multiple_of(2).then_some(index / 2)),
    )
    .item_extent(20.);
    let scene = MediaQuery::new(
        MediaQueryData {
            safe_insets: EdgeInsets::all(12.),
            ..Default::default()
        },
        list,
    );
    assert_eq!(scene_indexes(scene), [Some(0), None, Some(1)]);
}

#[test]
fn builtin_lists_disable_only_generated_semantic_indexes() {
    let child = |index| {
        if index == 2 {
            IndexedSemantics::new(42, row(index)).into()
        } else {
            row(index)
        }
    };
    for list in [
        ListView::new((0..3).map(child)).add_semantic_indexes(false),
        ListView::builder(3, child).add_semantic_indexes(false),
        ListView::builder(3, move |index| Some(child(index))).add_semantic_indexes(false),
        ListView::separated(3, child, |_| SizedBox::new().height(1.)).add_semantic_indexes(false),
        ListView::typed_builder()
            .children((0..3).map(child))
            .add_semantic_indexes(false)
            .build(),
    ] {
        assert_eq!(scene_indexes(list), [None, None, Some(42)]);
    }
    assert_eq!(
        scene_indexes(ListView::new((0..3).map(row))),
        [Some(0), Some(1), Some(2)]
    );
    assert_eq!(
        scene_indexes(ListView::separated(3, row, |_| SizedBox::new().height(1.))),
        [Some(0), Some(1), Some(2)]
    );
}

#[test]
fn grid_delegate_index_policy_survives_packed_and_independent_tiles() {
    let grid = || {
        GridView::custom(
            SliverGridDelegate::fixed_cross_axis_count(2),
            SliverChildBuilderDelegate::new(|index| Some(row(index)))
                .child_count(3)
                .semantic_index_offset(7)
                .semantic_index_callback(|_, index| index.is_multiple_of(2).then_some(index / 2)),
        )
    };
    let expected = [Some(7), None, Some(8)];
    assert_eq!(scene_indexes(grid()), expected, "packed");
    assert_eq!(
        scene_indexes(grid().find_child_index_callback(|_| None)),
        expected,
        "independent"
    );
}

#[test]
fn builtin_grids_disable_only_generated_tile_indexes() {
    let child = |index| {
        if index == 2 {
            IndexedSemantics::new(42, row(index)).into()
        } else {
            row(index)
        }
    };
    let delegate = || SliverGridDelegate::fixed_cross_axis_count(2);
    let expected = [None, None, Some(42)];
    for grid in [
        GridView::new(delegate(), (0..3).map(child)).add_semantic_indexes(false),
        GridView::count(2, (0..3).map(child)).add_semantic_indexes(false),
        GridView::extent(50., (0..3).map(child)).add_semantic_indexes(false),
        GridView::builder(3, delegate(), child).add_semantic_indexes(false),
        GridView::builder(3, delegate(), child)
            .add_semantic_indexes(false)
            .find_child_index_callback(|_| None),
        GridView::custom(
            delegate(),
            SliverChildListDelegate::new((0..3).map(child)).add_semantic_indexes(false),
        ),
    ] {
        assert_eq!(scene_indexes(grid), expected);
    }
    assert_eq!(
        scene_indexes(GridView::count(2, (0..3).map(row))),
        [Some(0), Some(1), Some(2)]
    );
}

#[test]
fn mounted_grid_clears_and_restores_scroll_index_on_the_same_owner() {
    let mut tree = WidgetTree::new();
    let scene = |enabled| {
        GridView::count(2, (0..3).map(row))
            .add_semantic_indexes(enabled)
            .into()
    };
    let root = tree.mount(scene(true)).unwrap();
    let check = |tree: &mut WidgetTree, expected| {
        tree.layout(Constraints::tight(Size::new(100., 100.)))
            .unwrap();
        tree.update_semantics();
        let mut owners = tree.semantics().iter().filter_map(|(id, node)| {
            (node.role == SemanticRole::ScrollView)
                .then(|| {
                    node.state
                        .scroll_metrics
                        .as_ref()
                        .map(|metrics| (id, metrics))
                })
                .flatten()
        });
        let (id, metrics) = owners.next().expect("grid scroll owner");
        assert!(owners.next().is_none());
        assert_eq!(metrics.child_count, Some(3));
        assert_eq!(metrics.first_visible_index, expected);
        assert_eq!(
            tree.semantics()
                .iter()
                .filter(|(_, node)| node.role == SemanticRole::ListItem)
                .count(),
            3
        );
        id
    };
    let owner = check(&mut tree, Some(0));
    tree.update(root, scene(false)).unwrap();
    assert_eq!(check(&mut tree, None), owner);
    tree.update(root, scene(true)).unwrap();
    assert_eq!(check(&mut tree, Some(0)), owner);
}

#[test]
fn page_delegate_controls_the_scroll_index_through_real_page_changes() {
    let mut tree = WidgetTree::new();
    let controller = PageController::new();
    let delegate = SliverChildListDelegate::new([
        row(0),
        Widget::from(IndexedSemantics::new(42, row(1))),
        row(2),
    ])
    .add_semantic_indexes(false);
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            PageView::custom(delegate)
                .allow_implicit_scrolling(true)
                .controller(controller.clone()),
        )
        .into(),
    )
    .unwrap();
    for (page, expected) in [(0, None), (1, Some(42)), (2, None)] {
        if page != 0 {
            assert!(controller.jump_to_page(page));
        }
        tree.layout(Constraints::tight(Size::new(100., 100.)))
            .unwrap();
        tree.update_semantics();
        let scroll = tree
            .semantics()
            .iter()
            .find_map(|(_, node)| {
                (node.role == SemanticRole::ScrollView)
                    .then_some(node.state.scroll_metrics.as_ref())
                    .flatten()
            })
            .expect("page scroll owner");
        assert_eq!(scroll.offset, page as f64 * 100.);
        assert_eq!(scroll.child_count, None);
        assert_eq!(scroll.first_visible_index, expected);
        let visible: Vec<_> = tree
            .semantics()
            .iter()
            .filter_map(|(_, node)| {
                (node.role == SemanticRole::ListItem && !node.state.hidden)
                    .then_some(node.label.as_deref())
                    .flatten()
            })
            .collect();
        assert_eq!(visible, [format!("row {page}").as_str()]);
    }
}

fn scroll_metadata(view: impl Into<Widget>) -> (Option<usize>, Option<usize>) {
    let mut tree = WidgetTree::new();
    tree.mount(view.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
    tree.update_semantics();
    let metrics = tree
        .semantics()
        .iter()
        .find_map(|(_, node)| node.state.scroll_metrics)
        .expect("scroll metadata");
    (metrics.child_count, metrics.first_visible_index)
}

#[test]
fn custom_grid_does_not_announce_an_implicit_child_count() {
    let grid = GridView::custom(
        SliverGridDelegate::fixed_cross_axis_count(2),
        SliverChildListDelegate::new((0..3).map(row)),
    );
    assert_eq!(scroll_metadata(grid), (None, Some(0)));
}

#[test]
fn grid_scroll_owner_honors_explicit_and_constructor_default_counts() {
    let delegate = || SliverGridDelegate::fixed_cross_axis_count(2);
    let custom = || GridView::custom(delegate(), SliverChildListDelegate::new((0..3).map(row)));
    let unbounded =
        || GridView::builder_unbounded(delegate(), |index| (index < 3).then(|| row(index)));
    for (view, count) in [
        (GridView::count(2, (0..3).map(row)), Some(3)),
        (
            GridView::count(2, (0..3).map(row)).semantic_child_count(2),
            Some(2),
        ),
        (custom().semantic_child_count(2), Some(2)),
        (unbounded(), None),
        (unbounded().semantic_child_count(2), Some(2)),
        (
            GridView::typed_builder()
                .children((0..3).map(row))
                .semantic_child_count(2)
                .build(),
            Some(2),
        ),
    ] {
        assert_eq!(scroll_metadata(view), (count, Some(0)));
    }
}

#[test]
fn custom_list_scroll_owner_announces_only_an_explicit_count() {
    let scene = || ListView::custom(SliverChildListDelegate::new((0..3).map(row))).item_extent(20.);
    assert_eq!(scroll_metadata(scene()), (None, Some(0)));
    assert_eq!(
        scroll_metadata(scene().semantic_child_count(2)),
        (Some(2), Some(0))
    );
    assert_eq!(
        scroll_metadata(ListView::new((0..3).map(row))),
        (Some(3), Some(0))
    );
}
