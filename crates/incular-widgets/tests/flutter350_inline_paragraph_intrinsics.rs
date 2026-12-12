use incular_config::{Alignment, Axis, Constraints, TextDirection};
use incular_core::Size;
use incular_text::{
    RichText, TextEngine, TextScaler, TextSpan, TextStyle, WidgetSpan, WidgetSpanAlignment,
};
use incular_widgets::{
    Center, Directionality, IntrinsicWidth, OverflowBox, RichParagraph, SizedBox, Text, Widget,
    Wrap,
    internal::{Key, WidgetTree},
};

const FAMILY: &str = "FlutterTest inline intrinsics";

fn pinned_tree() -> Option<WidgetTree> {
    let font = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH")?;
    let mut engine = TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as(FAMILY, std::fs::read(font).unwrap()));
    Some(WidgetTree::with_text_engine(engine))
}

fn viewport() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

#[test]
fn paragraph_with_a_vertical_inline_wrap_has_distinct_min_and_max_widths() {
    let Some(mut tree) = pinned_tree() else {
        return;
    };
    let key = Key::from("RichText");
    let span = TextSpan::new("")
        .style(
            TextStyle::default()
                .font_family(FAMILY)
                .font_size(16.)
                .line_height_multiplier(1.),
        )
        .child(TextSpan::new("S "))
        .child(WidgetSpan::new(15).alignment(WidgetSpanAlignment::TextTop))
        .child(TextSpan::new(" E"));
    let wrap = Wrap::new([
        SizedBox::new().width(200.).height(100.),
        SizedBox::new().width(200.).height(30.),
    ])
    .direction(Axis::Vertical);
    let paragraph =
        Widget::from(RichParagraph::new(RichText::new(span)).child(15, wrap)).with_key(key.clone());
    let root = Directionality::new(
        TextDirection::Ltr,
        Center::new(
            SizedBox::new()
                .height(100.)
                .child(IntrinsicWidth::new(paragraph)),
        ),
    );
    tree.mount(root.into()).unwrap();
    tree.layout(viewport()).unwrap();
    let element = tree.element_with_key(&key).unwrap();
    let render = tree.render_id(element).unwrap();
    assert_eq!(tree.element_layout_size(element).unwrap().width, 264.);
    assert_eq!(tree.max_intrinsic_width(render, 0.), Some(264.));
    assert_eq!(tree.min_intrinsic_width(render, 0.), Some(200.));
    assert_eq!(tree.max_intrinsic_width(render, f32::INFINITY), Some(264.));
}

#[test]
fn nested_scaled_span_intrinsics_do_not_relayout_the_live_child() {
    let Some(mut tree) = pinned_tree() else {
        return;
    };
    let key = Key::from("RichText");
    let child_key = Key::from("one two");
    let make = |scale, max_width| -> Widget {
        let text =
            Widget::from(Text::new("one two").style(TextStyle::default().font_family(FAMILY)))
                .with_key(child_key.clone());
        let span = TextSpan::new("").child(WidgetSpan::new(19));
        let native = RichParagraph::new(RichText::new(span).text_scaler(TextScaler::linear(scale)))
            .child(19, text);
        let paragraph = Widget::from(native).with_key(key.clone());
        Directionality::new(
            TextDirection::Ltr,
            Center::new(
                OverflowBox::new(paragraph)
                    .alignment(Alignment::TOP_LEFT)
                    .max_width(max_width),
            ),
        )
        .into()
    };
    let root = tree.mount(make(1., 100.)).unwrap();
    let mut ids = None;
    for (scale, max_width, width, height) in [
        (1., 100., None, Some(14.)),
        (2., 100., None, Some(56.)),
        (1., 1000., Some(98.), None),
        (2., 1000., Some(196.), None),
    ] {
        tree.update(root, make(scale, max_width)).unwrap();
        tree.layout(viewport()).unwrap();
        let paragraph = tree.element_with_key(&key).unwrap();
        let render = tree.render_id(paragraph).unwrap();
        let child = tree.element_with_key(&child_key).unwrap();
        assert_eq!((render, child), *ids.get_or_insert((render, child)));
        let live_bounds = tree.element_bounds(paragraph).unwrap();
        let live_child = tree.element_bounds(child).unwrap();
        let live_layout = tree.text_layout(render).unwrap() as *const incular_text::TextLayout;
        if let Some(height) = height {
            assert_eq!(tree.min_intrinsic_height(render, 100.), Some(height));
            assert_eq!(tree.max_intrinsic_height(render, 100.), Some(height));
            assert_eq!(
                tree.dry_layout_size(render, Constraints::at_most(100., f32::INFINITY))
                    .unwrap()
                    .height,
                height
            );
        }
        if let Some(width) = width {
            assert_eq!(tree.max_intrinsic_width(render, 1000.), Some(width));
        }
        assert_eq!(tree.element_bounds(paragraph), Some(live_bounds));
        assert_eq!(tree.element_bounds(child), Some(live_child));
        assert_eq!(
            tree.text_layout(render).unwrap() as *const incular_text::TextLayout,
            live_layout
        );
    }
}
