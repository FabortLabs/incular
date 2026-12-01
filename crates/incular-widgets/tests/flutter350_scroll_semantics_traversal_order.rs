//! Mounted counterparts of Flutter's scrollable_semantics_traversal_order_test.dart.
//! The reference compares semantic trees, ignoring engine-assigned IDs and rectangles.
use incular_config::{Constraints, RuntimeEnvironment, TextDirection};
use incular_core::{Size, time::Instant};
use incular_scroll::ScrollController;
use incular_semantics::{SemanticActionKind, SemanticNode, SemanticNodeId, SemanticsTree};
use incular_widgets::{
    Column, CrossAxisAlignment, CustomScrollView, Directionality, MediaQuery, Row, Semantics,
    SingleChildScrollView, SizedBox, Sliver, SliverChildListDelegate, SliverFixedExtentList,
    SliverGrid, SliverGridDelegate, SliverList, SliverToBoxAdapter, Text, Widget,
    internal::WidgetTree,
};

const SIZE: Size = Size {
    width: 800.,
    height: 600.,
};
const ROWS: usize = 30;
const EXTENT: f32 = 200.;

#[derive(Debug, PartialEq, Eq)]
struct Branch {
    label: Option<String>,
    direction: Option<TextDirection>,
    hidden: bool,
    children: Vec<Self>,
}

impl Branch {
    fn leaf(label: String, hidden: bool) -> Self {
        Self {
            label: Some(label),
            direction: Some(TextDirection::Ltr),
            hidden,
            children: Vec::new(),
        }
    }

    fn group(children: Vec<Self>, hidden: bool) -> Self {
        Self {
            label: None,
            direction: None,
            hidden,
            children,
        }
    }

    fn inspect(tree: &SemanticsTree, id: SemanticNodeId) -> Self {
        let node = tree.node(id).expect("retained semantic child");
        assert!(node.actions.is_empty() && node.value.is_none() && node.description.is_none());
        Self {
            label: node.label.clone(),
            direction: node.label.as_ref().and(node.state.text_direction),
            hidden: node.state.hidden,
            children: node
                .children
                .iter()
                .map(|id| Self::inspect(tree, *id))
                .collect(),
        }
    }
}

fn row(index: usize) -> Widget {
    row_with_labels(format!("Item {index}a"), format!("item {index}b"))
}

fn row_with_labels(a: String, b: String) -> Widget {
    SizedBox::new()
        .height(EXTENT)
        .child(
            Row::new([
                Semantics::new(Text::new(a)).container(true),
                Semantics::new(Text::new(b)).container(true),
            ])
            .cross_axis_alignment(CrossAxisAlignment::Stretch),
        )
        .into()
}

fn view_root(view: impl Into<Widget>) -> Widget {
    Semantics::new(Directionality::new(
        TextDirection::Ltr,
        MediaQuery::new(RuntimeEnvironment::default(), view),
    ))
    .text_direction(TextDirection::Ltr)
    .into()
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(SIZE)).unwrap();
    let _ = tree.update_compositor(Instant::now()).unwrap();
    tree.update_semantics();
}

fn mounted(view: impl Into<Widget>) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(view_root(view)).unwrap();
    frame(&mut tree);
    tree
}

fn scroll_pane(tree: &WidgetTree) -> &SemanticNode {
    let mut panes = tree
        .semantics()
        .iter()
        .map(|(_, node)| node)
        .filter(|node| node.state.has_implicit_scrolling);
    let pane = panes.next().expect("scroll semantics boundary");
    assert!(panes.next().is_none(), "only one scroll boundary");
    let expected = [
        SemanticActionKind::ScrollUp,
        SemanticActionKind::ScrollDown,
        SemanticActionKind::ScrollToOffset,
    ];
    // Incular also exposes logical forwards/backwards aliases for host
    // accessibility adapters. They are not extra Flutter physical actions.
    use SemanticActionKind::{ScrollBackward, ScrollForward};
    assert!(pane.actions.contains(&ScrollForward));
    assert!(pane.actions.contains(&ScrollBackward));
    let physical = pane
        .actions
        .iter()
        .copied()
        .filter(|action| !matches!(action, ScrollForward | ScrollBackward))
        .collect::<Vec<_>>();
    assert_eq!(physical.len(), expected.len(), "{physical:?}");
    for action in expected {
        assert!(physical.contains(&action), "{physical:?}");
    }
    pane
}

