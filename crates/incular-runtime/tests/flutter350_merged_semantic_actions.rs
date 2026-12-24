//! Flutter's `SemanticsConfiguration.isCompatibleWith` and `absorb`: nested
//! annotations share a node, and its actions reach whoever offered them.

use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_controls::{Button, Switch};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_semantics::{
    CheckedState, Role, SemanticAction, SemanticActionKind, SemanticNode, SemanticNodeId,
};
use incular_widgets::{
    Column, Directionality, GestureDetector, MergeSemantics, Semantics, SizedBox, Text, Widget,
};

type Calls = Rc<RefCell<Vec<&'static str>>>;

fn ltr(widget: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, widget).into()
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(400., 300.)))
        .unwrap();
}

fn mount(widget: impl Into<Widget>) -> Runtime {
    let mut runtime = Runtime::new(ltr(widget)).unwrap();
    frame(&mut runtime);
    runtime
}

fn patch(runtime: &mut Runtime, widget: impl Into<Widget>) {
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, ltr(widget)).unwrap();
    frame(runtime);
    runtime.tree().verify_invariants().unwrap();
}

fn only(runtime: &Runtime) -> (SemanticNodeId, SemanticNode) {
    let tree = runtime.tree().semantics();
    assert_eq!(
        tree.iter().count(),
        1,
        "{}",
        runtime.tree().semantics_debug_dump()
    );
    let (id, node) = tree.iter().next().unwrap();
    (id, node.clone())
}

fn labels(runtime: &Runtime) -> Vec<String> {
    let mut labels: Vec<_> = runtime
        .tree()
        .semantics()
        .iter()
        .map(|(_, node)| node.label.clone().unwrap_or_default())
        .collect();
    labels.sort();
    labels
}

fn note(calls: &Calls, name: &'static str) -> impl Fn() + 'static {
    let calls = calls.clone();
    move || calls.borrow_mut().push(name)
}

#[test]
fn a_labelled_control_is_one_node_that_works() {
    let calls = Calls::default();
    let on_change = note(&calls, "switch");
    let mut runtime =
        mount(Semantics::new(Switch::new(true).on_changed(move |_| on_change())).label("Wi-Fi"));
    let (id, node) = only(&runtime);
    assert_eq!(node.role, Role::Switch);
    assert_eq!(node.label.as_deref(), Some("Wi-Fi"));
    assert_eq!(node.state.checked, Some(CheckedState::Checked));
    assert!(runtime.dispatch_semantic_action(id, SemanticAction::Activate));
    assert_eq!(*calls.borrow(), ["switch"]);
    assert!(runtime.dispatch_semantic_action(id, SemanticAction::Focus));
    frame(&mut runtime);
    let (after, node) = only(&runtime);
    assert_eq!(after, id);
    assert!(node.state.focused, "input focus went to the switch itself");
}

#[test]
fn every_action_of_a_merged_node_reaches_the_annotation_that_offered_it() {
    let calls = Calls::default();
    let mut runtime = mount(
        Semantics::new(
            GestureDetector::new(
                Semantics::new(Text::new("Song")).on_dismiss(note(&calls, "dismiss")),
            )
            .on_tap(note(&calls, "tap")),
        )
        .role(Role::Button)
        .on_long_press(note(&calls, "long press")),
    );
    let (id, node) = only(&runtime);
    assert_eq!(node.role, Role::Button);
    assert_eq!(node.label.as_deref(), Some("Song"));
    for action in [
        SemanticAction::Activate,
        SemanticAction::LongPress,
        SemanticAction::Dismiss,
    ] {
        assert!(node.actions.contains(&action.kind()), "{action:?}");
        assert!(runtime.dispatch_semantic_action(id, action));
    }
    assert_eq!(*calls.borrow(), ["tap", "long press", "dismiss"]);
}

#[test]
fn two_that_do_the_same_stay_apart_until_one_goes() {
    let calls = Calls::default();
    let tap = |name| {
        Widget::from(GestureDetector::new(Text::new(name)).on_tap(note(&calls, name)))
            .with_key(name)
    };
    let scene = |names: &[&'static str]| {
        Semantics::new(Column::new(names.iter().map(|name| tap(name)))).label("row")
    };
    let mut runtime = mount(scene(&["play", "stop"]));
    assert_eq!(labels(&runtime), ["play", "row", "stop"]);

    patch(&mut runtime, scene(&["play"]));
    let (id, node) = only(&runtime);
    assert_eq!(node.label.as_deref(), Some("row\nplay"));
    assert!(runtime.dispatch_semantic_action(id, SemanticAction::Activate));
    assert_eq!(*calls.borrow(), ["play"]);

    patch(&mut runtime, scene(&["play", "stop"]));
    assert_eq!(labels(&runtime), ["play", "row", "stop"]);
}

#[test]
fn a_change_deep_inside_updates_or_regroups_the_shared_node() {
    let scene = |text: &'static str, selected: Option<bool>| {
        let mut inner = Semantics::new(Text::new(text)).label("inner");
        if let Some(selected) = selected {
            inner = inner.selected(selected);
        }
        Semantics::new(Column::new([
            Widget::from(inner),
            SizedBox::square(10.).into(),
        ]))
        .label("outer")
        .selected(true)
    };
    let mut runtime = mount(scene("one", None));
    let (id, node) = only(&runtime);
    assert_eq!(node.label.as_deref(), Some("outer\ninner\none"));

    patch(&mut runtime, scene("two", None));
    let (after, node) = only(&runtime);
    assert_eq!(
        (after, node.label.as_deref()),
        (id, Some("outer\ninner\ntwo"))
    );

    // Both now say whether they are selected.
    patch(&mut runtime, scene("two", Some(false)));
    assert_eq!(labels(&runtime), ["inner\ntwo", "outer"]);

    patch(&mut runtime, scene("two", None));
    let (after, node) = only(&runtime);
    assert_eq!(
        (after, node.label.as_deref()),
        (id, Some("outer\ninner\ntwo"))
    );
}

#[test]
fn boundaries_keep_a_node_of_their_own() {
    type Bound = fn(Semantics) -> Semantics;
    let bounds: [Bound; 2] = [|inner| inner.container(true), |inner| inner.identifier("x")];
    for bound in bounds {
        let inner = bound(Semantics::new(SizedBox::square(10.)).label("inner"));
        let runtime = mount(Semantics::new(inner).label("outer"));
        assert_eq!(labels(&runtime), ["inner", "outer"]);
    }
    let inner = Semantics::new(SizedBox::square(10.)).label("inner");
    let runtime = mount(
        Semantics::new(inner)
            .label("outer")
            .explicit_child_nodes(true),
    );
    assert_eq!(labels(&runtime), ["inner", "outer"]);
}

#[test]
fn a_button_says_its_text_once_however_it_is_wrapped() {
    let button = || Button::new("Save").on_click(|| {});
    for wrapped in [
        Widget::from(button()),
        MergeSemantics::new(button()).into(),
        Semantics::new(button()).selected(true).into(),
    ] {
        let runtime = mount(wrapped);
        let (_, node) = only(&runtime);
        assert_eq!(node.label.as_deref(), Some("Save"));
        assert!(node.actions.contains(&SemanticActionKind::Activate));
    }
}
