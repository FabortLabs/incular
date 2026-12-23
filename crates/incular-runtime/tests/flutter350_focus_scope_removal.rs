use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    Column, Focus, FocusNode, FocusScope, FocusScopeNode, GlobalKey, SizedBox, Widget,
};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(320., 220.)))
        .unwrap();
}

fn leaf(node: &FocusNode, autofocus: bool) -> Focus {
    Focus::new(SizedBox::square(20.))
        .node(node.clone())
        .autofocus(autofocus)
}

fn removal(pinned: bool) {
    let [root, scope_a, scope_b] = std::array::from_fn(|_| FocusScopeNode::new());
    let [a, b] = std::array::from_fn(|_| FocusNode::new());
    let [key_a, key_b, scope_key_a, scope_key_b] = std::array::from_fn(|_| GlobalKey::new());
    let content = |include_a, autofocus_b| {
        let make = |node: &FocusNode, scope: &FocusScopeNode, key, scope_key, autofocus| {
            let child = Widget::from(leaf(node, autofocus)).with_key(key);
            let widget = Widget::from(FocusScope::new(child).node(scope.clone()));
            if pinned {
                widget.with_key(scope_key)
            } else {
                widget
            }
        };
        let mut children = Vec::new();
        if include_a {
            children.push(make(&a, &scope_a, key_a, scope_key_a, false));
        }
        children.push(make(&b, &scope_b, key_b, scope_key_b, autofocus_b));
        FocusScope::new(Column::new(children)).node(root.clone())
    };
    let mut runtime = Runtime::new(content(true, false).into()).unwrap();
    frame(&mut runtime);
    assert!(scope_b.request_focus(&b));
    frame(&mut runtime);
    assert!(scope_a.request_focus(&a));
    frame(&mut runtime);
    assert!(root.set_first_focus(&scope_b));
    assert!(root.set_first_focus(&scope_a));
    frame(&mut runtime);
    assert!(scope_a.is_first_focus());
    assert!(a.has_primary_focus());
    assert!(!b.has_focus());

    let root_id = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root_id, content(false, true).into())
        .unwrap();
    frame(&mut runtime);
    assert!(!a.has_focus());
    assert!(b.has_primary_focus());
    assert!(scope_b.is_first_focus());
}

#[test]
fn surviving_scope_receives_focus_when_the_globally_keyed_active_scope_is_removed() {
    removal(true);
}

#[test]
fn surviving_scope_receives_focus_when_the_unkeyed_active_scope_is_removed() {
    removal(false);
}

#[test]
fn a_focused_keyed_editor_moved_into_layout_keeps_selection_and_composing_range() {
    use incular_config::TextDirection;
    use incular_text::{ComposingRange, TextEditingController, TextSelection};
    use incular_widgets::{EditableText, LayoutBuilder};

    let key = GlobalKey::new();
    let node = FocusNode::new();
    let controller = TextEditingController::with_text("abcd");
    let editor = Widget::from(
        EditableText::new(controller.clone())
            .focus_node(node.clone())
            .text_direction(TextDirection::Ltr),
    )
    .with_key(key);
    let mut runtime = Runtime::new(Column::new([editor.clone()]).into()).unwrap();
    node.request_focus();
    frame(&mut runtime);
    let original = runtime.focused_element().unwrap();
    controller.set_selection(TextSelection::new(1, 3));
    controller.set_composing(Some(ComposingRange::new(1, 3)));

    let builder = LayoutBuilder::new(move |_, _| editor.clone());
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, Column::new([Widget::from(builder)]).into())
        .unwrap();
    frame(&mut runtime);
    assert_eq!(runtime.focused_element(), Some(original));
    assert!(node.has_primary_focus());
    assert_eq!(controller.selection(), TextSelection::new(1, 3));
    assert_eq!(controller.composing(), Some(ComposingRange::new(1, 3)));
}

