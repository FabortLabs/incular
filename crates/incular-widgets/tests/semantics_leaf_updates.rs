//! A leaf widget updated in place rewrites its own semantic node: the long
//! child list it sits in is kept, not collected sibling by sibling, and the
//! graph matches the one a freshly mounted tree would have.

use incular_config::Constraints;
use incular_core::Size;
use incular_semantics::SemanticNodeId;
use incular_widgets::internal::WidgetTree;
use incular_widgets::{Column, Directionality, Text, TextDirection, Widget};

const ROWS: usize = 200;

fn row(index: usize, text: &str) -> Widget {
    Widget::from(Text::new(text)).with_key(format!("row {index}").as_str())
}

fn list(changed: Option<&str>) -> Widget {
    let rows = (0..ROWS).map(|index| match changed {
        Some(text) if index == 7 => row(index, text),
        _ => row(index, &format!("row {index}")),
    });
    Directionality::new(TextDirection::Ltr, Column::new(rows)).into()
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(400., 4000.)))
        .expect("layout");
    tree.try_update_semantics().expect("semantics");
}

fn mounted(widget: Widget) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(widget).expect("mount");
    frame(&mut tree);
    tree
}

/// Every label in traversal order, depth first.
fn labels(tree: &WidgetTree) -> Vec<Option<String>> {
    fn walk(tree: &WidgetTree, id: SemanticNodeId, out: &mut Vec<Option<String>>) {
        let node = tree.semantics().node(id).expect("node");
        out.push(node.label.clone());
        for &child in &node.children {
            walk(tree, child, out);
        }
    }
    let mut out = Vec::new();
    for &root in tree.semantics().roots() {
        walk(tree, root, &mut out);
    }
    out
}

/// Updates row 7 to `text` and returns the elements the next semantics
/// pass entered.
fn update_row(tree: &mut WidgetTree, text: &str) -> u64 {
    let element = tree.element_with_key(&"row 7".into()).expect("row 7");
    tree.update(element, row(7, text)).expect("update");
    let before = tree.diagnostics().semantics_visits;
    frame(tree);
    tree.diagnostics().semantics_visits - before
}

#[test]
fn a_changed_label_keeps_its_siblings() {
    let mut tree = mounted(list(None));
    let visits = update_row(&mut tree, "changed");
    assert_eq!(labels(&tree), labels(&mounted(list(Some("changed")))));
    assert!(
        visits < 10,
        "one changed label entered {visits} elements of {ROWS} rows"
    );
}

#[test]
fn an_emptied_and_restored_label_matches_a_fresh_tree() {
    let mut tree = mounted(list(None));
    update_row(&mut tree, "");
    assert_eq!(labels(&tree), labels(&mounted(list(Some("")))));
    update_row(&mut tree, "back");
    assert_eq!(labels(&tree), labels(&mounted(list(Some("back")))));
}