fn compare(
    tree: &WidgetTree,
    children: Vec<Branch>,
    expected_length: Option<usize>,
    expected_visible_index: Option<usize>,
    expected_offset: f32,
    has_outer_pane: bool,
) {
    let pane = scroll_pane(tree);
    // Incular's forest omits Flutter's synthetic engine root. The app's
    // explicit direction boundary and each viewport pane are still retained.
    let semantics = tree.semantics();
    let [root] = semantics.roots() else {
        panic!(
            "expected one app semantics boundary: {:?}",
            semantics.roots()
        );
    };
    let direction = semantics.node(*root).unwrap();
    assert_eq!(direction.state.text_direction, Some(TextDirection::Ltr));
    assert!(direction.label.is_none() && direction.actions.is_empty());
    let [head] = direction.children.as_slice() else {
        panic!("app direction has more than one semantic child");
    };
    if has_outer_pane {
        let outer = semantics.node(*head).unwrap();
        assert!(outer.actions.is_empty() && outer.label.is_none());
        assert_eq!(outer.children, [pane.id]);
    } else {
        assert_eq!(*head, pane.id);
    }
    let metrics = pane.state.scroll_metrics.expect("scroll metrics");
    assert_eq!(metrics.offset, f64::from(expected_offset));
    // The reference only compares these fields when the fixture declares them.
    if let Some(count) = expected_length {
        assert_eq!(metrics.child_count, Some(count));
    }
    if let Some(index) = expected_visible_index {
        assert_eq!(metrics.first_visible_index, Some(index));
    }
    let actual = pane
        .children
        .iter()
        .map(|id| Branch::inspect(tree.semantics(), *id))
        .collect::<Vec<_>>();
    assert_eq!(
        actual.len(),
        children.len(),
        "retained branches: {actual:?}"
    );
    for (i, (actual, expected)) in actual.iter().zip(&children).enumerate() {
        assert_eq!(actual, expected, "traversal branch {i}");
    }
}

fn position(offset: f32) -> ScrollController {
    ScrollController::new().with_initial_scroll_offset(offset)
}

fn rows_expected(range: std::ops::RangeInclusive<usize>, indexed: bool) -> Vec<Branch> {
    range
        .flat_map(|i| {
            let hidden = !(15..=17).contains(&i);
            let labels = vec![
                Branch::leaf(format!("Item {i}a"), hidden),
                Branch::leaf(format!("item {i}b"), hidden),
            ];
            if indexed {
                vec![Branch::group(labels, hidden)]
            } else {
                labels
            }
        })
        .collect()
}

#[test]
fn indexed_sliver_list_retains_row_groups_and_an_exact_scroll_index() {
    let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(SliverList::list((0..ROWS).map(row)))];
    let view = CustomScrollView::new(slivers)
        .controller(position(3_000.))
        .semantic_child_count(ROWS);
    compare(
        &mounted(view),
        rows_expected(13..=19, true),
        Some(ROWS),
        Some(15),
        3_000.,
        true,
    );
}

#[test]
fn fixed_sliver_list_without_semantic_indexes_reads_flat_in_order() {
    let row_delegate = SliverChildListDelegate::new((0..ROWS).map(row)).add_semantic_indexes(false);
    let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(SliverFixedExtentList::delegate(
        EXTENT,
        row_delegate,
    ))];
    let view = CustomScrollView::new(slivers).controller(position(3_000.));
    compare(
        &mounted(view),
        rows_expected(13..=19, false),
        None,
        None,
        3_000.,
        true,
    );
}

