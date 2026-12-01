use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Size, time::Instant};
use incular_scroll::ScrollController;
use incular_semantics::{SemanticActionKind, SemanticAnnotationFlag, SemanticNodeId};
use incular_widgets::{
    Align, CustomScrollView, Directionality, Semantics, SizedBox, Sliver,
    SliverHeaderScrollBehavior, SliverList, SliverPaintOrder, SliverPersistentHeader,
    SliverToBoxAdapter, Text, Viewport, Widget, internal::WidgetTree,
};

fn item(i: usize, height: f32) -> Widget {
    SizedBox::new()
        .height(height)
        .child(Text::new(format!("Item {i}")))
        .into()
}

fn mount(
    slivers: Vec<Box<dyn Sliver>>,
    controller: &ScrollController,
    reverse: bool,
) -> WidgetTree {
    let view: Widget = CustomScrollView::new(slivers)
        .controller(controller.clone())
        .reverse(reverse)
        .into();
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, view).into())
        .unwrap();
    tree
}

fn frame(tree: &mut WidgetTree, viewport_height: f32) {
    tree.layout(Constraints::tight(Size::new(800., viewport_height)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    tree.update_semantics();
}

fn adapters(items: usize, height: f32) -> Vec<Box<dyn Sliver>> {
    (0..items)
        .map(|i| Box::new(SliverToBoxAdapter::new(item(i, height))) as Box<dyn Sliver>)
        .collect()
}

fn mounted(items: usize, height: f32, viewport_height: f32, offset: f32) -> WidgetTree {
    let mut tree = mount(
        adapters(items, height),
        &ScrollController::new().with_initial_scroll_offset(offset),
        false,
    );
    frame(&mut tree, viewport_height);
    tree
}

fn node_parent(tree: &WidgetTree, label: &str) -> SemanticNodeId {
    let id = tree
        .semantics()
        .iter()
        .find(|(_, n)| n.label.as_deref() == Some(label))
        .unwrap()
        .0;
    tree.semantics()
        .iter()
        .find(|(_, n)| n.children.contains(&id))
        .unwrap()
        .0
}

#[test]
fn viewport_keeps_hidden_slivers_in_cache_without_exposing_other_rows() {
    let tree = mounted(30, 200., 200., 300.);
    let parent = node_parent(&tree, "Item 1");
    let pane = tree.semantics().node(parent).unwrap();
    let mut labels = pane
        .children
        .iter()
        .map(|&id| {
            let child = tree.semantics().node(id).unwrap();
            (child.label.as_deref().unwrap(), child.state.hidden)
        })
        .collect::<Vec<_>>();
    labels.sort();
    assert_eq!(
        labels,
        [
            ("Item 0", true),
            ("Item 1", false),
            ("Item 2", false),
            ("Item 3", true)
        ]
    );
    assert!(pane.state.has_implicit_scrolling);
    for action in [
        SemanticActionKind::ScrollUp,
        SemanticActionKind::ScrollDown,
        SemanticActionKind::ScrollToOffset,
    ] {
        assert!(pane.actions.contains(&action), "{:?}", pane.actions);
    }
}

#[test]
fn viewport_inverse_hit_test_semantics_children_follow_paint_order() {
    let controller = ScrollController::new();
    let scene = |order| {
        Semantics::new(Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new(adapters(5, 20.))
                .controller(controller.clone())
                .paint_order(order),
        ))
        .text_direction(TextDirection::Ltr)
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(SliverPaintOrder::FirstIsTop)).unwrap();
    for order in [
        SliverPaintOrder::FirstIsTop,
        SliverPaintOrder::LastIsTop,
        SliverPaintOrder::FirstIsTop,
    ] {
        tree.update(root, scene(order)).unwrap();
        frame(&mut tree, 600.);
        let parent = node_parent(&tree, "Item 0");
        let labels = |ids: &[SemanticNodeId]| {
            ids.iter()
                .map(|&id| tree.semantics().node(id).unwrap().label.as_deref().unwrap())
                .collect::<Vec<_>>()
        };
        let reading = ["Item 0", "Item 1", "Item 2", "Item 3", "Item 4"];
        assert_eq!(
            labels(&tree.semantics().node(parent).unwrap().children),
            reading
        );
        let mut expected = reading;
        if order == SliverPaintOrder::FirstIsTop {
            expected.reverse();
        }
        let physical = tree.semantic_inverse_hit_test_children(parent).unwrap();
        assert_eq!(labels(&physical), expected);
    }
}

fn pinned_header(label: &'static str, max_extent: f32) -> Box<dyn Sliver> {
    Box::new(
        SliverPersistentHeader::with_delegate(56., max_extent, move |_, _| {
            let text = Semantics::new(Text::new(label))
                .names_route(true)
                .header(true);
            SizedBox::expand().child(Align::new(
                Alignment::CENTER,
                Semantics::new(text)
                    .container(true)
                    .explicit_child_nodes(true),
            ))
        })
        .scroll_behavior(SliverHeaderScrollBehavior::Pinned),
    )
}

fn pinned_case(as_list: bool, reverse: bool) {
    let position = ScrollController::new().with_initial_scroll_offset(280.);
    let mut slivers = vec![pinned_header("AppBar", 100.)];
    if as_list {
        slivers.push(Box::new(SliverList::list((0..10).map(|i| item(i, 200.)))));
    } else {
        slivers.extend(adapters(10, 200.));
    }
    let mut tree = mount(slivers, &position, reverse);
    frame(&mut tree, 600.);
    assert_eq!(position.offset(), 280.);
    let parent = node_parent(&tree, "Item 1");
    let inner = tree.semantics().node(parent).unwrap();
    let rows = inner
        .children
        .iter()
        .map(|&id| {
            let child = tree.semantics().node(id).unwrap();
            (child.label.as_deref().unwrap(), child.state.hidden)
        })
        .collect::<Vec<_>>();
    let mut expected = vec![
        ("Item 0", true),
        ("Item 1", false),
        ("Item 2", false),
        ("Item 3", false),
        ("Item 4", true),
        ("Item 5", true),
    ];
    if reverse {
        expected.reverse();
    }
    assert_eq!(rows, expected, "list={as_list}, reverse={reverse}");
    assert!(inner.state.has_implicit_scrolling);
    let tagged = tree
        .semantics()
        .iter()
        .find(|(_, node)| {
            node.state
                .tags
                .contains(Viewport::exclude_from_scrolling_tag())
        })
        .expect("pinned header gets an exclude-from-scroll tag")
        .0;
    let (app_bar, app_bar_node) = tree
        .semantics()
        .iter()
        .find(|(_, node)| node.label.as_deref() == Some("AppBar"))
        .unwrap();
    assert!(!app_bar_node.state.hidden);
    assert_eq!(
        app_bar_node
            .state
            .annotation_flags
            .get(SemanticAnnotationFlag::NamesRoute),
        Some(true)
    );
    assert_eq!(
        app_bar_node
            .state
            .annotation_flags
            .get(SemanticAnnotationFlag::Header),
        Some(true)
    );
    assert!(
        tagged == app_bar
            || tree
                .semantics()
                .node(tagged)
                .unwrap()
                .children
                .contains(&app_bar)
    );
    assert!(!inner.children.contains(&tagged));
}

#[test]
fn pinned_header_covers_list_row_semantics_in_both_directions() {
    pinned_case(true, false);
    pinned_case(true, true);
}

#[test]
fn pinned_header_covers_box_sliver_semantics_in_both_directions() {
    pinned_case(false, false);
    pinned_case(false, true);
}

#[test]
fn persistent_header_stays_outside_the_scrolling_pane_through_pin_and_unpin() {
    let position = ScrollController::new();
    let title = "Semantics Test with Slivers";
    let mut tree = mount(
        vec![
            pinned_header(title, 200.),
            Box::new(SliverList::list((0..30).map(|i| item(i, 200.)))),
        ],
        &position,
        false,
    );
    for (offset, visible_count, total_count) in [(0., 2, 4), (200., 3, 5), (100., 3, 4)] {
        if offset != 0. {
            assert!(position.jump_to(offset));
        }
        frame(&mut tree, 600.);
        let pane_id = node_parent(&tree, "Item 0");
        let pane = tree.semantics().node(pane_id).unwrap();
        assert!(pane.state.has_implicit_scrolling);
        assert_eq!(
            pane.actions.contains(&SemanticActionKind::ScrollDown),
            offset != 0.
        );
        assert!(pane.actions.contains(&SemanticActionKind::ScrollUp));
        assert!(pane.actions.contains(&SemanticActionKind::ScrollToOffset));
        let rows = pane
            .children
            .iter()
            .map(|&child| {
                let row = tree.semantics().node(child).unwrap();
                (row.label.as_deref().unwrap(), row.state.hidden)
            })
            .collect::<Vec<_>>();
        let expected = (0..total_count)
            .map(|index| (format!("Item {index}"), index >= visible_count))
            .collect::<Vec<_>>();
        assert_eq!(
            rows,
            expected
                .iter()
                .map(|(label, hidden)| (label.as_str(), *hidden))
                .collect::<Vec<_>>(),
            "offset={offset}"
        );
        let (_, title_node) = tree
            .semantics()
            .iter()
            .find(|(_, node)| node.label.as_deref() == Some(title))
            .unwrap();
        assert!(!title_node.state.hidden);
        let header_group_id = node_parent(&tree, title);
        let header_group = tree.semantics().node(header_group_id).unwrap();
        assert!(
            header_group
                .state
                .tags
                .contains(Viewport::exclude_from_scrolling_tag()),
            "persistent header tag at offset={offset}"
        );
        assert!(tree.semantics().iter().any(|(_, parent)| {
            parent.children.contains(&pane_id) && parent.children.contains(&header_group_id)
        }));
    }
}

#[test]
fn centered_viewport_occludes_the_correct_side_after_crossing_center() {
    let position = ScrollController::new().with_initial_scroll_offset(280.);
    let list = |side: &'static str| {
        SliverList::list((0..10).map(|i| {
            SizedBox::new()
                .height(200.)
                .child(Text::new(format!("{side} Item {i}")))
        }))
    };
    let slivers: Vec<Box<dyn Sliver>> = vec![
        Box::new(list("Backward")),
        pinned_header("Backward app bar", 100.),
        pinned_header("Forward app bar", 100.),
        Box::new(list("Forward")),
    ];
    let view = CustomScrollView::new(slivers)
        .controller(position.clone())
        .center(2);
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, view).into())
        .unwrap();

    for (side, offset, reverse) in [("Forward", 280., false), ("Backward", -880., true)] {
        if reverse {
            assert!(position.jump_to(offset));
        }
        frame(&mut tree, 600.);
        assert_eq!(position.offset(), offset);
        let pane = tree
            .semantics()
            .node(node_parent(&tree, &format!("{side} Item 1")))
            .unwrap();
        let rows = pane
            .children
            .iter()
            .map(|&id| {
                let node = tree.semantics().node(id).unwrap();
                (node.label.clone().unwrap(), node.state.hidden)
            })
            .collect::<Vec<_>>();
        let mut expected = (0..6)
            .map(|i| (format!("{side} Item {i}"), i == 0 || i > 3))
            .collect::<Vec<_>>();
        if reverse {
            expected.reverse();
        }
        assert_eq!(rows, expected);
        let headers = tree
            .semantics()
            .iter()
            .filter_map(|(_, node)| {
                node.label
                    .as_ref()
                    .filter(|label| label.ends_with("app bar"))
                    .map(|label| (label.as_str(), node.state.hidden))
            })
            .collect::<Vec<_>>();
        assert_eq!(headers, [(format!("{side} app bar").as_str(), false)]);
    }
}
