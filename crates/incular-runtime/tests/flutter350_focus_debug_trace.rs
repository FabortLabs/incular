//! Retained regressions for Flutter's focus tree and deferred focus diagnostics.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    Column, Directionality, Focus, FocusNode, FocusScope, FocusScopeNode, SizedBox, Widget,
};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(400., 300.)))
        .unwrap();
}

fn options(node: FocusNode) -> Focus {
    Focus::with_external_focus_node(SizedBox::square(20.), node)
}

fn debug_fixture() -> (Runtime, FocusScopeNode, FocusNode) {
    let scope = FocusScopeNode::new();
    scope
        .scope_focus_node()
        .set_debug_label(Some("parent1".into()));
    let leaf = FocusNode::new();
    leaf.set_debug_label(Some("child1".into()));
    let runtime = Runtime::new(
        FocusScope::new(FocusScope::with_external_focus_node(
            options(leaf.clone()),
            scope.clone(),
        ))
        .debug_label("Window Scope")
        .into(),
    )
    .unwrap();
    (runtime, scope, leaf)
}

#[test]
fn focus_diagnostics_without_focus_widgets_report_only_the_root_scope() {
    let mut runtime = Runtime::new(SizedBox::expand().into()).unwrap();
    frame(&mut runtime);

    let description = runtime.debug_describe_focus_tree();
    let lines = description.lines().collect::<Vec<_>>();
    assert_eq!(lines.len(), 2, "{description}");
    let id = lines[0].strip_prefix("FocusManager#").unwrap();
    assert_eq!(id.len(), 5);
    assert!(id.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let scope = lines[1]
        .strip_prefix(" └─rootScope: FocusScopeNode#")
        .and_then(|line| line.strip_suffix("(Root Focus Scope)"))
        .unwrap();
    assert_eq!(scope.len(), 5);
    assert_eq!(runtime.debug_describe_focus_tree(), description);
}

#[test]
fn disabling_trace_is_silent_without_preventing_deferred_focus() {
    let (mut runtime, scope, child) = debug_fixture();
    let calls = Rc::new(Cell::new(0));
    let updates = Rc::new(Cell::new(0));
    let _subscription = runtime.observe_primary_focus({
        let updates = updates.clone();
        move || updates.set(updates.get() + 1)
    });
    runtime.set_debug_focus_changes(Some(Rc::new({
        let calls = calls.clone();
        move |_| calls.set(calls.get() + 1)
    })));
    frame(&mut runtime);
    runtime.set_debug_focus_changes(None);
    let before = calls.get();
    child.request_focus();
    assert_eq!(updates.get(), 0);
    frame(&mut runtime);
    assert!(child.has_primary_focus());
    assert_eq!(updates.get(), 1);
    assert_eq!(calls.get(), before);

    runtime.set_debug_focus_changes(Some(Rc::new({
        let calls = calls.clone();
        move |_| calls.set(calls.get() + 1)
    })));
    scope.request_scope_focus();
    frame(&mut runtime);
    assert!(scope.scope_focus_node().has_primary_focus());
    assert_eq!(updates.get(), 2);
    assert!(calls.get() > before);
}

#[test]
fn mounted_diagnostics_report_actual_focus_change_order_and_dirty_nodes() {
    let (mut runtime, scope, child) = debug_fixture();
    frame(&mut runtime);
    let trace = Rc::new(RefCell::new(Vec::new()));
    runtime.set_debug_focus_changes(Some(Rc::new({
        let trace = trace.clone();
        move |line| trace.borrow_mut().push(line.to_owned())
    })));
    scope.request_scope_focus();
    assert!(trace.borrow().is_empty());
    frame(&mut runtime);
    {
        let log = trace.borrow();
        assert!(log[0].starts_with(
            "FOCUS: Scheduling update, current focus is null, next focus will be FocusScopeNode#"
        ));
        assert!(log[0].ends_with("(parent1)"), "{log:?}");
        assert_eq!(log[1], "FOCUS: Notified 2 dirty nodes:");
        assert!(log.last().unwrap().contains("(parent1 [PRIMARY FOCUS])"));
    }
    trace.borrow_mut().clear();
    child.request_focus();
    frame(&mut runtime);
    assert!(child.has_primary_focus());
    let log = trace.borrow();
    assert!(log[1].starts_with("FOCUS: Notified 2 dirty nodes:"));
    let dump = log.last().unwrap();
    assert!(dump.contains("(parent1 [IN FOCUS PATH])"));
    assert!(dump.contains("(child1 [PRIMARY FOCUS])"));
}

#[test]
fn diagnostics_follow_reparented_focus_topology_and_show_unlabeled_nodes() {
    let left = FocusScopeNode::new();
    left.scope_focus_node()
        .set_debug_label(Some("Scope 1".into()));
    let right = FocusScopeNode::new();
    let parent = FocusNode::new();
    parent.set_debug_label(Some("Parent 2".into()));
    let unlabeled = FocusNode::new();
    let child = FocusNode::new();
    child.set_debug_label(Some("Child 4".into()));
    let scene = Directionality::new(
        TextDirection::Ltr,
        Column::new([
            Widget::from(FocusScope::with_external_focus_node(
                Column::new([
                    options(unlabeled.clone()),
                    options(child.clone()).parent_node(parent.clone()),
                ]),
                left.clone(),
            )),
            FocusScope::with_external_focus_node(options(parent.clone()), right.clone()).into(),
        ]),
    );
    let mut runtime = Runtime::new(scene.into()).unwrap();
    frame(&mut runtime);
    child.request_focus();
    frame(&mut runtime);
    let text = runtime.debug_describe_focus_tree();
    assert!(child.has_primary_focus());
    assert_eq!(child.parent(), Some(parent.clone()));
    for snippet in [
        "primaryFocus: FocusNode#",
        "primaryFocusCreator:",
        "(Root Focus Scope [IN FOCUS PATH])",
        "(Scope 1)",
        "(Parent 2 [IN FOCUS PATH])",
        "(Child 4 [PRIMARY FOCUS])",
        "focusedChildren:",
    ] {
        assert!(text.contains(snippet), "{snippet}: {text}");
    }
    let unlabeled = unlabeled.to_string_short();
    let right = right.scope_focus_node().to_string_short();
    let left = left.scope_focus_node().to_string_short();
    let ids = [left.as_str(), unlabeled.as_str(), right.as_str()];
    let positions = ids.map(|id| {
        text.lines()
            .position(|line| line.contains("Child ") && line.ends_with(id))
            .unwrap()
    });
    assert!(
        positions[0] < positions[1] && positions[1] < positions[2],
        "{text}"
    );
}

#[test]
fn diagnostics_preserve_both_scope_branches_and_the_active_leaf_history() {
    let scopes = [FocusScopeNode::new(), FocusScopeNode::new()];
    scopes[0]
        .scope_focus_node()
        .set_debug_label(Some("Scope 1".into()));
    let named = |label: &str| {
        let node = FocusNode::new();
        node.set_debug_label(Some(label.into()));
        node
    };
    let parents = [named("Parent 1"), named("Parent 2")];
    let children = [
        named("Child 1"),
        FocusNode::new(),
        named("Child 3"),
        named("Child 4"),
    ];
    let branches = std::array::from_fn::<_, 2, _>(|i| {
        FocusScope::with_external_focus_node(
            Focus::with_external_focus_node(
                Column::new([
                    options(children[2 * i].clone()),
                    options(children[2 * i + 1].clone()),
                ]),
                parents[i].clone(),
            ),
            scopes[i].clone(),
        )
    });
    let mut runtime = Runtime::new(Column::new(branches).into()).unwrap();
    frame(&mut runtime);
    children[3].request_focus();
    frame(&mut runtime);
    assert_eq!(scopes[0].focused_child(), None);
    assert_eq!(scopes[1].focused_child(), Some(children[3].clone()));
    assert!(!scopes[0].has_focus() && !parents[0].has_focus());
    assert!(scopes[1].has_focus() && parents[1].has_focus());
    assert!(children[3].has_primary_focus());
    assert!(!children[..3].iter().any(FocusNode::has_focus));

    let dump = runtime.debug_describe_focus_tree();
    let expected = [
        (
            "   ├─Child 1: ",
            scopes[0].scope_focus_node().to_string_short(),
        ),
        ("   │ └─Child 1: ", parents[0].to_string_short()),
        ("   │   ├─Child 1: ", children[0].to_string_short()),
        ("   │   └─Child 2: ", children[1].to_string_short()),
        (
            "   └─Child 2: ",
            scopes[1].scope_focus_node().to_string_short(),
        ),
        ("     └─Child 1: ", parents[1].to_string_short()),
        ("       ├─Child 1: ", children[2].to_string_short()),
        ("       └─Child 2: ", children[3].to_string_short()),
    ];
    let expected = expected.map(|(edge, node)| format!("{edge}{node}"));
    let branches = dump
        .lines()
        .filter(|line| line.contains("─Child "))
        .collect::<Vec<_>>();
    assert_eq!(branches, expected, "{dump}");
    assert_eq!(dump.matches("focusedChildren:").count(), 2);
    assert!(dump.contains(&format!(
        " │ primaryFocus: {}\n",
        children[3].to_string_short()
    )));
    assert!(dump.contains(" │ primaryFocusCreator: "));
    assert!(
        !dump.contains("_DeprecatedRawViewKey"),
        "native tree must not invent a Dart host"
    );
}

#[test]
fn diagnostics_do_not_report_a_detached_primary_focus_while_fallback_is_pending() {
    let child = FocusNode::new();
    let mut runtime = Runtime::new(Column::new([options(child.clone())]).into()).unwrap();
    frame(&mut runtime);
    child.request_focus();
    frame(&mut runtime);
    assert!(
        runtime
            .debug_describe_focus_tree()
            .contains("primaryFocus:")
    );

    let root = runtime.tree().root().unwrap();
    runtime
        .tree_mut()
        .update(root, Column::new(Vec::<Widget>::new()).into())
        .unwrap();
    assert!(!child.has_primary_focus());
    let dump = runtime.debug_describe_focus_tree();
    assert!(!dump.contains("primaryFocus:"), "{dump}");
    assert!(!dump.contains("focusedChildren:"), "{dump}");
    assert!(!dump.contains("IN FOCUS PATH"), "{dump}");
}

#[test]
fn only_enabled_diagnostics_describe_focus_and_removal() {
    for enabled in [false, true] {
        let (mut runtime, _, child) = debug_fixture();
        let trace = Rc::new(RefCell::new(Vec::new()));
        if enabled {
            runtime.set_debug_focus_changes(Some(Rc::new({
                let trace = trace.clone();
                move |line| trace.borrow_mut().push(line.to_owned())
            })));
        }
        frame(&mut runtime);
        let root = runtime.tree().root().unwrap();
        child.request_focus();
        frame(&mut runtime);
        assert!(child.has_primary_focus());
        runtime
            .schedule_update(
                root,
                FocusScope::new(SizedBox::shrink())
                    .debug_label("Window Scope")
                    .into(),
            )
            .unwrap();
        frame(&mut runtime);
        assert!(!child.has_primary_focus());
        let trace = trace.borrow();
        if enabled {
            assert!(
                trace
                    .iter()
                    .any(|line| line == "FOCUS: Notified 3 dirty nodes:"),
                "{trace:?}"
            );
        } else {
            assert!(trace.is_empty());
        }
    }
}
