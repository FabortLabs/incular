use incular_core::DiagnosticsSerializationOptions;
use incular_widgets::{DevToolsDeepLinkProperty, dev_tools_inspector_uri};
use serde_json::{Value, json};

#[test]
fn inspector_deep_link_matches_the_pinned_navigation_uri() {
    assert_eq!(
        dev_tools_inspector_uri(
            "http://127.0.0.1:9100",
            "http://127.0.0.1:55269/798ay5al_FM=/",
            "inspector-0",
        )
        .as_deref(),
        Some(
            "http://127.0.0.1:9100/#/inspector?uri=http%3A%2F%2F127.0.0.1%3A55269%2F798ay5al_FM%3D%2F&inspectorRef=inspector-0"
        ),
    );
}

#[test]
fn deep_link_property_preserves_its_description_and_typed_url_separately() {
    let node =
        DevToolsDeepLinkProperty::new("description of the deep link", "http://the-deeplink/");
    assert_eq!(node.to_string(), "description of the deep link");
    assert_eq!(node.name(), "");
    assert_eq!(node.value(), "http://the-deeplink/");
    assert_eq!(
        Value::Object(
            node.to_diagnostics_node()
                .to_json(DiagnosticsSerializationOptions::default(), &())
        ),
        json!({
            "description": "description of the deep link",
            "type": "DevToolsDeepLinkProperty",
            "name": "",
            "style": "singleLine",
            "allowNameWrap": true,
            "missingIfNull": false,
            "propertyType": "String",
            "defaultLevel": "info",
            "value": "http://the-deeplink/",
        })
    );
}

#[test]
fn nested_endpoint_and_object_reference_cannot_escape_the_fragment_arguments() {
    let connection = "ws://127.0.0.1:55269/a%2Fb/?option=x+y&other=%23#é";
    let reference = "inspector-1&notASeparateArg=1";
    let link = dev_tools_inspector_uri(
        "https://tools.example.test/project/?stale=1#old-route",
        connection,
        reference,
    )
    .unwrap();
    let parsed = url::Url::parse(&link).unwrap();
    assert_eq!(parsed.path(), "/project/");
    assert!(parsed.query().is_none());
    let args = parsed
        .fragment()
        .unwrap()
        .strip_prefix("/inspector?")
        .unwrap();
    let args = url::form_urlencoded::parse(args.as_bytes()).collect::<Vec<_>>();
    assert_eq!(args.len(), 2);
    assert_eq!(args[0].0, "uri");
    assert_eq!(args[0].1, connection);
    assert_eq!(args[1].0, "inspectorRef");
    assert_eq!(args[1].1, reference);
    assert!(dev_tools_inspector_uri("not an address", connection, reference).is_none());
    assert!(dev_tools_inspector_uri("file:///tmp/inspector", connection, reference).is_none());
}
