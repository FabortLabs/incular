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
        Err(TreeError::DuplicateGlobalKey { key: actual, .. }) if actual == key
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

fn duplicate_declarations(key: GlobalKey) -> Widget {
    use incular_config::TextDirection;
    let first = Widget::from(Container::new().child(child(ChildKind::Box, key))).with_key(1u64);
    let second =
        Widget::from(Container::new().child(child(ChildKind::Placeholder, key))).with_key(2u64);
    Stack::new([first, second])
        .text_direction(TextDirection::Ltr)
        .into()
}

fn check_duplicate_diagnostic(error: TreeError, key: GlobalKey) {
    assert!(matches!(
        &error,
        TreeError::DuplicateGlobalKey {
            key: Key::Global(actual),
            parents: Some(parents),
        } if *actual == key && **parents == ["Container-[<1>]", "Container-[<2>]"]
    ));
    assert_eq!(
        error.to_string(),
        format!(
            concat!(
                "Multiple widgets used the same GlobalKey.\n",
                "The key [GlobalKey#{:05x} problematic] was used by multiple widgets. ",
                "The parents of those widgets were:\n",
                "- Container-[<1>]\n",
                "- Container-[<2>]\n",
                "A GlobalKey can only be specified on one widget at a time in the widget tree.",
            ),
            key.id() & 0xfffff
        )
    );
}

#[test]
fn duplicate_on_initial_mount_names_both_parents_in_declaration_order() {
    let key = GlobalKey::with_debug_label("problematic");
    let same_label = GlobalKey::with_debug_label("problematic");
    assert_ne!(key, same_label, "debug labels cannot alias identities");

    let mut tree = WidgetTree::new();
    let error = tree.mount(duplicate_declarations(key)).unwrap_err();
    check_duplicate_diagnostic(error, key);
    assert_eq!(tree.element_count(), 0);
    assert_eq!(tree.global_key_count(), 0);
    assert!(
        tree.mount(
            Stack::new([
                child(ChildKind::Box, key),
                child(ChildKind::Box, same_label)
            ])
            .into()
        )
        .is_ok()
    );
}

#[test]
fn duplicate_on_type_changing_update_names_both_parents_and_keeps_the_old_owner() {
    let global = GlobalKey::with_debug_label("problematic");
    let key = Key::Global(global);
    let initial = Stack::new([
        Widget::from(Container::new()).with_key(1u64),
        Widget::from(Container::new()).with_key(2u64),
        Widget::from(Container::new()).with_key(global),
    ]);
    let mut tree = WidgetTree::new();
    let root = tree.mount(initial.into()).unwrap();
    layout(&mut tree);
    let owner = tree.element_with_key(&key).unwrap();
    let render = tree.render_id(owner);
    let children = tree.children(root).unwrap().to_vec();
    let count = tree.element_count();

    let error = tree
        .update(root, duplicate_declarations(global))
        .unwrap_err();
    check_duplicate_diagnostic(error, global);
    check_old_tree(&mut tree, root, &key, owner, &children, count);
    assert_eq!(tree.render_id(owner), render);
}

#[test]
fn duplicate_siblings_report_the_incoming_stack_and_preserve_the_existing_child() {
    use ChildKind::*;
    use incular_config::{Alignment, Clip, StackFit, TextDirection};

    let global = GlobalKey::with_debug_label("problematic");
    let key = Key::Global(global);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Stack::new([child(Container, global)])
                .text_direction(TextDirection::Ltr)
                .into(),
        )
        .unwrap();
    layout(&mut tree);
    let owner = tree.element_with_key(&key).unwrap();
    let render = tree.render_id(owner);
    let children = tree.children(root).unwrap().to_vec();
    let count = tree.element_count();
    for kind in [Box, Container] {
        let rejected = Stack::new([child(kind, global), child(Placeholder, global)])
            .text_direction(TextDirection::Ltr);
        let error = tree.update(root, rejected.into()).unwrap_err();
        assert!(matches!(
            &error,
            TreeError::DuplicateKey { key: actual, parent_description: Some(owner), .. }
                if *actual == key
                    && owner.as_ref() == "Stack(alignment: AlignmentDirectional.topStart, textDirection: ltr, fit: loose)"
        ));
        assert_eq!(
            error.to_string(),
            format!(
                concat!(
                    "Duplicate keys found.\n",
                    "If multiple keyed widgets exist as children of another widget, they must have unique keys.\n",
                    "Stack(alignment: AlignmentDirectional.topStart, textDirection: ltr, fit: loose) ",
                    "has multiple children with key [GlobalKey#{:05x} problematic].",
                ),
                global.id() & 0xfffff
            )
        );
        check_old_tree(&mut tree, root, &key, owner, &children, count);
        assert_eq!(tree.render_id(owner), render);
    }

    let custom = Stack::new([child(Box, global), child(Placeholder, global)])
        .alignment(Alignment::BOTTOM_RIGHT)
        .text_direction(TextDirection::Rtl)
        .fit(StackFit::Expand)
        .clip_behavior(Clip::AntiAlias);
    let error = tree.update(root, custom.into()).unwrap_err();
    assert!(matches!(
        error,
        TreeError::DuplicateKey { parent_description: Some(owner), .. }
            if owner.as_ref() == "Stack(alignment: Alignment.bottomRight, textDirection: rtl, fit: expand, clipBehavior: antiAlias)"
    ));
    check_old_tree(&mut tree, root, &key, owner, &children, count);
}
