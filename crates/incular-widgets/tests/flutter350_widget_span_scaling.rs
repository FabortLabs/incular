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

#[test]
fn paragraph_semantics_interleave_scaled_inline_child_with_link_and_spoken_fragments() {
    use incular_core::{Color, Rect};
    use incular_semantics::{Role, SemanticActionKind};
    use incular_text::{TextSpanGesture, TextSpanGestureKind};
    let Some(path) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    let mut engine = TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as("FlutterTest", std::fs::read(path).unwrap()));
    let style = TextStyle::default()
        .font_family("FlutterTest")
        .color(Color::BLACK);
    let inline = RichParagraph::new(RichText::new(
        TextSpan::new("INTERRUPTION").style(style.clone()),
    ))
    .text_direction(TextDirection::Rtl);
    let inline_key = Key::from("semantics inline child");
    let inline = SizedBox::new()
        .width(20.)
        .height(40.)
        .child(Widget::from(inline).with_key(inline_key.clone()));
    let link =
        TextSpan::new("pebble").recognizer(TextSpanGesture::new(TextSpanGestureKind::Tap, || {}));
    let span = TextSpan::new("a ")
        .child(link)
        .child(TextSpan::new(" in the "))
        .child(WidgetSpan::new(20))
        .child(TextSpan::new("sky"));
    let scene = |scale| {
        Widget::from(
            Text::rich(span.clone())
                .style(style.clone())
                .text_direction(TextDirection::Ltr)
                .text_scale_factor(scale)
                .inline_child(20, inline.clone()),
        )
    };
    let mut tree = WidgetTree::with_text_engine(engine);
    let element = tree.mount(scene(1.)).unwrap();
    for scale in [1., 2.] {
        tree.update(element, scene(scale)).unwrap();
        tree.layout(viewport()).unwrap();
        tree.update_semantics();
        let graph = tree.semantics();
        let [root] = graph.roots() else {
            panic!("expected one semantic paragraph root")
        };
        let root = graph.node(*root).unwrap();
        assert_eq!(root.bounds.size, Size::new(800., 600.));
        let parts: Vec<_> = root
            .children
            .iter()
            .map(|&id| graph.node(id).unwrap())
            .collect();
        let actual: Vec<_> = parts
            .iter()
            .map(|node| (node.label.as_deref(), node.state.text_direction))
            .collect();
        assert_eq!(
            actual,
            [
                (Some("a "), Some(TextDirection::Ltr)),
                (Some("pebble"), Some(TextDirection::Ltr)),
                (Some(" in the "), Some(TextDirection::Ltr)),
                (Some("INTERRUPTION"), Some(TextDirection::Rtl)),
                (Some("sky"), Some(TextDirection::Ltr)),
            ]
        );
        assert_eq!(parts[1].role, Role::Link);
        assert!(parts[1].supports_action(SemanticActionKind::Activate));
        let inline = tree.element_with_key(&inline_key).unwrap();
        let (transform, measured) = tree.element_geometry(inline).unwrap();
        assert_eq!(measured, Size::new(20., 40.));
        assert_eq!(
            parts[3].bounds,
            transform.transform_rect_bbox(Rect::from_origin_size(Offset::ZERO, measured))
        );
        if scale == 2. {
            let bounds = |x1, y1, x2, y2| {
                Rect::from_origin_size(Offset::new(x1, y1), Size::new(x2 - x1, y2 - y1))
            };
            for (index, expected) in [
                (0, bounds(-4., 48., 60., 84.)),
                (1, bounds(52., 48., 228., 84.)),
                (2, bounds(220., 48., 452., 84.)),
                (4, bounds(484., 48., 576., 84.)),
            ] {
                assert_eq!(parts[index].bounds, expected, "semantic fragment {index}");
            }
        }
    }
}

