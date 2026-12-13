//! Public mounted focus cases from Flutter 3.50.0. Incular binds external
//! nodes through Focus widgets, not Flutter's manual FocusAttachment API.

use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    Align, Alignment, Column, Focus, FocusNode, FocusScope, FocusScopeNode, SizedBox, Widget,
    internal::Key,
};
use std::{cell::Cell, rc::Rc};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .expect("lay out focus tree");
}

fn scoped_slot(child: impl Into<Widget>) -> Widget {
    FocusScope::new(Align::new(Alignment::CENTER, child)).into()
}

#[test]
fn unattached_focus_request_waits_for_host_attachment() {
    let child = FocusNode::new();
    let grants = Rc::new(Cell::new(0));
    let _watch = child.observe({
        let node = child.clone();
        let grants = grants.clone();
        move || {
            if node.has_primary_focus() {
                grants.set(grants.get() + 1);
            }
        }
    });
    child.request_focus();
    let primary_before_scope = child.has_primary_focus();

    let scope = FocusScopeNode::new();
    let scoped = |child: Widget| -> Widget {
        FocusScope::new(Align::new(Alignment::CENTER, child))
            .node(scope.clone())
            .into()
    };
    let mut runtime = Runtime::new(scoped(SizedBox::shrink().into())).expect("mount empty scope");
    let mut unrelated = Runtime::new(SizedBox::shrink().into()).expect("mount unrelated view");
    for _ in 0..2 {
        frame(&mut runtime);
        frame(&mut unrelated);
        assert_eq!(scope.focused_child(), None);
        assert_eq!(runtime.focused_element(), None);
        assert_eq!(unrelated.focused_element(), None);
        assert!(!child.has_primary_focus());
        assert!(child.has_pending_focus_request());
        assert_eq!(grants.get(), 0);
    }
    let primary_before_child_mount = child.has_primary_focus();

    let root = runtime.tree().root().expect("stable scope slot");
    let key = Key::from("pending focus");
    let focus =
        Widget::from(Focus::new(SizedBox::shrink()).node(child.clone())).with_key(key.clone());
    runtime
        .tree_mut()
        .update(root, scoped(focus))
        .expect("mount requested node");
    assert!(!child.has_primary_focus());
    assert_eq!(grants.get(), 0);
    frame(&mut unrelated);
    assert!(!child.has_primary_focus());
    frame(&mut runtime);
    let target = runtime
        .tree()
        .element_with_key(&key)
        .expect("focus element mounted");

    assert_eq!(
        (
            primary_before_scope,
            primary_before_child_mount,
            child.has_primary_focus(),
            runtime.focused_element() == Some(target),
        ),
        (false, false, true, true),
        "only a mounted focus target can become primary"
    );
    assert_eq!(scope.focused_child(), Some(child.clone()));
    assert!(!child.has_pending_focus_request());
    assert_eq!(grants.get(), 1);
    runtime.tree().verify_invariants().unwrap();
}

#[test]
fn replacement_autofocus_works_after_focused_child_is_detached() {
    let original = FocusNode::new();
    let replacement = FocusNode::new();
    let focus = |node: &FocusNode| {
        Focus::new(SizedBox::shrink())
            .node(node.clone())
            .autofocus(true)
    };
    let mut runtime = Runtime::new(scoped_slot(focus(&original))).expect("mount original");
    frame(&mut runtime);
    assert!(original.has_primary_focus());
    let old_target = runtime.focused_element().expect("initial autofocus");

    let root = runtime.tree().root().expect("stable scope slot");
    // Insert a sized wrapper so the previous Focus element really unmounts.
    let key = Key::from("replacement focus");
    let new_focus = Widget::from(focus(&replacement)).with_key(key.clone());
    runtime
        .tree_mut()
        .update(
            root,
            scoped_slot(SizedBox::new().width(100.).height(100.).child(new_focus)),
        )
        .expect("replace original");
    frame(&mut runtime);
    assert!(!runtime.tree().element_exists(old_target));
    assert!(!original.has_primary_focus());
    let target = runtime
        .tree()
        .element_with_key(&key)
        .expect("replacement element mounted");

    assert_eq!(
        (
            replacement.has_primary_focus(),
            runtime.focused_element() == Some(target)
        ),
        (true, true),
        "newly mounted autofocus target takes focus after the old target is removed"
    );
}