#[test]
fn sliver_grid_reads_in_row_major_order_through_the_cache_edges() {
    let tiles = (0..ROWS).map(|index| {
        SizedBox::new()
            .height(EXTENT)
            .child(Text::new(format!("Item {index}")))
    });
    let grid = SliverGrid::list(
        SliverGridDelegate::fixed_cross_axis_count(2).cross_axis_spacing(400.),
        tiles,
    );
    let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(grid)];
    let view = CustomScrollView::new(slivers).controller(position(1_600.));
    let expected = (12..=25)
        .map(|index| Branch::leaf(format!("Item {index}"), !(16..=21).contains(&index)))
        .collect();
    compare(&mounted(view), expected, None, None, 1_600., true);
}

#[test]
fn individual_slivers_read_cached_children_in_document_order() {
    let slivers: Vec<Box<dyn Sliver>> = (0..ROWS)
        .map(|i| Box::new(SliverToBoxAdapter::new(row(i))) as Box<dyn Sliver>)
        .collect();
    let view = CustomScrollView::new(slivers).controller(position(3_000.));
    compare(
        &mounted(view),
        rows_expected(13..=19, false),
        None,
        None,
        3_000.,
        true,
    );
}

#[test]
fn single_child_scroller_keeps_all_labels_but_only_exposes_visible_rows() {
    let view =
        SingleChildScrollView::new(Column::new((0..ROWS).map(row))).controller(position(3_000.));
    compare(
        &mounted(view),
        rows_expected(0..=29, false),
        None,
        None,
        3_000.,
        false,
    );
}

#[test]
fn a_keyed_viewport_center_reads_negative_cached_slivers_before_zero() {
    use incular_widgets::{Scrollable, Viewport};
    let view = Scrollable::new(|controller| {
        let slivers = (-15..15)
            .map(|item| {
                let sliver = SliverToBoxAdapter::new(row_with_labels(
                    format!("{item}a"),
                    format!("{item}b"),
                ))
                .with_key(format!("sliver-{item}").as_str());
                Box::new(sliver) as Box<dyn Sliver>
            })
            .collect::<Vec<_>>();
        Viewport::new(slivers)
            .controller(controller.clone())
            .center_key("sliver-0")
    });
    let expected = (-2..=4)
        .flat_map(|item| {
            let hidden = !(0..=2).contains(&item);
            [
                Branch::leaf(format!("{item}a"), hidden),
                Branch::leaf(format!("{item}b"), hidden),
            ]
        })
        .collect();
    compare(&mounted(view), expected, None, None, 0., true);
}

#[test]
fn an_index_moves_between_a_leaf_and_its_multi_boundary_owner_after_rebuild() {
    let scene = |second: bool| {
        let mut contents = vec![Semantics::new(Text::new("first")).container(true)];
        if second {
            contents.push(Semantics::new(Text::new("second")).container(true));
        }
        let item = SizedBox::new().height(EXTENT).child(Row::new(contents));
        let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(SliverList::list([item]))];
        CustomScrollView::new(slivers).semantic_child_count(1)
    };

    let mut tree = mounted(scene(false));
    let root = tree.root().unwrap();
    for multiple in [false, true, false, true] {
        tree.update(root, view_root(scene(multiple))).unwrap();
        frame(&mut tree);
        let first = tree
            .semantics()
            .iter()
            .find(|(_, node)| node.label.as_deref() == Some("first"))
            .expect("the first label is still mounted")
            .1;
        assert_eq!(first.state.item_index, (!multiple).then_some(0));
        let indexed: Vec<_> = tree
            .semantics()
            .iter()
            .filter(|(_, node)| node.state.item_index == Some(0))
            .map(|(_, node)| node)
            .collect();
        assert_eq!(indexed.len(), 1, "only one node owns a row's index");
        let owner = indexed[0];
        if multiple {
            let labels: Vec<_> = owner
                .children
                .iter()
                .map(|id| {
                    let child = tree.semantics().node(*id).unwrap();
                    assert_eq!(child.state.item_index, None);
                    child.label.as_deref().unwrap()
                })
                .collect();
            assert_eq!(labels, ["first", "second"]);
        } else {
            assert_eq!(owner.label.as_deref(), Some("first"));
            assert!(owner.children.is_empty());
            assert!(
                !tree
                    .semantics()
                    .iter()
                    .any(|(_, node)| node.label.as_deref() == Some("second"))
            );
        }
    }
}
