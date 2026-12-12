//! Retained RenderParagraph device-pixel-ratio behavior.
use std::sync::Arc;

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_text::{RichText, TextSpan};
use incular_widgets::{RichParagraph, Widget, internal::WidgetTree};

fn scene(ratio: Option<f64>) -> Widget {
    let paragraph = RichParagraph::new(RichText::new(TextSpan::new("Hello")))
        .text_direction(TextDirection::Ltr);
    let paragraph = match ratio {
        Some(ratio) => paragraph.device_pixel_ratio(ratio),
        None => paragraph,
    };
    Widget::from(paragraph).with_key("paragraph")
}

#[test]
fn retained_ratio_changes_only_invalidate_paint_on_web_and_never_reshape_text() {
    let mut tree = WidgetTree::new();
    let bounds = Constraints::tight(Size::new(800., 600.));
    let root = tree.mount(scene(None)).unwrap();
    tree.layout(bounds).unwrap();
    let _ = tree.paint();
    let label = tree.element_with_key(&"paragraph".into()).unwrap();
    let render = tree.render_id(label).unwrap();
    let size = tree.render_size(render);
    let clusters = tree.text_layout(render).unwrap().lines[0].clusters.clone();
    assert_eq!(tree.paragraph_device_pixel_ratio(label), Some(1.));
    assert_eq!(tree.render_needs_layout(render), Some(false));
    assert_eq!(tree.render_needs_paint(render), Some(false));

    tree.update(root, scene(Some(2.))).unwrap();
    assert_eq!(tree.render_id(label), Some(render));
    assert_eq!(tree.paragraph_device_pixel_ratio(label), Some(2.));
    assert_eq!(tree.render_needs_layout(render), Some(false));
    assert_eq!(
        tree.render_needs_paint(render),
        Some(cfg!(target_arch = "wasm32"))
    );
    assert_eq!(tree.render_size(render), size);
    assert!(Arc::ptr_eq(
        &clusters,
        &tree.text_layout(render).unwrap().lines[0].clusters
    ));

    let _ = tree.paint();
    tree.update(root, scene(Some(2.))).unwrap();
    assert_eq!(tree.render_needs_layout(render), Some(false));
    assert_eq!(tree.render_needs_paint(render), Some(false));
}

#[test]
fn explicit_ratio_and_diagnostics_are_available_before_first_layout() {
    let mut tree = WidgetTree::new();
    tree.mount(scene(Some(2.))).unwrap();
    let label = tree.element_with_key(&"paragraph".into()).unwrap();
    assert_eq!(tree.paragraph_device_pixel_ratio(label), Some(2.));
    assert_eq!(tree.element_layout_size(label), None);

    let root = tree.root().unwrap();
    tree.update(root, scene(Some(2.5))).unwrap();
    let render = tree.render_id(label).unwrap();
    let debug = format!("{:?}", tree.render_object_kind(render).unwrap());
    assert!(debug.contains("device_pixel_ratio: 2.5"), "{debug}");
}
