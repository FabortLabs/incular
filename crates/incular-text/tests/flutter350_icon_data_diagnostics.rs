use incular_core::{
    DiagnosticsNode, DiagnosticsSerializationDelegate, DiagnosticsSerializationOptions,
};
use incular_text::{IconData, IconDataProperty};
use serde_json::{Map, Value, json};

#[test]
fn icon_codec_exposes_a_numeric_code_point_only_when_an_icon_exists() {
    let present = IconDataProperty::new("foo", Some(IconData::new(101010).font_family("example")));
    let details = present.to_json_map(&());
    assert_eq!(details["type"], "IconDataProperty");
    assert_eq!(details["propertyType"], "IconData");
    assert_eq!(details["name"], "foo");
    assert_eq!(details["valueProperties"], json!({"codePoint": 101010}));
    assert_eq!(details["description"], "IconData(U+18A92)");
    let absent = IconDataProperty::new("foo", None);
    assert!(!absent.to_json_map(&()).contains_key("valueProperties"));
}

struct Inspector;

impl DiagnosticsSerializationDelegate for Inspector {
    fn additional_properties(&self, _: &DiagnosticsNode) -> Map<String, Value> {
        Map::from_iter([
            ("inspector".into(), json!("custom")),
            ("valueProperties".into(), json!({"codePoint": 0})),
        ])
    }
}

#[test]
fn icon_property_uses_the_diagnostic_delegate_without_losing_its_domain_value() {
    let property = IconDataProperty::new("name", Some(IconData::new(0x41))).show_name(false);
    let tree = property.diagnostics_node();
    assert_eq!(tree.node_type(), "IconDataProperty");
    let json = property.to_json_map(&Inspector);
    assert_eq!(json["valueProperties"]["codePoint"], 65);
    assert_eq!(json["showName"], false);
    assert_eq!(json["inspector"], "custom");
    let compact = tree.to_json_iterative(DiagnosticsSerializationOptions::default(), &());
    assert!(!compact.contains_key("valueProperties"));
}
