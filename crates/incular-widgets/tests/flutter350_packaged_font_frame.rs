//! A mounted Text reshapes when its package family is registered later.

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_text::{FontFamily, TextStyle, register_application_font_as};
use incular_widgets::{LayoutBuilder, SizedBox, Text, Widget, internal::WidgetTree};
use std::{cell::Cell, rc::Rc};

const INTER: &[u8] = include_bytes!("../../../harness/flutter/fonts/Inter-Regular.ttf");

#[test]
fn a_named_application_font_updates_retained_text_at_the_next_layout() {
    let packaged = FontFamily::packaged("audit_widget", "Body");
    let text = Text::new("ΨΨΨ")
        .text_direction(TextDirection::Ltr)
        .style(TextStyle::new().family(packaged.clone()).size(33.));
    let mut tree = WidgetTree::new();
    let root = tree.mount(text.into()).unwrap();
    let bounds = Constraints::loose(Size::new(800., 600.));
    tree.layout(bounds).unwrap();
    let render = tree.render_id(root).unwrap();
    let before = tree.text_layout(render).unwrap().lines[0].runs[0].font.id();

    let mut distinctive = INTER.to_vec();
    distinctive.extend_from_slice(b"incular widget package fixture");
    register_application_font_as(packaged.name(), distinctive.clone());
    assert!(tree.has_pending_application_fonts());
    let old_size = tree.element_layout_size(root);
    assert!(tree.dry_layout_size(render, bounds).is_some());
    assert_eq!(tree.element_layout_size(root), old_size);
    assert_eq!(
        tree.text_layout(render).unwrap().lines[0].runs[0].font.id(),
        before
    );
    assert!(
        tree.has_pending_application_fonts(),
        "dry shaping must not consume the frame invalidation"
    );
    tree.layout(bounds).unwrap();
    assert_eq!(tree.render_id(root), Some(render));
    assert!(!tree.has_pending_application_fonts());
    let layout = tree.text_layout(render).unwrap();
    let font = &layout.lines[0].runs[0].font;
    assert_ne!(font.id(), before);
    assert_eq!(font.bytes().as_ref(), distinctive);
}

#[test]
fn changing_only_the_fallback_family_reselects_the_font_in_place() {
    let mut one = INTER.to_vec();
    one.extend_from_slice(b"incular explicit fallback one");
    let mut two = INTER.to_vec();
    two.extend_from_slice(b"incular explicit fallback two");
    register_application_font_as("packages/first/Body", one.clone());
    register_application_font_as("packages/second/Body", two.clone());
    let build = |package: &str| {
        Text::new("ΨΨΨ")
            .text_direction(TextDirection::Ltr)
            .style(
                TextStyle::new()
                    .font_family("unregistered named primary")
                    .packaged_fallback_families(package, ["Body"]),
            )
            .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(build("first")).unwrap();
    let render = tree.render_id(root).unwrap();
    let bounds = Constraints::loose(Size::new(800., 600.));
    tree.layout(bounds).unwrap();
    let bytes = |tree: &WidgetTree| {
        tree.text_layout(render).unwrap().lines[0].runs[0]
            .font
            .bytes()
            .clone()
    };
    assert_eq!(bytes(&tree).as_ref(), one);
    tree.update(root, build("second")).unwrap();
    tree.layout(bounds).unwrap();
    assert_eq!(tree.render_id(root), Some(render));
    assert_eq!(bytes(&tree).as_ref(), two);
}

#[test]
fn a_layout_builder_runs_again_with_a_new_font() {
    let runs = Rc::new(Cell::new(0));
    let counted = runs.clone();
    // It may measure text itself, as a chart does for its labels.
    let builder = LayoutBuilder::new(move |_, _| -> Widget {
        counted.set(counted.get() + 1);
        SizedBox::square(20.).into()
    });
    let mut tree = WidgetTree::new();
    tree.mount(builder.into()).unwrap();
    let bounds = Constraints::loose(Size::new(800., 600.));
    tree.layout(bounds).unwrap();
    tree.layout(bounds).unwrap();
    assert_eq!(runs.get(), 1);
    let mut distinctive = INTER.to_vec();
    distinctive.extend_from_slice(b"incular layout builder fixture");
    register_application_font_as("audit_layout_builder", distinctive);
    tree.layout(bounds).unwrap();
    assert_eq!(runs.get(), 2);
    tree.layout(bounds).unwrap();
    assert_eq!(runs.get(), 2);
}
