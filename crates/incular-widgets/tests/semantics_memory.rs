//! What a semantics pass allocates for the nodes it collects and what it
//! keeps afterwards.

use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_semantics::{SemanticRole, SemanticState};
use incular_tests::alloc::{LIVE, allocations_during};
use incular_widgets::internal::{ExplicitSemantics, WidgetTree};
use incular_widgets::{Column, ScrollController, SingleChildScrollView, SizedBox, Widget};
use std::sync::atomic::Ordering::Relaxed;

const NODES: usize = 2_000;

fn labelled(widget: Widget, label: &str) -> Widget {
    let state = SemanticState {
        container: true,
        explicit_child_nodes: true,
        ..SemanticState::default()
    };
    widget.semantics(
        ExplicitSemantics::new(SemanticRole::GenericContainer)
            .label(label)
            .state(state),
    )
}

fn page(controller: &ScrollController, count: usize) -> Widget {
    let boxes = (0..count).map(|index| {
        labelled(
            Widget::box_(Size::new(100., 2.), Color::WHITE),
            &format!("item {index}"),
        )
    });
    let content = SingleChildScrollView::new(labelled(Column::new(boxes).into(), "content"))
        .controller(controller.clone());
    SizedBox::from_dimensions(Some(100.), Some(100.), Some(content)).into()
}

fn collected(widget: Widget) -> WidgetTree {
    let mut tree = laid_out(widget);
    tree.update_semantics();
    tree
}

fn laid_out(widget: Widget) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(widget).expect("mount");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    tree.update_compositor(Instant::now()).expect("compositor");
    let _ = tree.paint();
    tree
}

fn scroll_to(tree: &mut WidgetTree, controller: &ScrollController, offset: f32) {
    controller.jump_to(offset);
    tree.update_compositor(Instant::now()).expect("compositor");
    tree.update_semantics();
}

#[test]
fn nodes_that_only_move_take_a_small_part_of_a_whole_node() {
    let controller = ScrollController::new();
    let mut tree = collected(page(&controller, NODES));
    let before = LIVE.load(Relaxed);
    for offset in [20., 40., 20.] {
        scroll_to(&mut tree, &controller, offset);
    }
    let kept = LIVE.load(Relaxed) - before;
    // The buffers of a pass have room for up to twice the nodes. A slot for
    // a whole node each came to more than 1,000 bytes for every node.
    assert!(
        kept <= 200 * NODES as isize,
        "{NODES} moved nodes left {kept} bytes in the buffers"
    );
}

#[test]
fn a_new_node_takes_the_label_that_was_collected_for_it() {
    let mut calls = [0; 2];
    for (calls, count) in calls.iter_mut().zip([NODES, 2 * NODES]) {
        let mut tree = laid_out(page(&ScrollController::new(), count));
        *calls = allocations_during(|| tree.update_semantics());
        assert!(tree.semantics().len() >= count);
    }
    // One for the label and one for the list of its actions. Two copies of
    // the label, thrown away in the same pass, were two more.
    let per_node = (calls[1] - calls[0]) as f64 / NODES as f64;
    assert!(
        per_node < 2.5,
        "a new node with a label takes {per_node} allocations"
    );
}

/// Nodes that a pass adds below, between and above retained ones are the same
/// as in a tree that is collected at once.
#[test]
fn nodes_added_later_match_a_tree_collected_at_once() {
    let scene = |grown: bool| -> Widget {
        let leaf = |label: &str| labelled(SizedBox::new().height(10.).into(), label);
        let mut children = vec![leaf("first")];
        if grown {
            let pane = SingleChildScrollView::new(Column::new([leaf("in pane"), leaf("last")]));
            children.push(labelled(
                Column::new([
                    leaf("above pane"),
                    SizedBox::from_dimensions(Some(50.), Some(15.), Some(pane)).into(),
                ])
                .into(),
                "added group",
            ));
        }
        children.push(leaf("second"));
        SingleChildScrollView::new(labelled(Column::new(children).into(), "content")).into()
    };
    let describe = |tree: &WidgetTree| {
        let semantics = tree.semantics();
        let mut out = Vec::new();
        let mut pending: Vec<_> = semantics.roots().iter().rev().map(|&id| (id, 0)).collect();
        while let Some((id, depth)) = pending.pop() {
            let node = semantics.node(id).expect("a child is live");
            assert_eq!(node.id, id);
            out.push((
                depth,
                node.role,
                node.label.clone(),
                node.bounds,
                node.state.clone(),
                node.actions.clone(),
            ));
            pending.extend(node.children.iter().rev().map(|&child| (child, depth + 1)));
        }
        assert_eq!(out.len(), semantics.len());
        out
    };

    let mut tree = collected(scene(false));
    let root = tree.root().expect("mounted");
    tree.update(root, scene(true)).expect("grow");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    tree.update_semantics();
    let grown = describe(&tree);
    assert!(
        grown
            .iter()
            .any(|node| node.2.as_deref() == Some("in pane"))
    );
    assert_eq!(grown, describe(&collected(scene(true))));
}