#[test]
fn a_tap_recognizer_creates_a_link_in_ambient_rich_text() {
    use incular_semantics::{Role, SemanticActionKind};
    use incular_text::{TextSpanGesture, TextSpanGestureKind};
    let mut tree = WidgetTree::new();
    let link =
        TextSpan::new("click me").recognizer(TextSpanGesture::new(TextSpanGestureKind::Tap, || {}));
    tree.mount(
        Text::rich(TextSpan::new("").child(link))
            .text_direction(TextDirection::Ltr)
            .into(),
    )
    .unwrap();
    tree.layout(viewport()).unwrap();
    tree.update_semantics();
    let graph = tree.semantics();
    let [root] = graph.roots() else {
        panic!("expected one rich paragraph boundary")
    };
    let [link] = graph.node(*root).unwrap().children.as_slice() else {
        panic!("expected one link")
    };
    let link = graph.node(*link).unwrap();
    assert_eq!(
        (link.label.as_deref(), link.role, link.state.text_direction),
        (Some("click me"), Role::Link, Some(TextDirection::Ltr))
    );
    assert!(link.supports_action(SemanticActionKind::Activate));
}

#[test]
fn bidi_fragments_keep_logical_order_and_flutter_accessibility_rectangles() {
    use incular_core::Rect;
    use incular_semantics::{Role, SemanticActionKind};
    use incular_text::{TextSpanGesture, TextSpanGestureKind};
    let Some(path) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    let mut engine = TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as("FlutterTest", std::fs::read(path).unwrap()));
    const A: &str = "hello world\u{202b}\u{202e} ";
    const B: &str = "BOY";
    const C: &str = " HOW DO\u{202c} you \u{202e} DO ";
    const D: &str = "SIR";
    const E: &str = "\u{202c}\u{202c} good bye";
    let span = TextSpan::new("")
        .style(TextStyle::default().font_family("FlutterTest"))
        .child(TextSpan::new(A))
        .child(
            TextSpan::new(B)
                .recognizer(TextSpanGesture::new(TextSpanGestureKind::LongPress, || {})),
        )
        .child(TextSpan::new(C))
        .child(TextSpan::new(D).recognizer(TextSpanGesture::new(TextSpanGestureKind::Tap, || {})))
        .child(TextSpan::new(E));
    let rich = RichParagraph::new(RichText::new(span)).text_direction(TextDirection::Ltr);
    let mut tree = WidgetTree::with_text_engine(engine);
    tree.mount(rich.into()).unwrap();
    tree.layout(viewport()).unwrap();
    tree.update_semantics();
    let graph = tree.semantics();
    let [root] = graph.roots() else {
        panic!("expected one rich paragraph boundary")
    };
    let root = graph.node(*root).unwrap();
    assert_eq!(root.bounds.size, Size::new(800., 600.));
    let nodes: Vec<_> = root
        .children
        .iter()
        .map(|&id| graph.node(id).unwrap())
        .collect();
    assert_eq!(
        nodes
            .iter()
            .filter_map(|node| node.label.as_deref())
            .collect::<Vec<_>>(),
        [A, B, C, D, E]
    );
    assert!(nodes[1].supports_action(SemanticActionKind::LongPress));
    assert!(nodes[3].supports_action(SemanticActionKind::Activate));
    assert_eq!(nodes[3].role, Role::Link);
    let geometry = nodes
        .iter()
        .map(|node| (node.state.text_direction, node.bounds))
        .collect::<Vec<_>>();
    let expected = [
        (TextDirection::Ltr, -4., 480.),
        (TextDirection::Rtl, 416., 466.),
        (TextDirection::Rtl, 192., 424.),
        (TextDirection::Rtl, 150., 200.),
        (TextDirection::Rtl, 472., 606.),
    ]
    .map(|(dir, left, right)| {
        (
            Some(dir),
            Rect::from_origin_size(Offset::new(left, -4.), Size::new(right - left, 22.)),
        )
    });
    assert_eq!(geometry, expected);
}