#[test]
fn a_global_key_moves_a_focus_node_into_and_out_of_an_inactive_branch() {
    let parent = FocusScopeNode::new();
    let child = FocusScopeNode::new();
    let node = FocusNode::new();
    let key = GlobalKey::new();
    let scope_key = GlobalKey::new();
    let branch = |state| {
        let in_scope = |widget: Widget| {
            Widget::from(FocusScope::new(widget).node(child.clone())).with_key(scope_key)
        };
        let moving = Widget::from(leaf(&node, false)).with_key(key);
        let children = match state {
            0 => vec![moving],
            1 => vec![moving, in_scope(SizedBox::shrink().into())],
            2 => vec![in_scope(moving)],
            _ => unreachable!(),
        };
        Widget::from(
            FocusScope::new(Column::new(children))
                .node(parent.clone())
                .autofocus(true),
        )
    };
    let mut runtime = Runtime::new(branch(0)).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let retained_leaf = runtime.tree().element_with_key(&key.into()).unwrap();
    assert!(parent.has_primary_focus());
    assert!(!node.has_focus());
    assert!(parent.request_focus(&node));
    frame(&mut runtime);
    assert!(node.has_primary_focus());
    assert_eq!(parent.focused_child(), Some(node.clone()));

    runtime.tree_mut().update(root, branch(1)).unwrap();
    runtime.tree_mut().refresh_hosted_scope_membership();
    let new_scope = runtime.tree().element_with_key(&scope_key.into()).unwrap();
    assert_eq!(runtime.tree().element_layout_size(new_scope), None);
    assert_eq!(
        child.scope_focus_node().parent(),
        Some(parent.scope_focus_node())
    );
    assert!(parent.set_first_focus(&child));
    assert!(child.is_first_focus());
    assert!(!child.has_primary_focus());
    assert!(node.has_primary_focus());
    frame(&mut runtime);
    assert!(child.is_first_focus() && child.has_primary_focus());
    assert!(!node.has_focus());

    runtime.schedule_update(root, branch(2)).unwrap();
    frame(&mut runtime);
    assert_eq!(
        runtime.tree().element_with_key(&key.into()),
        Some(retained_leaf)
    );
    assert_eq!(node.parent(), Some(child.scope_focus_node()));
    assert!(!node.has_focus());

    runtime.schedule_update(root, branch(0)).unwrap();
    frame(&mut runtime);
    assert_eq!(
        runtime.tree().element_with_key(&key.into()),
        Some(retained_leaf)
    );
    assert_eq!(node.parent(), Some(parent.scope_focus_node()));
    assert_eq!(child.scope_focus_node().parent(), None);
    assert!(!node.has_focus());
}

#[test]
fn removing_all_widget_focuses_clears_primary_focus_and_retained_host_links() {
    use std::{cell::RefCell, rc::Rc};

    let changes = Rc::new(RefCell::new(Vec::new()));
    let focus_key = GlobalKey::new();
    let scope = FocusScopeNode::new();
    let wrapped = {
        let changes = changes.clone();
        Focus::new(Widget::from(SizedBox::square(20.)).with_key(focus_key))
            .on_focus_change(move |focused| changes.borrow_mut().push(focused))
    };
    let view = FocusScope::new(wrapped).node(scope.clone());
    let mut runtime = Runtime::new(Column::new([Widget::from(view)]).into()).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let element = runtime.tree().element_with_key(&focus_key.into()).unwrap();
    let node = Focus::of(runtime.tree(), element, false);
    let base = scope.scope_focus_node();
    assert_eq!(base.descendants(), std::slice::from_ref(&node));
    node.request_focus();
    frame(&mut runtime);
    assert!(node.has_primary_focus());
    assert_eq!(*changes.borrow(), [true]);

    runtime
        .schedule_update(root, Column::new([Widget::from(SizedBox::shrink())]).into())
        .unwrap();
    frame(&mut runtime);
    assert!(runtime.focused_element().is_none());
    assert_eq!(runtime.tree().element_with_key(&focus_key.into()), None);
    assert!(!node.has_focus() && !scope.has_focus());
    assert_eq!(node.parent(), None);
    assert!(base.descendants().is_empty());
    assert_eq!(scope.focused_child(), None);
    assert!(runtime.tree().focus_traversal_descendants(None).is_empty());
    assert_eq!(*changes.borrow(), [true]);
}

#[test]
fn scope_autofocus_selects_the_scope_itself_when_no_leaf_explicitly_requests_it() {
    for semantics in [false, true] {
        let scope = FocusScopeNode::new();
        let leaf = FocusNode::new();
        let subtree = FocusScope::new(Focus::new(SizedBox::square(20.)).node(leaf.clone()))
            .node(scope.clone())
            .autofocus(true)
            .include_semantics(semantics);
        let mut runtime = Runtime::new(subtree.into()).unwrap();
        frame(&mut runtime);
        assert!(scope.has_primary_focus());
        assert_eq!(scope.focused_child(), None);
        assert!(!leaf.has_focus());

        leaf.request_focus();
        frame(&mut runtime);
        assert!(!scope.has_primary_focus());
        assert!(scope.has_focus());
        assert!(leaf.has_primary_focus());
        assert_eq!(scope.focused_child(), Some(leaf));
    }
}

