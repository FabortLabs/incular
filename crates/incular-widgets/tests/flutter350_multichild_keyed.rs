//! Flutter 3.50.0 multichildobject_with_keys_test.dart, through real Column layout and paint.

#![cfg(debug_assertions)]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_rendering::PaintCommand;
use incular_text::TextStyle;
use incular_widgets::{
    Column, Text, Widget,
    internal::{Key, TreeError, WidgetTree},
};

fn ink(which: u8) -> Color {
    Color::rgba(255, which, 0, 255)
}

fn explicitly_directed(label: impl Into<String>) -> Text {
    Text::new(label).text_direction(TextDirection::Ltr)
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn numbered_column(order: [u8; 9]) -> Widget {
    Column::new(order.map(|which| {
        // Ink provides a separate read of retained render paint order: an
        // element traversal cannot accidentally stand in for this check.
        Widget::from(
            explicitly_directed(which.to_string()).style(TextStyle::new().color(ink(which))),
        )
        .with_key(u64::from(which))
    }))
    .into()
}

#[test]
fn column_element_render_layout_and_glyph_order_follow_the_exact_keyed_permutation() {
    const FIRST: [u8; 9] = [0, 1, 2, 3, 4, 5, 6, 7, 8];
    const SECOND: [u8; 9] = [0, 6, 7, 8, 1, 2, 3, 4, 5];
    let mut tree = WidgetTree::new();
    let root = tree.mount(numbered_column(FIRST)).unwrap();
    let initial = FIRST.map(|key| {
        let element = tree.element_with_key(&Key::from(u64::from(key))).unwrap();
        (element, tree.render_id(element).unwrap())
    });

    for (index, order) in [FIRST, SECOND].into_iter().enumerate() {
        if index > 0 {
            tree.update(root, numbered_column(order)).unwrap();
        }
        frame(&mut tree);
        let expected = order.map(|key| initial[usize::from(key)].0);
        assert_eq!(tree.children(root), Some(expected.as_slice()));

        let mut previous_top = f32::NEG_INFINITY;
        for key in order {
            let (element, render) = initial[usize::from(key)];
            assert_eq!(tree.render_id(element), Some(render));
            assert_eq!(tree.element_for_render(render), Some(element));
            let top = tree.element_bounds(element).unwrap().origin.y;
            assert!(top > previous_top, "layout did not move key {key} in order");
            previous_top = top;
        }
        let painted = tree.paint();
        let actual: Vec<_> = painted
            .expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::GlyphRun { color, .. } => Some(*color),
                _ => None,
            })
            .collect();
        assert_eq!(actual, order.map(ink));
    }
}

fn pair(second_key: u64) -> Widget {
    Column::new([
        Widget::from(explicitly_directed("Text 1")).with_key(1_u64),
        Widget::from(explicitly_directed("Text 2")).with_key(second_key),
    ])
    .into()
}

fn reports_duplicate_one(error: TreeError) {
    assert!(error.to_string().starts_with("Duplicate keys found."));
    assert!(matches!(error, TreeError::DuplicateKey { key, .. } if key == Key::from(1_u64)));
}

#[test]
fn a_new_column_rejects_duplicate_text_keys_with_the_flutter_diagnostic_prefix() {
    let mut tree = WidgetTree::new();
    reports_duplicate_one(tree.mount(pair(1)).unwrap_err());
    assert!(tree.root().is_none());
}

#[test]
fn updating_a_live_column_rejects_duplicate_text_keys_with_the_flutter_diagnostic_prefix() {
    let mut tree = WidgetTree::new();
    let root = tree.mount(pair(2)).unwrap();
    frame(&mut tree);
    let previous = tree.children(root).unwrap().to_vec();
    reports_duplicate_one(tree.update(root, pair(1)).unwrap_err());
    assert_eq!(tree.children(root).unwrap(), previous.as_slice());
    tree.update(root, pair(3)).unwrap();
    frame(&mut tree);
    assert_eq!(tree.children(root).unwrap()[0], previous[0]);
    assert!(!tree.element_exists(previous[1]));
}
