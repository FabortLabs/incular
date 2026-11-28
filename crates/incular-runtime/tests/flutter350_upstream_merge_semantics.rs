use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_semantics::{SemanticAction, SemanticActionKind, SemanticAnnotationFlag};
use incular_widgets::{
    Directionality, Focus, FocusNode, GestureDetector, MergeSemantics, Row, Semantics, Text, Widget,
};

const WINDOW: Size = Size {
    width: 800.,
    height: 600.,
};

fn rows() -> Row {
    Row::new(["test1", "test2"].map(|text| Semantics::new(Text::new(text)).container(true)))
}

fn directional(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, child).into()
}

fn frame(runtime: &mut Runtime) {
    runtime.run_frame(Constraints::tight(WINDOW)).unwrap();
}

#[test]
fn merge_semantics_combines_then_releases_two_real_semantic_containers() {
    let scene = |merged| {
        let child = if merged {
            Widget::from(MergeSemantics::new(rows()))
        } else {
            rows().into()
        };
        directional(child)
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let mut previous = None;
    for (frame_no, merged) in [false, true, false].into_iter().enumerate() {
        if frame_no > 0 {
            runtime.schedule_update(root, scene(merged)).unwrap();
            frame(&mut runtime);
        }
        let tree = runtime.tree().semantics();
        let expected: &[&str] = if merged {
            &["test1\ntest2"]
        } else {
            &["test1", "test2"]
        };
        let nodes = tree
            .roots()
            .iter()
            .map(|id| {
                let node = tree.node(*id).unwrap();
                assert!(node.children.is_empty());
                assert!(node.actions.is_empty());
                assert_eq!(node.state.text_direction, Some(TextDirection::Ltr));
                node.label.as_deref().unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(nodes.as_slice(), expected);
        assert_eq!(tree.iter().count(), expected.len());
        if frame_no == 0 {
            previous = Some(tree.roots().to_vec());
        } else if frame_no == 2 {
            assert_ne!(tree.roots(), previous.unwrap().as_slice());
            break;
        }
    }
}

#[test]
fn merge_semantics_keeps_its_fused_selected_state_and_both_labels() {
    let mut runtime = Runtime::new(directional(MergeSemantics::new(
        Semantics::new(rows()).selected(true),
    )))
    .unwrap();
    frame(&mut runtime);
    let tree = runtime.tree().semantics();
    let node = tree.node(tree.root().unwrap()).unwrap();
    assert_eq!(tree.iter().count(), 1);
    assert!(node.children.is_empty());
    assert!(node.actions.is_empty());
    assert_eq!(node.label.as_deref(), Some("test1\ntest2"));
    assert_eq!(node.state.declared_selected(), Some(true));
}

#[test]
fn merge_semantics_carries_the_link_uri_and_inner_control_contract() {
    const URI: &str = "https://flutter.com";
    let focus = FocusNode::new();
    let taps = Rc::new(Cell::new(0));
    let on_tap = Rc::clone(&taps);
    let content = MergeSemantics::new(
        Semantics::new(
            Semantics::new(
                Focus::new(
                    GestureDetector::new(Text::new("test1"))
                        .on_tap(move || on_tap.set(on_tap.get() + 1)),
                )
                .node(focus.clone()),
            )
            .button(true)
            .enabled(true)
            .focusable(true),
        )
        .link(true)
        .link_url(URI),
    );
    let mut runtime = Runtime::new(directional(content)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    frame(&mut runtime);
    let tree = runtime.tree().semantics();
    let id = tree.root().unwrap();
    let node = tree.node(id).unwrap();
    assert_eq!(tree.iter().count(), 1);
    assert!(node.children.is_empty());
    assert_eq!(node.label.as_deref(), Some("test1"));
    assert_eq!(node.state.link_url.as_deref(), Some(URI));
    for flag in [SemanticAnnotationFlag::Button, SemanticAnnotationFlag::Link] {
        assert_eq!(node.state.annotation_flags.get(flag), Some(true));
    }
    assert!(node.state.has_enabled_state && node.state.enabled);
    assert!(node.state.focusable && !node.state.focused);
    assert_eq!(node.actions.len(), 2);
    assert!(node.actions.contains(&SemanticActionKind::Activate));
    assert!(node.actions.contains(&SemanticActionKind::Focus));
    assert!(runtime.dispatch_semantic_action(id, SemanticAction::Activate));
    assert_eq!(taps.get(), 1);
    assert!(runtime.dispatch_semantic_action(id, SemanticAction::Focus));
    frame(&mut runtime);
    assert!(focus.has_primary_focus());
    assert!(runtime.tree().semantics().node(id).unwrap().state.focused);

    runtime.set_text_shortcut_platform(TextShortcutPlatform::Ios);
    frame(&mut runtime);
    let node = runtime.tree().semantics().node(id).unwrap();
    assert!(node.state.focusable && node.state.focused);
    assert_eq!(node.actions.as_slice(), [SemanticActionKind::Activate]);
    assert!(!runtime.dispatch_semantic_action(id, SemanticAction::Focus));
}
