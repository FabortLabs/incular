//! Duplicate global-key declarations fail without orphaning the old tree.

use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::{
    Container, GlobalKey, Placeholder, SizedBox, Stack, Widget,
    internal::{ElementId, Key, TreeError, WidgetTree},
};

#[derive(Clone, Copy, Debug)]
enum ChildKind {
    Container,
    Box,
    Placeholder,
}

fn child(kind: ChildKind, key: GlobalKey) -> Widget {
    let widget = match kind {
        ChildKind::Container => Widget::from(Container::new().width(10.).height(10.)),
        ChildKind::Box => Widget::from(SizedBox::square(10.)),
        ChildKind::Placeholder => Widget::from(Placeholder::new()),
    };
    widget.with_key(key)
}

fn parent(index: u64, child: Option<Widget>) -> Widget {
    let widget = Container::new().width(20.).height(20.);
    let widget = if let Some(child) = child {
        widget.child(child)
    } else {
        widget
    };
    Widget::from(widget).with_key(Key::Value(index))
}

fn layout(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
}

fn check_old_tree(
    tree: &mut WidgetTree,
    root: ElementId,
    key: &Key,
    owner: ElementId,
    root_children: &[ElementId],
    count: usize,
) {
    layout(tree);
    assert_eq!(tree.children(root), Some(root_children));
    assert_eq!(tree.element_with_key(key), Some(owner));
    assert_eq!(tree.element_count(), count);
}

#[test]
fn splitting_one_global_identity_across_distinct_parents_is_rejected_before_layout() {
    use ChildKind::*;
    let global = GlobalKey::new();
    let key = Key::Global(global);
    let initial = Stack::new([parent(1, None), parent(2, None), child(Container, global)]);
    let mut tree = WidgetTree::new();
    let root = tree.mount(initial.into()).unwrap();
    layout(&mut tree);
    let owner = tree.element_with_key(&key).unwrap();
    let root_children = tree.children(root).unwrap().to_vec();
    let count = tree.element_count();

    let rejected = Stack::new([
        parent(1, Some(child(Box, global))),
        parent(2, Some(child(Placeholder, global))),
    ]);
    assert!(matches!(
        tree.update(root, rejected.into()),
        Err(TreeError::DuplicateGlobalKey { key: actual }) if actual == key
    ));
    check_old_tree(&mut tree, root, &key, owner, &root_children, count);
}

#[test]
fn sibling_duplicates_are_rejected_regardless_of_which_widget_types_are_replaced() {
    use ChildKind::*;
    for (a, b) in [
        (Box, Placeholder),
        (Container, Placeholder),
        (Placeholder, Container),
        (Container, Container),
    ] {
        let global = GlobalKey::new();
        let key = Key::Global(global);
        let mut tree = WidgetTree::new();
        let root = tree
            .mount(Stack::new([child(Container, global)]).into())
            .unwrap();
        layout(&mut tree);
        let owner = tree.element_with_key(&key).unwrap();
        let root_children = tree.children(root).unwrap().to_vec();
        let count = tree.element_count();

        let result = tree.update(
            root,
            Stack::new([child(a, global), child(b, global)]).into(),
        );
        assert!(
            matches!(
                result,
                Err(TreeError::DuplicateKey { key: actual, .. }) if actual == key
            ),
            "{a:?}, {b:?}"
        );
        check_old_tree(&mut tree, root, &key, owner, &root_children, count);
    }
}
