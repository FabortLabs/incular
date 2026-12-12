//! Retained static inherited wrappers must not make child-only paint into layout.

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_rendering::PaintCommand;
use incular_text::TextStyle;
use incular_widgets::{
    Align, Directionality, GlobalKey, Row, SizedBox, Text, Widget,
    internal::{Key, WidgetTree},
};

fn scene(label: &str, color: Color) -> Widget {
    let child = Widget::from(Text::new(label).style(TextStyle::new().font_size(24.).color(color)))
        .with_key("ink");
    Directionality::new(
        TextDirection::Ltr,
        Directionality::new(TextDirection::Ltr, Align::new(Alignment::TOP_LEFT, child)),
    )
    .into()
}

#[test]
fn equivalent_directionality_does_not_layout_a_recolored_child() {
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene("M", Color::WHITE)).unwrap();
    let limits = Constraints::tight(Size::new(100., 70.));
    tree.layout(limits).unwrap();
    let child = tree.element_with_key(&"ink".into()).unwrap();
    let render = tree.render_id(child).unwrap();
    let before = tree.diagnostics().layouts;
    let size = tree.element_layout_size(child).unwrap();
    let clusters = tree.text_layout(render).unwrap().lines[0].clusters.clone();

    // Intermediate updates do not force constraints or become visible.
    tree.update(root, scene("M", Color::rgba(255, 0, 0, 255)))
        .unwrap();
    tree.update(root, scene("M", Color::BLACK)).unwrap();
    tree.layout(limits).unwrap();
    assert_eq!(
        tree.diagnostics().layouts,
        before,
        "an equivalent static inherited wrapper must not force layout",
    );
    assert_eq!(tree.render_id(child), Some(render));
    assert!(std::sync::Arc::ptr_eq(
        &clusters,
        &tree.text_layout(render).unwrap().lines[0].clusters,
    ));
    assert!(tree.paint().expanded().commands().iter().any(|command| {
        matches!(command, PaintCommand::GlyphRun { color, .. } if *color == Color::BLACK)
    }));

    tree.update(root, scene("MMMM", Color::BLACK)).unwrap();
    tree.layout(limits).unwrap();
    assert!(tree.diagnostics().layouts > before);
    assert!(tree.element_layout_size(child).unwrap().width > size.width);
    assert_eq!(tree.render_id(child), Some(render));
}

#[test]
fn queued_static_children_can_graft_the_same_key_in_both_directions() {
    let child_key = GlobalKey::new();
    let child = Widget::box_(Size::new(12., 8.), Color::WHITE).with_key(child_key);
    let scene = |right: bool| {
        let scope = |name, selected| {
            let widget = if selected {
                child.clone()
            } else {
                SizedBox::shrink().into()
            };
            Widget::from(Directionality::new(
                TextDirection::Ltr,
                SizedBox::new().width(50.).height(40.).child(widget),
            ))
            .with_key(name)
        };
        Widget::from(
            Row::new([scope("left", !right), scope("right", right)])
                .text_direction(TextDirection::Ltr),
        )
    };
    let limits = Constraints::tight(Size::new(100., 40.));
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(false)).unwrap();
    tree.layout(limits).unwrap();
    let key = Key::Global(child_key);
    let child = tree.element_with_key(&key).unwrap();
    assert_eq!(tree.element_bounds(child).unwrap().origin.x, 0.);

    for (right, x) in [(true, 50.), (false, 0.), (true, 50.)] {
        tree.update(root, scene(right)).unwrap();
        tree.layout(limits).unwrap();
        assert_eq!(tree.element_with_key(&key), Some(child));
        assert_eq!(tree.element_bounds(child).unwrap().origin.x, x);
        tree.verify_invariants().unwrap();
    }
}
