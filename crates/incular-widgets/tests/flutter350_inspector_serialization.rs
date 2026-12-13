//! Pinned Flutter 3.50.0 widget_inspector_test.dart:6200.
use incular_config::{Constraints, CrossAxisAlignment, TextDirection};
use incular_core::{
    DiagnosticsNode, DiagnosticsSerializationDelegate, DiagnosticsSerializationOptions, Size,
};
use incular_widgets::{
    Center, Column, Directionality, SizedBox, Text, Widget, internal::WidgetTree,
};
use serde_json::{Map, Value, json};

struct Additional<F>(F);

impl<F> DiagnosticsSerializationDelegate for Additional<F>
where
    F: Fn(&DiagnosticsNode) -> Option<Map<String, Value>>,
{
    fn additional_properties(&self, node: &DiagnosticsNode) -> Map<String, Value> {
        (self.0)(node).unwrap_or_default()
    }
}

struct WithRender<'a> {
    element: &'a DiagnosticsNode,
    render: &'a DiagnosticsNode,
}

impl DiagnosticsSerializationDelegate for WithRender<'_> {
    fn additional_properties(&self, node: &DiagnosticsNode) -> Map<String, Value> {
        let mut extra = Map::from_iter([("callbackExecuted".into(), json!(true))]);
        if std::ptr::eq(node, self.element) {
            // The same delegate reenters serialization for the render object.
            // Subtree depth is an independent choice for the render payload.
            extra.insert(
                "renderObject".into(),
                self.render
                    .to_json(
                        DiagnosticsSerializationOptions {
                            subtree_depth: 0,
                            include_properties: true,
                        },
                        self,
                    )
                    .into(),
            );
        }
        extra
    }
}

fn serialize_with_render(node: &DiagnosticsNode, render: &DiagnosticsNode) -> Map<String, Value> {
    let options = DiagnosticsSerializationOptions {
        include_properties: true,
        subtree_depth: 1,
    };
    let empty = Additional(|_: &DiagnosticsNode| None);
    assert_eq!(node.to_json(options, &empty), node.to_json(options, &()));
    node.to_json(
        options,
        &WithRender {
            element: node,
            render,
        },
    )
}

#[test]
fn custom_element_serialization_includes_its_mounted_render_and_callbacks() {
    let column = Widget::from(Column::new([Text::new("Hello World!")])).with_key("column");
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, Center::new(column)).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let id = tree.element_with_key(&"column".into()).unwrap();
    let diagnostic = tree.element_diagnostics(id).unwrap();
    let render = tree
        .render_flex_diagnostics(tree.render_id(id).unwrap())
        .unwrap();
    let json = serialize_with_render(&diagnostic, &render);
    assert_eq!(json["callbackExecuted"], true);
    assert_eq!(json["widgetRuntimeType"], "Column");
    let nested = json["renderObject"].as_object().unwrap();
    assert_eq!(nested["callbackExecuted"], true);
    assert!(
        nested["description"]
            .as_str()
            .unwrap()
            .starts_with("RenderFlex#")
    );
    assert!(!nested.contains_key("children"));
    assert!(!nested.contains_key("renderObject"));
    assert!(json["children"][0].get("renderObject").is_none());
    let properties = nested["properties"].as_array().unwrap();
    let measured = tree.element_layout_size(id).unwrap();
    assert_eq!(measured.height, 600.);
    assert!(properties.iter().any(|property| {
        property["name"] == "size" && property["description"] == format!("{measured:?}")
    }));
}

#[test]
fn render_snapshots_reflect_current_layout_and_reject_wrong_or_stale_ids() {
    let column = |width, spacing| {
        Column::new([SizedBox::new().width(width).height(23.)])
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .text_direction(TextDirection::Ltr)
            .spacing(spacing)
            .into()
    };
    let mut tree = WidgetTree::new();
    let id = tree.mount(column(31., 2.)).unwrap();
    let render_id = tree.render_id(id).unwrap();
    assert!(
        tree.render_flex_diagnostics(render_id)
            .unwrap()
            .properties()
            .iter()
            .all(|property| {
                let json = property.to_json(DiagnosticsSerializationOptions::default(), &());
                json["name"] != "size"
            })
    );
    let child = tree.children(id).unwrap()[0];
    assert!(
        tree.render_flex_diagnostics(tree.render_id(child).unwrap())
            .is_none()
    );

    let bounds = Constraints::at_most(100., 70.);
    for (width, spacing) in [(31., 2.), (46., 5.)] {
        tree.update(id, column(width, spacing)).unwrap();
        tree.layout(bounds).unwrap();
        assert_eq!(tree.render_id(id), Some(render_id));
        assert_eq!(tree.element_layout_size(id), Some(Size::new(width, 70.)));
        let element = tree.element_diagnostics(id).unwrap();
        let render = tree.render_flex_diagnostics(render_id).unwrap();
        let json = serialize_with_render(&element, &render);
        let properties = json["renderObject"]["properties"].as_array().unwrap();
        assert!(properties.iter().any(|p| {
            p["name"] == "size" && p["description"] == format!("{:?}", Size::new(width, 70.))
        }));
        assert!(
            properties
                .iter()
                .any(|p| p["name"] == "spacing" && p["value"] == spacing)
        );
    }
    tree.mount(SizedBox::square(20.).into()).unwrap();
    assert!(tree.render_flex_diagnostics(render_id).is_none());
}
