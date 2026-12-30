//! Labels that each state the same style keep one copy of it between them.

use std::collections::HashSet;
use std::sync::Arc;

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_text::TextStyle;
use incular_widgets::internal::{ElementId, RenderKind, WidgetTree};
use incular_widgets::{Column, DefaultTextStyle, Directionality, Text, TextDirection, Widget};

const LABELS: usize = 40;

fn style(size: f32) -> TextStyle {
    TextStyle::new().font_size(size).color(Color::BLACK)
}

fn mounted(ambient: bool, label: impl Fn(usize) -> Text) -> (WidgetTree, ElementId) {
    let labels = Column::new((0..LABELS).map(|index| Widget::from(label(index))));
    let body = if ambient {
        DefaultTextStyle::new(TextStyle::new().letter_spacing(1.), labels).into()
    } else {
        Widget::from(labels)
    };
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Directionality::new(TextDirection::Ltr, body).into())
        .expect("mount");
    tree.layout(Constraints::tight(Size::new(300., 4_000.)))
        .expect("layout");
    (tree, root)
}

/// The style each label draws with, in order.
fn drawn(tree: &WidgetTree, root: ElementId) -> Vec<Arc<TextStyle>> {
    let mut styles = Vec::new();
    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        let render = tree.render_id(id).expect("mounted");
        if let Some(RenderKind::Text { style, .. }) = tree.render_object_kind(render) {
            styles.push(Arc::clone(style));
        }
        pending.extend(tree.children(id).expect("mounted").iter().rev());
    }
    assert_eq!(styles.len(), LABELS);
    styles
}

fn copies(styles: &[Arc<TextStyle>]) -> usize {
    styles.iter().map(Arc::as_ptr).collect::<HashSet<_>>().len()
}

#[test]
fn equal_styles_are_kept_once_and_different_ones_apart() {
    for ambient in [false, true] {
        let label = |index: usize| Text::new(format!("Label {index}"));
        // Each label builds its style, as a list row does.
        let (tree, root) = mounted(ambient, |index| label(index).style(style(13.)));
        let same = drawn(&tree, root);
        assert_eq!(copies(&same), 1);
        assert_eq!((same[0].size, same[0].color), (13., Color::BLACK));
        assert_eq!(same[0].letter_spacing, if ambient { 1. } else { 0. });

        // A row of four styles in turn.
        let size = |index: usize| 13. + (index % 4) as f32;
        let (tree, root) = mounted(ambient, |index| label(index).style(style(size(index))));
        let mixed = drawn(&tree, root);
        assert_eq!(copies(&mixed), 4);
        for (index, style) in mixed.iter().enumerate() {
            assert_eq!(style.size, size(index));
        }

        let color = |index: usize| Color::rgba(index as u8, 0, 0, 255);
        let (tree, root) = mounted(ambient, |index| {
            label(index).style(style(13.).color(color(index)))
        });
        let unique = drawn(&tree, root);
        assert_eq!(copies(&unique), LABELS);
        for (index, style) in unique.iter().enumerate() {
            assert_eq!(style.color, color(index));
        }
    }
}

#[test]
fn a_shared_style_changes_for_one_label_only() {
    let page = |second: f32, ambient: Color| -> Widget {
        let label = |size| Widget::from(Text::new("Label").style(TextStyle::new().font_size(size)));
        let labels =
            Column::new((0..LABELS).map(|index| label(if index == 1 { second } else { 13. })));
        Directionality::new(
            TextDirection::Ltr,
            DefaultTextStyle::new(TextStyle::new().color(ambient), labels),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(page(13., Color::BLACK)).expect("mount");
    let view = Constraints::tight(Size::new(300., 4_000.));
    tree.layout(view).expect("layout");
    assert_eq!(copies(&drawn(&tree, root)), 1);

    for (second, ambient) in [
        (20., Color::BLACK),
        (20., Color::WHITE),
        (13., Color::WHITE),
    ] {
        tree.update(root, page(second, ambient)).expect("update");
        tree.layout(view).expect("layout");
        for (index, style) in drawn(&tree, root).iter().enumerate() {
            assert_eq!(style.size, if index == 1 { second } else { 13. });
            assert_eq!(style.color, ambient);
        }
    }
}

#[test]
fn the_label_of_a_style_stays_with_its_text() {
    let (tree, root) = mounted(false, |index| {
        let name = if index % 2 == 0 { "even" } else { "odd" };
        Text::new("Label").style(style(13.).debug_label(name))
    });
    let styles = drawn(&tree, root);
    assert_eq!(copies(&styles), 2);
    assert_eq!(styles[0].debug_label.as_deref(), Some("even"));
    assert_eq!(styles[1].debug_label.as_deref(), Some("odd"));
}

#[test]
fn styles_are_let_go_with_their_labels() {
    let (tree, root) = mounted(false, |_| Text::new("Label").style(style(31.)));
    let style = Arc::downgrade(&drawn(&tree, root)[0]);
    drop(tree);
    assert!(style.upgrade().is_none());
}
