//! Inspect real retained nodes with the debugger's display-message formatter.
use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_semantics::{CheckedState, SemanticNode};
use incular_widgets::{
    Column, Directionality, EditableText, Semantics, SemanticsDebugger, SizedBox,
    TextEditingController, Widget,
};

fn mounted(child: impl Into<Widget>, direction: TextDirection) -> Runtime {
    let root = Directionality::new(direction, SemanticsDebugger::new(child));
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    runtime
}

fn message(node: &SemanticNode) -> String {
    SemanticsDebugger::message_for(node, TargetPlatform::Linux)
}

#[test]
fn debugger_checkbox_messages_follow_the_checked_flag_and_available_tap() {
    let checkbox = |checked, enabled| {
        let node = Semantics::new(SizedBox::square(40.))
            .container(true)
            .checked(checked)
            .enabled(enabled);
        if enabled { node.on_tap(|| {}) } else { node }
    };
    let runtime = mounted(
        Column::new([
            checkbox(true, true),
            checkbox(false, true),
            checkbox(true, false),
            checkbox(false, false),
        ]),
        TextDirection::Ltr,
    );
    let mut nodes = runtime
        .tree()
        .semantics()
        .iter()
        .filter_map(|(_, node)| node.state.checked.map(|_| node))
        .collect::<Vec<_>>();
    nodes.sort_by(|a, b| a.bounds.origin.y.total_cmp(&b.bounds.origin.y));
    assert_eq!(
        nodes.into_iter().map(message).collect::<Vec<_>>(),
        [
            "checked",
            "unchecked",
            "checked; disabled",
            "unchecked; disabled"
        ],
    );
}

#[test]
fn debugger_deduplicates_identical_tooltip_and_label_only_on_android() {
    let child = Semantics::new(SizedBox::expand())
        .container(true)
        .label("text")
        .tooltip("text");
    let runtime = mounted(child, TextDirection::Ltr);
    let node = runtime
        .tree()
        .semantics()
        .iter()
        .find_map(|(_, node)| (node.label.as_deref() == Some("text")).then_some(node))
        .unwrap();
    assert_eq!(node.state.text_direction, Some(TextDirection::Ltr));
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let expected = if platform == TargetPlatform::Android {
            "text"
        } else {
            "text\ntext"
        };
        assert_eq!(SemanticsDebugger::message_for(node, platform), expected);
    }
}

#[test]
fn a_mounted_editable_is_identified_as_a_textfield() {
    let runtime = mounted(
        EditableText::new(TextEditingController::new()),
        TextDirection::Ltr,
    );
    let editor = runtime
        .tree()
        .semantics()
        .iter()
        .find_map(|(_, node)| node.state.editable.then_some(node))
        .unwrap();
    assert!(message(editor).contains("textfield"));
}

#[test]
fn rtl_label_is_kept_with_its_heading_direction_isolates() {
    let runtime = mounted(
        Semantics::new(SizedBox::expand())
            .container(true)
            .label("ملصق")
            .text_direction(TextDirection::Rtl),
        TextDirection::Rtl,
    );
    let label = runtime
        .tree()
        .semantics()
        .iter()
        .find_map(|(_, node)| (node.label.as_deref() == Some("ملصق")).then_some(node))
        .unwrap();
    assert_eq!(message(label), "\u{2067}ملصق\u{2069}");
}

#[test]
fn message_preserves_annotation_order_and_marks_missing_direction() {
    let runtime = mounted(
        Semantics::new(SizedBox::square(100.))
            .checked(CheckedState::Indeterminate)
            .label("name")
            .tooltip("hint")
            .on_long_press(|| {})
            .on_scroll_up(|| {})
            .on_decrease(|| {}),
        TextDirection::Ltr,
    );
    let mut node = runtime
        .tree()
        .semantics()
        .iter()
        .find_map(|(_, node)| (node.label.as_deref() == Some("name")).then(|| node.clone()))
        .unwrap();
    node.state.text_direction = None;
    assert_eq!(
        message(&node),
        "\u{2068}hint\nname\u{2069} (MISSING TEXT DIRECTION; unchecked; disabled; long-pressable; scrollable; adjustable)",
    );
}