#[test]
fn surviving_autofocus_is_not_replayed_when_a_different_node_detaches() {
    let first = FocusNode::new();
    let other = FocusNode::new();
    let scope = FocusScopeNode::new();
    let nodes = |show_first| {
        let mut children = Vec::new();
        if show_first {
            children.push(
                Widget::from(
                    Focus::new(SizedBox::shrink())
                        .node(first.clone())
                        .autofocus(true),
                )
                .with_key(Key::from("first")),
            );
        }
        children.push(
            Widget::from(
                Focus::new(SizedBox::shrink())
                    .node(other.clone())
                    .autofocus(true),
            )
            .with_key(Key::from("other")),
        );
        FocusScope::new(Align::new(Alignment::CENTER, Column::new(children)))
            .node(scope.clone())
            .into()
    };
    let mut runtime = Runtime::new(nodes(true)).unwrap();
    frame(&mut runtime);
    assert!(first.has_primary_focus());
    assert!(!other.has_primary_focus());
    let other_id = runtime
        .tree()
        .element_with_key(&Key::from("other"))
        .unwrap();
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, nodes(false)).unwrap();
    frame(&mut runtime);
    assert_eq!(
        runtime.tree().element_with_key(&Key::from("other")),
        Some(other_id)
    );
    assert!(!other.has_primary_focus());
    // Flutter parks focus on the live scope, not on the surviving child.
    // The outer descriptor is not necessarily the actual focus element.
    let focused = runtime.focused_element().expect("live scope anchor");
    assert_eq!(
        runtime.tree().focus_node_at(focused),
        Some(scope.scope_focus_node())
    );
    assert!(scope.has_primary_focus());
}

#[test]
fn first_mounted_autofocus_candidate_wins() {
    let nodes: [FocusNode; 3] = std::array::from_fn(|_| FocusNode::new());
    let children = nodes.iter().map(|node| {
        Focus::new(SizedBox::shrink())
            .node(node.clone())
            .autofocus(true)
    });
    let mut runtime = Runtime::new(Column::new(children).into()).expect("mount three candidates");
    frame(&mut runtime);

    assert_eq!(
        nodes.each_ref().map(FocusNode::has_primary_focus),
        [true, false, false]
    );
}

#[test]
fn unfocusable_mounted_node_ignores_request_and_does_not_notify() {
    let node = FocusNode::new();
    let focus = Focus::new(SizedBox::shrink())
        .node(node.clone())
        .can_request_focus(false);
    let mut runtime = Runtime::new(focus.into()).expect("mount unfocusable node");
    frame(&mut runtime);
    assert!(!node.can_request_focus());
    let calls = Rc::new(Cell::new(0));
    let notified = Rc::clone(&calls);
    let _subscription = node.observe(move || notified.set(notified.get() + 1));

    node.request_focus();
    frame(&mut runtime);
    assert!(!node.has_focus());
    assert_eq!(runtime.focused_element(), None);
    assert_eq!(calls.get(), 0);
}

#[test]
fn global_key_reparenting_keeps_active_or_queued_focus_and_updates_ancestors() {
    use incular_widgets::{Directionality, GlobalKey, TextDirection};

    for focus_before_move in [false, true] {
        let child = FocusNode::new();
        let left = FocusNode::new();
        let right = FocusNode::new();
        let global = GlobalKey::new();
        let scene = |left_side| {
            let keyed =
                Widget::from(Focus::new(SizedBox::shrink()).node(child.clone())).with_key(global);
            let slot = |node: &FocusNode, contains_child| {
                let content = if contains_child {
                    keyed.clone()
                } else {
                    SizedBox::shrink().into()
                };
                FocusScope::new(Focus::new(content).node(node.clone()))
            };
            Directionality::new(
                TextDirection::Ltr,
                Column::new([
                    Widget::from(slot(&left, left_side)),
                    slot(&right, !left_side).into(),
                ]),
            )
            .into()
        };

        let mut runtime = Runtime::new(scene(true)).unwrap();
        frame(&mut runtime);
        let original = runtime.tree().element_with_key(&global.into()).unwrap();
        child.request_focus();
        if focus_before_move {
            frame(&mut runtime);
            assert!(child.has_primary_focus() && left.has_focus());
        }

        runtime
            .schedule_update(runtime.tree().root().unwrap(), scene(false))
            .unwrap();
        frame(&mut runtime);
        assert_eq!(
            runtime.tree().element_with_key(&global.into()),
            Some(original)
        );
        assert_eq!(runtime.focused_element(), Some(original));
        assert!(child.has_primary_focus());
        assert!(right.has_focus() && !right.has_primary_focus());
        assert!(!left.has_focus());
    }
}
