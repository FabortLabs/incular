//! A leaf widget updated in place rewrites its own semantic node: the long
//! child list it sits in is kept, not collected sibling by sibling, and the
//! graph matches the one a freshly mounted tree would have.

use incular_config::Constraints;
use incular_core::{Offset, Size};
use incular_semantics::SemanticNodeId;
use incular_widgets::internal::WidgetTree;
use incular_widgets::{
    Column, Directionality, Padding, Positioned, Semantics, SizedBox, Stack, Text, TextDirection,
    Widget,
};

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

/// Rows of nested layout wrappers, described from scratch every time.
fn wrapped_list(changed: &str, extra: bool) -> Widget {
    let label = |text: String| Text::new(text).text_direction(TextDirection::Ltr);
    let mut rows: Vec<Widget> = (0..ROWS)
        .map(|index| {
            let status = if index == 7 { changed } else { "same" };
            let mut lines: Vec<Widget> = vec![
                label(format!("row {index}")).into(),
                Padding::all(2., label(status.to_owned())).into(),
            ];
            if extra && index == 7 {
                lines.insert(1, label("extra".to_owned()).into());
            }
            Padding::all(4., Column::new(lines)).into()
        })
        .collect();
    if extra {
        rows.swap(2, 3);
    }
    Directionality::new(TextDirection::Ltr, Column::new(rows)).into()
}

#[test]
fn a_rebuilt_page_collects_only_what_changed() {
    let mut tree = mounted(wrapped_list("before", false));
    let root = tree.root().expect("root");
    let mut rebuild = |changed: &str, extra: bool| {
        tree.update(root, wrapped_list(changed, extra))
            .expect("update");
        let before = tree.diagnostics().semantics_visits;
        frame(&mut tree);
        assert_eq!(
            labels(&tree),
            labels(&mounted(wrapped_list(changed, extra)))
        );
        tree.diagnostics().semantics_visits - before
    };

    let visits = rebuild("after", false);
    assert!(
        visits < ROWS as u64 + 10,
        "one changed label entered {visits} elements, more than each row's first"
    );
    // A line that appears, a label that empties and one that comes back.
    rebuild("after", true);
    rebuild("", true);
    rebuild("again", true);
    rebuild("again", false);
}

#[test]
fn the_node_under_a_point_is_the_topmost_one_that_is_wanted() {
    let tile = |label: &str| Semantics::new(SizedBox::square(100.)).label(label.to_owned());
    let mut tree = WidgetTree::new();
    tree.mount(
        Stack::new(vec![
            Widget::from(tile("below")),
            Positioned::new(tile("above")).left(50.).top(0.).into(),
        ])
        .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(Size::new(
        400., 400.,
    )))
    .unwrap();
    tree.update_semantics();
    let at = |x, wanted: &dyn Fn(&str) -> bool| {
        let node = tree.semantic_node_at(Offset::new(x, 50.), |node| {
            node.label.as_deref().is_some_and(wanted)
        })?;
        tree.semantics().node(node)?.label.clone()
    };
    assert_eq!(at(20., &|_| true).as_deref(), Some("below"));
    assert_eq!(at(70., &|_| true).as_deref(), Some("above"));
    assert_eq!(at(70., &|label| label == "below").as_deref(), Some("below"));
    assert_eq!(at(300., &|_| true), None);
}
