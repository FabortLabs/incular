//! Rich paragraph diagnostics report the configuration that reaches layout.
use incular_config::{Constraints, TextDirection};
use incular_core::{DiagnosticsSerializationOptions, Size};
use incular_text::{
    Hyphens, RichText, StrutStyle, TextAlign, TextHeightBehavior, TextLeadingDistribution,
    TextOverflow, TextSpan, TextStyle, TextWidthBasis,
};
use incular_widgets::{
    RichParagraph,
    internal::{RenderKind, WidgetTree},
};

#[test]
fn explicit_paragraph_options_are_visible_to_the_inspector_and_used_for_layout() {
    let height = TextHeightBehavior::new(false, true, TextLeadingDistribution::Proportional);
    let rich = RichParagraph::new(
        RichText::new(TextSpan::new("rich text"))
            .text_align(TextAlign::Center)
            .soft_wrap(false)
            .overflow(TextOverflow::Ellipsis)
            .text_scale_factor(1.3)
            .max_lines(Some(1))
            .text_width_basis(TextWidthBasis::LongestLine)
            .hyphens(Hyphens::Hidden),
    )
    .text_direction(TextDirection::Rtl)
    .locale("zh-HK".parse().unwrap())
    .strut_style(StrutStyle::new().font_size(16.))
    .text_height_behavior(height);
    let mut properties = std::collections::BTreeMap::new();
    for property in rich.diagnostic_properties() {
        let json = property.to_json(DiagnosticsSerializationOptions::default(), &());
        properties.insert(
            json["name"].as_str().unwrap().to_owned(),
            json["description"].as_str().unwrap().to_owned(),
        );
    }
    assert_eq!(properties.len(), 12, "{properties:?}");
    for (name, expected) in [
        ("textAlign", "center"),
        ("textDirection", "rtl"),
        ("softWrap", "no wrapping except at line break characters"),
        ("overflow", "ellipsis"),
        ("textScaler", "linear (1.3x)"),
        ("maxLines", "1"),
        ("textWidthBasis", "longestLine"),
        ("text", "\"rich text\""),
        ("locale", "zh_HK"),
        ("strutStyle", "StrutStyle(size: 16.0)"),
        (
            "textHeightBehavior",
            "TextHeightBehavior(applyHeightToFirstAscent: false, applyHeightToLastDescent: true",
        ),
        ("hyphens", "hidden"),
    ] {
        assert!(
            properties[name].contains(expected),
            "{name}: {:?}",
            properties[name]
        );
    }

    let mut tree = WidgetTree::new();
    let root = tree.mount(rich.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let render = tree.render_id(root).unwrap();
    let Some(RenderKind::Text {
        style,
        align,
        text_direction,
        overflow,
        max_lines,
        hyphens,
        height_behavior,
        spans,
        strut,
        ..
    }) = tree.render_object_kind(render)
    else {
        panic!("mounted rich paragraph")
    };
    assert_eq!(
        (*align, *text_direction, *overflow, *max_lines, *hyphens),
        (
            TextAlign::Center,
            TextDirection::Rtl,
            TextOverflow::Ellipsis,
            Some(1),
            Hyphens::Hidden
        )
    );
    assert_eq!(height_behavior, &height);
    assert_eq!(style.locale.as_deref(), Some("zh-HK"));
    assert_eq!(
        spans.as_ref().unwrap()[0].style.locale.as_deref(),
        Some("zh-HK")
    );
    assert!((strut.as_ref().unwrap().font_size.unwrap() - 20.8).abs() < 0.0001);
}

#[test]
fn a_span_can_override_the_paragraph_shaping_locale_without_relabeling_its_sibling() {
    let span = TextSpan::new("parent")
        .child(TextSpan::new("child").style(TextStyle::new().locale("ja-JP")));
    let rich = RichParagraph::new(RichText::new(span))
        .text_direction(TextDirection::Ltr)
        .locale("zh-HK".parse().unwrap());
    let mut tree = WidgetTree::new();
    let root = tree.mount(rich.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let render = tree.render_id(root).unwrap();
    let Some(RenderKind::Text {
        spans: Some(spans), ..
    }) = tree.render_object_kind(render)
    else {
        panic!("mounted attributed paragraph")
    };
    assert_eq!(
        spans
            .iter()
            .map(|span| span.style.locale.as_deref())
            .collect::<Vec<_>>(),
        [Some("zh-HK"), Some("ja-JP")],
    );
}