#[test]
fn an_explicit_leaf_autofocus_wins_inside_an_autofocusing_scope() {
    let scope = FocusScopeNode::new();
    let first = FocusNode::new();
    let explicit = FocusNode::new();
    let subtree = FocusScope::new(Column::new([
        Focus::new(SizedBox::square(20.)).node(first.clone()),
        Focus::new(SizedBox::square(20.))
            .node(explicit.clone())
            .autofocus(true),
    ]))
    .node(scope.clone())
    .autofocus(true);
    let mut runtime = Runtime::new(subtree.into()).unwrap();
    frame(&mut runtime);
    assert!(!first.has_focus());
    assert!(explicit.has_primary_focus());
    assert_eq!(scope.focused_child(), Some(explicit));
}

#[test]
fn scope_autofocus_does_not_require_that_its_children_can_focus() {
    let scope = FocusScopeNode::new();
    let leaf = FocusNode::new();
    let subtree = FocusScope::new(
        Focus::new(SizedBox::square(20.))
            .node(leaf.clone())
            .autofocus(true),
    )
    .node(scope.clone())
    .descendants_are_focusable(false)
    .autofocus(true);
    let mut runtime = Runtime::new(subtree.into()).unwrap();
    frame(&mut runtime);
    assert!(scope.has_primary_focus());
    assert_eq!(scope.focused_child(), None);
    assert!(!leaf.has_focus());
}

#[test]
fn scope_autofocus_can_be_enabled_after_mount_without_stealing_a_siblings_focus() {
    for outside_is_focused in [false, true] {
        let scope = FocusScopeNode::new();
        let nested = FocusNode::new();
        let sibling = FocusNode::new();
        let scene = |autofocus| {
            Widget::from(Column::new([
                Widget::from(
                    FocusScope::new(leaf(&nested, false))
                        .node(scope.clone())
                        .autofocus(autofocus),
                ),
                Widget::from(leaf(&sibling, false)),
            ]))
        };
        let mut runtime = Runtime::new(scene(false)).unwrap();
        frame(&mut runtime);
        if outside_is_focused {
            sibling.request_focus();
            frame(&mut runtime);
            assert!(sibling.has_primary_focus());
        }
        assert!(!scope.has_focus());
        assert!(!nested.has_focus());

        let root = runtime.tree().root().unwrap();
        runtime.schedule_update(root, scene(true)).unwrap();
        frame(&mut runtime);
        assert_eq!(scope.has_primary_focus(), !outside_is_focused);
        assert!(!nested.has_focus());
        assert_eq!(sibling.has_primary_focus(), outside_is_focused);

        if outside_is_focused {
            sibling.unfocus();
            frame(&mut runtime);
            assert!(!sibling.has_primary_focus());
            runtime.schedule_update(root, scene(false)).unwrap();
            frame(&mut runtime);
            runtime.schedule_update(root, scene(true)).unwrap();
            frame(&mut runtime);
            assert!(
                !scope.has_focus(),
                "a skipped request consumes the one-shot flag"
            );
        }
    }
}

