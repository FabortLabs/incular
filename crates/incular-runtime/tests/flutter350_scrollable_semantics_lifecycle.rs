//! Mounted comparisons for the scrollable semantic pane after updates and focus.
use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_semantics::{Role, SemanticNode, SemanticsTag};
use incular_text::TextEditingController;
use incular_widgets::{
    Directionality, EditableText, FocusNode, ListView, Semantics, Text, TextDirection, TickerMode,
    Viewport, Widget,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn frame(runtime: &mut Runtime) {
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
}

fn pane(runtime: &Runtime) -> &SemanticNode {
    let tree = runtime.tree().semantics();
    let mut nodes = tree
        .iter()
        .map(|(_, node)| node)
        .filter(|node| node.role == Role::ScrollView && node.state.has_implicit_scrolling);
    let node = nodes.next().expect("an implicit scrollable pane");
    assert!(nodes.next().is_none());
    node
}

#[test]
fn list_content_dimensions_restore_implicit_scrolling_after_ticker_mode_changes() {
    let controller = ScrollController::new();
    let scene = |enabled| {
        Directionality::new(
            TextDirection::Ltr,
            TickerMode::new(
                enabled,
                ListView::builder(100, |index| Text::new(format!("Item {index}")))
                    .controller(controller.clone()),
            ),
        )
        .into()
    };
    let mut runtime = Runtime::new(scene(true)).unwrap();
    frame(&mut runtime);
    let before = pane(&runtime).id;
    let extent = controller.max_offset();
    assert!(extent > 0.);
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(false)).unwrap();
    frame(&mut runtime);
    frame(&mut runtime);
    assert_eq!(pane(&runtime).id, before);
    assert_eq!(controller.max_offset(), extent);
}

#[test]
fn focused_editor_and_prefix_both_keep_the_viewport_two_pane_tag() {
    let custom_tag = SemanticsTag::new("tag");
    let prefix = Semantics::new(Text::new("prefix")).tag_for_children(custom_tag.clone());
    let controller = TextEditingController::new();
    let focus = FocusNode::new();
    let editor = EditableText::new(controller)
        .text_direction(TextDirection::Ltr)
        .size(Size::new(800., 40.))
        .focus_node(focus.clone())
        .autofocus(true);
    let children = [Widget::from(prefix), Widget::from(editor)];
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, ListView::new(children)).into())
            .unwrap();
    frame(&mut runtime);
    frame(&mut runtime);
    let viewport = pane(&runtime);
    let [prefix, editor] = viewport.children.as_slice() else {
        panic!("expected exactly two direct scroll pane children: {viewport:?}");
    };
    let tree = runtime.tree().semantics();
    let prefix = tree.node(*prefix).unwrap();
    let editor = tree.node(*editor).unwrap();
    assert_eq!(prefix.label.as_deref(), Some("prefix"));
    assert!(prefix.is_tagged(&custom_tag));
    assert!(matches!(editor.role, Role::TextField | Role::TextArea));
    assert!(editor.state.focused);
    assert!(prefix.is_tagged(Viewport::use_two_pane_semantics_tag()));
    assert!(editor.is_tagged(Viewport::use_two_pane_semantics_tag()));
}
