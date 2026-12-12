//! Detects a real mounted Title, independently of labels and chrome sinks.

use incular_config::{Constraints, EdgeInsets, TextDirection};
use incular_core::{Color, Size};
use incular_widgets::{
    Center, Directionality, Padding, Semantics, SizedBox, Stack, Title, TitleData, Widget,
    internal::WidgetTree,
};

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_semantics();
}

fn nested(child: impl Into<Widget>) -> Widget {
    SizedBox::new()
        .child(Padding::new(EdgeInsets::all(8.), Center::new(child)))
        .into()
}

#[test]
fn only_a_mounted_title_satisfies_the_rule_at_the_root_or_nested() {
    let mut empty = WidgetTree::new();
    assert_eq!(empty.evaluate_application_title(), None);
    empty
        .mount(Directionality::new(TextDirection::Ltr, SizedBox::shrink()).into())
        .unwrap();
    frame(&mut empty);
    let missing = empty.evaluate_application_title().unwrap();
    assert_eq!(missing.semantic_root, None);
    assert_eq!(
        missing.to_string(),
        "Expected to find at least one Title widget, but none was found."
    );

    let title = Title::new("Title", Color::BLACK, SizedBox::shrink());
    for widget in [Widget::from(title.clone()), nested(title)] {
        let mut tree = WidgetTree::new();
        tree.mount(widget).unwrap();
        frame(&mut tree);
        assert_eq!(tree.evaluate_application_title(), None);
    }
}

#[test]
fn a_title_like_inherited_value_or_label_does_not_mask_a_removed_mounted_title() {
    let mut tree = WidgetTree::new();
    let child = Semantics::new(SizedBox::square(10.))
        .container(true)
        .label("No title here");
    let titled = nested(Title::new("Nested Title", Color::BLACK, child.clone()));
    let root = tree.mount(Stack::new([titled]).into()).unwrap();
    frame(&mut tree);
    assert_eq!(tree.evaluate_application_title(), None);

    let only_data = Widget::environment_scope(
        TitleData {
            title: "looks like a title".into(),
            color: Color::BLACK,
        },
        nested(child),
    );
    tree.update(root, Stack::new([only_data]).into()).unwrap();
    frame(&mut tree);
    let finding = tree.evaluate_application_title().unwrap();
    let root = tree
        .semantics()
        .node(finding.semantic_root.unwrap())
        .unwrap();
    assert_eq!(root.label.as_deref(), Some("No title here"));
}