#[test]
fn a_previously_skipped_autofocus_is_reconsidered_only_after_a_keyed_move() {
    for mode in [
        "empty_destination",
        "remembered_destination",
        "unchanged_parent",
        "autofocus_disabled_during_move",
    ] {
        let a = FocusScopeNode::new();
        let b = FocusScopeNode::new();
        let a_leaf = FocusNode::new();
        let b_leaf = FocusNode::new();
        let moving = FocusNode::new();
        let key = GlobalKey::new();
        let scene = |position, autofocus| {
            let candidate = Widget::from(leaf(&moving, autofocus)).with_key(key);
            let mut left = vec![Widget::from(leaf(&a_leaf, false))];
            let mut right = vec![Widget::from(leaf(&b_leaf, false))];
            match position {
                1 => left.push(candidate),
                2 => right.push(candidate),
                _ => {}
            }
            Widget::from(Column::new([
                FocusScope::new(Column::new(left)).node(a.clone()),
                FocusScope::new(Column::new(right)).node(b.clone()),
            ]))
        };

        let mut runtime = Runtime::new(scene(0, true)).unwrap();
        frame(&mut runtime);
        if mode == "remembered_destination" {
            b_leaf.request_focus();
            frame(&mut runtime);
            assert!(b_leaf.has_primary_focus());
        }
        a_leaf.request_focus();
        frame(&mut runtime);
        assert!(a_leaf.has_primary_focus());

        let root = runtime.tree().root().unwrap();
        runtime.schedule_update(root, scene(1, true)).unwrap();
        frame(&mut runtime);
        let id = runtime.tree().element_with_key(&key.into()).unwrap();
        assert!(a_leaf.has_primary_focus());
        assert!(!moving.has_focus());

        if mode == "unchanged_parent" {
            a_leaf.unfocus();
            frame(&mut runtime);
            assert!(a.focused_child().is_none());
            runtime.schedule_update(root, scene(1, true)).unwrap();
            frame(&mut runtime);
            assert_eq!(runtime.tree().element_with_key(&key.into()), Some(id));
            assert!(!moving.has_focus());
        } else if mode == "autofocus_disabled_during_move" {
            runtime.schedule_update(root, scene(2, false)).unwrap();
            frame(&mut runtime);
            assert_eq!(runtime.tree().element_with_key(&key.into()), Some(id));
            assert!(a_leaf.has_primary_focus());
            assert!(!moving.has_focus());
            assert!(b.focused_child().is_none());
            runtime.schedule_update(root, scene(2, true)).unwrap();
            frame(&mut runtime);
            assert!(moving.has_primary_focus());
            assert_eq!(b.focused_child(), Some(moving));
        } else {
            runtime.schedule_update(root, scene(2, true)).unwrap();
            frame(&mut runtime);
            assert_eq!(runtime.tree().element_with_key(&key.into()), Some(id));
            assert_eq!(moving.parent(), Some(b.scope_focus_node()));
            let should_focus = mode == "empty_destination";
            assert_eq!(moving.has_primary_focus(), should_focus, "{mode}");
            assert_eq!(
                b.focused_child(),
                Some(if should_focus { moving } else { b_leaf })
            );
            assert_eq!(a_leaf.has_primary_focus(), !should_focus, "{mode}");
        }
    }
}

/// Flutter's `FocusAttachment.detach` hands the focus of a removed node to
/// the one focused before it in the scope, or else to the scope, so what
/// listens above the scope still hears the keyboard.
#[test]
fn the_enclosing_scope_takes_the_focus_of_a_removed_child() {
    use incular_core::{Code, KeyboardEvent, KeyboardKey};
    use incular_widgets::KeyboardListener;
    use std::{cell::Cell, rc::Rc};

    let scope = FocusScopeNode::new();
    let [first, second] = std::array::from_fn(|_| FocusNode::new());
    let keys = Rc::new(Cell::new(0));
    let scene = |count: usize| {
        let children: Vec<Widget> = [&first, &second][..count]
            .iter()
            .map(|node| leaf(node, false).into())
            .collect();
        let keys = keys.clone();
        Widget::from(
            KeyboardListener::new(FocusScope::new(Column::new(children)).node(scope.clone()))
                .on_key_event(move |_| {
                    keys.set(keys.get() + 1);
                    true
                }),
        )
    };
    let mut runtime = Runtime::new(scene(2)).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    first.request_focus();
    frame(&mut runtime);
    second.request_focus();
    frame(&mut runtime);
    assert!(second.has_primary_focus());

    let press = |runtime: &mut Runtime| {
        let key = KeyboardKey::Character("k".to_owned());
        runtime.dispatch_keyboard_event(KeyboardEvent::key_down(key.clone(), Code::KeyK));
        runtime.dispatch_keyboard_event(KeyboardEvent::key_up(key, Code::KeyK));
        keys.take()
    };
    assert_eq!(press(&mut runtime), 2);

    runtime.schedule_update(root, scene(1)).unwrap();
    frame(&mut runtime);
    assert!(first.has_primary_focus());
    assert_eq!(press(&mut runtime), 2);

    runtime.schedule_update(root, scene(0)).unwrap();
    frame(&mut runtime);
    assert!(scope.has_primary_focus());
    assert_eq!(press(&mut runtime), 2);
}
