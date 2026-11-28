use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Size};
use incular_text::{RichText, TextEngine, TextSpan, TextStyle, WidgetSpan};
use incular_widgets::{
    Center, Directionality, RichParagraph, Row, SizedBox, Text, Widget,
    internal::{Key, WidgetTree},
};

fn viewport() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

#[test]
fn inline_widget_reflows_at_unscaled_width_then_scales_layout_and_hits() {
    let Some(path) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    let mut engine = TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as("FlutterTest", std::fs::read(path).unwrap()));
    let style = TextStyle::default().font_family("FlutterTest");
    let raw_child = RichParagraph::new(RichText::new(
        TextSpan::new("widget should be truncated").style(style.clone()),
    ))
    .text_direction(TextDirection::Ltr);
    let child_key = Key::from("inline child");
    let child = Widget::from(raw_child).with_key(child_key.clone());
    let parent_key = Key::from("inline parent");
    let build = |factor| -> Widget {
        Center::new(
            Widget::from(
                Text::rich(TextSpan::new("").child(WidgetSpan::new(9)))
                    .style(style.clone())
                    .text_direction(TextDirection::Ltr)
                    .text_scale_factor(factor)
                    .inline_child(9, child.clone()),
            )
            .with_key(parent_key.clone()),
        )
        .into()
    };
    let mut tree = WidgetTree::with_text_engine(engine);
    let root = tree.mount(build(1.)).unwrap();
    tree.layout(viewport()).unwrap();
    let parent = tree.element_with_key(&parent_key).unwrap();
    let child_element = tree.element_with_key(&child_key).unwrap();
    let first = tree.element_layout_size(parent).unwrap().height;
    assert_eq!(first, 14.);
    tree.update(root, build(5.)).unwrap();
    tree.layout(viewport()).unwrap();
    assert_eq!(tree.element_with_key(&parent_key), Some(parent));
    assert_eq!(tree.element_with_key(&child_key), Some(child_element));
    assert_eq!(tree.element_layout_size(child_element).unwrap().height, 42.);
    assert_eq!(
        tree.element_layout_size(parent).unwrap().height,
        first * 5. * 3.
    );
    let (child_transform, _) = tree.element_geometry(child_element).unwrap();
    let [sx, _, _, sy, _, _] = child_transform.coefficients();
    assert_eq!((sx, sy), (5., 5.));

    let child_bounds = tree.element_bounds(child_element).unwrap();
    let bottom_middle = child_bounds.origin + Offset::new(child_bounds.size.width * 0.5, 190.);
    assert_eq!(tree.hit_test(bottom_middle), tree.render_id(child_element));
}

#[test]
fn a_fractional_span_scale_cannot_round_the_box_past_its_constraint() {
    let width = 502.5454545454545_f64 as f32;
    let key = Key::from("fractional span parent");
    let row = Row::new(std::iter::empty::<Widget>());
    let text = Widget::from(
        Text::rich(WidgetSpan::new(17))
            .text_scale_factor(0.95)
            .inline_child(17, row),
    )
    .with_key(key.clone());
    let root = Directionality::new(
        TextDirection::Ltr,
        Center::new(SizedBox::new().width(width).child(text)),
    );
    let mut tree = WidgetTree::new();
    tree.mount(root.into()).unwrap();
    tree.layout(viewport()).unwrap();
    let element = tree.element_with_key(&key).unwrap();
    let size = tree.element_layout_size(element).unwrap();
    assert_eq!(size.width, width);
    assert!(size.height.is_finite());
}
