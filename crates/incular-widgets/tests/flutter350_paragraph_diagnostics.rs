use std::collections::BTreeMap;

use incular_config::{Constraints, Locale, TextDirection};
use incular_core::{DiagnosticLevel, DiagnosticsSerializationOptions, Size};
use incular_widgets::{
    DefaultTextStyle, RichParagraph, RichText, Text, TextAlign, TextOverflow, TextSpan, TextStyle,
    Widget,
    internal::{ElementId, WidgetTree},
};

const TEXT: &str =
    "I polished up that handle so carefullee\nThat now I am the Ruler of the Queen's Navee!";

fn diagnostics(tree: &WidgetTree, element: ElementId) -> BTreeMap<String, String> {
    let node = tree.element_diagnostics(element).unwrap();
    let options = DiagnosticsSerializationOptions::default();
    node.properties()
        .iter()
        .filter_map(|property| {
            let json = property.to_json(options.clone(), &());
            Some((
                json["name"].as_str()?.to_owned(),
                json["description"].as_str()?.to_owned(),
            ))
        })
        .collect()
}

fn explicit(direction: TextDirection, locale: Locale, narrow: bool) -> Widget {
    let rich = RichText::new(TextSpan::new(TEXT));
    let rich = if narrow {
        rich.soft_wrap(false)
            .overflow(TextOverflow::Ellipsis)
            .max_lines(Some(2))
    } else {
        rich
    };
    RichParagraph::new(rich)
        .text_direction(direction)
        .locale(locale)
        .into()
}

#[test]
fn paragraph_reports_real_settings_before_its_first_layout_and_after_update() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(explicit(
            TextDirection::Ltr,
            "ja-JP".parse().unwrap(),
            false,
        ))
        .unwrap();
    assert_eq!(tree.parent(root), None);
    let before = diagnostics(&tree, root);
    assert!(before["renderObject"].starts_with("RenderParagraph"));
    assert!(!before.contains_key("constraints"));
    assert!(!before.contains_key("size"));
    for (name, expected) in [
        ("text", TEXT),
        ("textAlign", "start"),
        ("resolvedTextAlign", "left"),
        ("textDirection", "ltr"),
        ("softWrap", "wrapping at box width"),
        ("overflow", "clip"),
        ("locale", "ja-JP"),
        ("maxLines", "unlimited"),
    ] {
        assert_eq!(
            before.get(name).map(String::as_str),
            Some(expected),
            "{name}"
        );
    }
    assert_eq!(diagnostics(&tree, root), before);
    assert!(
        tree.element_diagnostics(root)
            .unwrap()
            .to_string_deep(DiagnosticLevel::Info)
            .contains("locale: ja-JP")
    );

    let bounds = Size::new(400., 120.);
    tree.layout(Constraints::tight(bounds)).unwrap();
    let render = tree.render_id(root).unwrap();
    let laid_out = diagnostics(&tree, root);
    assert!(laid_out.contains_key("constraints"));
    assert!(laid_out.contains_key("size"));
    assert_eq!(tree.render_size(render), Some(bounds));

    tree.update(
        root,
        explicit(TextDirection::Rtl, "zh-HK".parse().unwrap(), true),
    )
    .unwrap();
    tree.layout(Constraints::tight(bounds)).unwrap();
    assert_eq!(tree.render_id(root), Some(render));
    let updated = diagnostics(&tree, root);
    for (name, expected) in [
        ("textAlign", "start"),
        ("resolvedTextAlign", "right"),
        ("textDirection", "rtl"),
        ("softWrap", "no wrapping"),
        ("overflow", "ellipsis"),
        ("locale", "zh-HK"),
        ("maxLines", "2"),
    ] {
        assert_eq!(
            updated.get(name).map(String::as_str),
            Some(expected),
            "{name}"
        );
    }
}

#[test]
fn inherited_alignment_is_reported_before_resolving_right_to_left() {
    let child =
        Widget::from(Text::new("A").text_direction(TextDirection::Rtl)).with_key("inherited");
    let mut tree = WidgetTree::new();
    tree.mount(
        DefaultTextStyle::new(TextStyle::new(), child)
            .text_align(TextAlign::End)
            .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(Size::new(100., 50.)))
        .unwrap();
    let id = tree.element_with_key(&"inherited".into()).unwrap();
    let values = diagnostics(&tree, id);
    assert_eq!(values.get("textAlign").map(String::as_str), Some("end"));
    assert_eq!(
        values.get("resolvedTextAlign").map(String::as_str),
        Some("left")
    );
    assert_eq!(values.get("textDirection").map(String::as_str), Some("rtl"));
    assert!(!values.contains_key("locale"));
}
