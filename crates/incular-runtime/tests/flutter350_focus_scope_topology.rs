//! Mounted pairs for Flutter 3.50.0 focus_scope_test.dart:394, :611, :941, :1105.
use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    Column, Focus, FocusNode, FocusScope, FocusScopeNode, FocusTraversalGroup, GlobalKey, SizedBox,
    Widget,
};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

#[test]
fn inserting_a_parent_scope_preserves_focus_on_the_same_mounted_child() {
    let [outer, inserted, child] = std::array::from_fn(|_| FocusScopeNode::new());
    let leaf = FocusNode::new();
    let [child_key, leaf_key] = std::array::from_fn(|_| GlobalKey::new());
    let events = Rc::new(RefCell::new(Vec::new()));
    let scene = |insert_parent| {
        let log = events.clone();
        let subtree = Widget::from(
            FocusScope::new(
                Widget::from(
                    Focus::new(SizedBox::square(20.))
                        .node(leaf.clone())
                        .on_focus_change(move |value| log.borrow_mut().push(value)),
                )
                .with_key(leaf_key),
            )
            .node(child.clone()),
        )
        .with_key(child_key);
        FocusScope::new(Column::new([if insert_parent {
            FocusScope::new(subtree).node(inserted.clone()).into()
        } else {
            subtree
        }]))
        .node(outer.clone())
        .into()
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let retained_leaf = runtime.tree().element_with_key(&leaf_key.into()).unwrap();
    assert!(child.request_focus(&leaf));
    assert!(outer.set_first_focus(&child));
    frame(&mut runtime);
    assert!(leaf.has_primary_focus() && child.is_first_focus());
    assert_eq!(
        child.scope_focus_node().parent(),
        Some(outer.scope_focus_node())
    );
    assert_eq!(events.borrow().as_slice(), [true]);

    runtime.schedule_update(root, scene(true)).unwrap();
    frame(&mut runtime);
    assert_eq!(
        runtime.tree().element_with_key(&leaf_key.into()),
        Some(retained_leaf)
    );
    assert_eq!(leaf.parent(), Some(child.scope_focus_node()));
    assert_eq!(
        child.scope_focus_node().parent(),
        Some(inserted.scope_focus_node())
    );
    assert_eq!(inserted.focused_child(), Some(child.scope_focus_node()));
    assert!(leaf.has_primary_focus() && child.is_first_focus());
    assert_eq!(
        events.borrow().as_slice(),
        [true],
        "no transient blur on graft"
    );
}

#[test]
fn removing_a_branch_detaches_both_external_and_widget_owned_scopes() {
    let root_scope = FocusScopeNode::new();
    let external = FocusScopeNode::new();
    let [a, b] = std::array::from_fn(|_| FocusNode::new());
    let [inside_a, inside_b] = std::array::from_fn(|_| GlobalKey::new());
    let focus = |node: &FocusNode, key| {
        Focus::new(Widget::from(SizedBox::square(20.)).with_key(key)).node(node.clone())
    };
    let app = |with_children| {
        let body = if with_children {
            Widget::from(FocusTraversalGroup::new(Column::new([
                Widget::from(FocusScope::new(focus(&a, inside_a)).node(external.clone())),
                Widget::from(FocusScope::new(focus(&b, inside_b))),
            ])))
        } else {
            SizedBox::shrink().into()
        };
        FocusScope::new(body).node(root_scope.clone()).into()
    };
    let mut runtime = Runtime::new(app(true)).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let inside = |key: GlobalKey| runtime.tree().element_with_key(&key.into()).unwrap();
    assert_eq!(
        FocusScope::maybe_of(runtime.tree(), inside(inside_a)),
        Some(external.clone())
    );
    let owned = FocusScope::maybe_of(runtime.tree(), inside(inside_b)).unwrap();
    assert_ne!(external, owned);
    assert!(owned.request_focus(&b));
    frame(&mut runtime);
    assert!(external.request_focus(&a));
    frame(&mut runtime);
    assert!(root_scope.set_first_focus(&owned));
    assert!(root_scope.set_first_focus(&external));
    frame(&mut runtime);
    assert!(external.is_first_focus() && a.has_primary_focus());
    assert!(!b.has_focus());
    let base = root_scope.scope_focus_node();
    let descendants = base.descendants();
    for node in [
        &external.scope_focus_node(),
        &owned.scope_focus_node(),
        &a,
        &b,
    ] {
        assert!(descendants.contains(node));
    }

    runtime.schedule_update(root, app(false)).unwrap();
    frame(&mut runtime);
    assert!(base.descendants().is_empty());
    assert!(!a.has_focus() && !b.has_focus());
    for scope in [&external, &owned] {
        assert!(scope.focused_child().is_none());
        assert!(scope.scope_focus_node().parent().is_none());
    }
}

#[test]
fn requesting_the_mounted_root_scope_focuses_it_without_focusing_an_ordinary_child() {
    let root_scope = FocusScopeNode::new();
    let child = FocusNode::new();
    let key = GlobalKey::new();
    let focus =
        || Widget::from(Focus::new(SizedBox::square(20.)).node(child.clone())).with_key(key);
    let mut bare = Runtime::new(focus()).unwrap();
    frame(&mut bare);
    let bare_id = bare.tree().element_with_key(&key.into()).unwrap();
    assert!(FocusScope::maybe_of(bare.tree(), bare_id).is_none());
    // An application can mount a root scope; a raw runtime is not the
    // Flutter test binding's automatically inserted view focus scope.
    drop(bare);

    let mut runtime =
        Runtime::new(FocusScope::new(focus()).node(root_scope.clone()).into()).unwrap();
    frame(&mut runtime);
    let id = runtime.tree().element_with_key(&key.into()).unwrap();
    let scope = FocusScope::maybe_of(runtime.tree(), id).unwrap();
    assert_eq!(scope, root_scope);
    assert!(scope.request_focus_in_scope());
    frame(&mut runtime);
    assert!(root_scope.has_primary_focus());
    assert!(!child.has_focus());
}

#[test]
fn focus_lookup_stops_at_the_nearest_ancestor_and_never_selects_itself() {
    let [k1, k2, k3, k4, k5, k6] = std::array::from_fn(|_| GlobalKey::new());
    let scope = FocusScopeNode::new();
    let [outer, inner] = std::array::from_fn(|_| FocusNode::new());
    let scene = Widget::from(
        FocusScope::new(
            Widget::from(Column::new([Widget::from(
                Focus::new(
                    Widget::from(Column::new([Widget::from(
                        Focus::new(Widget::from(SizedBox::square(20.)).with_key(k6))
                            .node(inner.clone()),
                    )
                    .with_key(k5)]))
                    .with_key(k4),
                )
                .node(outer.clone()),
            )
            .with_key(k3)]))
            .with_key(k2),
        )
        .node(scope.clone()),
    )
    .with_key(k1);
    let mut runtime = Runtime::new(scene).unwrap();
    frame(&mut runtime);
    let tree = runtime.tree();
    let id = |key: GlobalKey| tree.element_with_key(&key.into()).unwrap();
    for key in [k1, k2, k3] {
        assert!(Focus::maybe_of(tree, id(key), false).is_none());
    }
    assert_eq!(
        Focus::maybe_of(tree, id(k2), true),
        Some(scope.scope_focus_node())
    );
    assert_eq!(Focus::of(tree, id(k4), false), outer);
    assert_eq!(Focus::of(tree, id(k5), false), outer);
    assert_eq!(Focus::of(tree, id(k6), false), inner);
    assert_eq!(inner.parent(), Some(outer.clone()));
    assert_eq!(outer.parent(), Some(scope.scope_focus_node()));
}
