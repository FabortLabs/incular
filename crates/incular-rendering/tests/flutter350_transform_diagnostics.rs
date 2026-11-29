use incular_core::{DiagnosticLevel, DiagnosticsNode, DiagnosticsTreeStyle};
use incular_rendering::{Matrix4, TransformProperty, debug_describe_transform};

#[test]
fn transform_description_lays_out_rows() {
    assert_eq!(
        debug_describe_transform(Some(&Matrix4::IDENTITY)),
        [
            "[0] 1.0,0.0,0.0,0.0",
            "[1] 0.0,1.0,0.0,0.0",
            "[2] 0.0,0.0,1.0,0.0",
            "[3] 0.0,0.0,0.0,1.0",
        ]
    );
    assert_eq!(debug_describe_transform(None), ["null"]);
}

#[test]
fn transform_property_preserves_data_and_uses_parent_layout() {
    let matrix = Matrix4::scale(2., 2., 2.);
    let property = TransformProperty::new("transform", Some(matrix));
    let sparse = concat!(
        "transform:\n",
        "  [0] 2.0,0.0,0.0,0.0\n",
        "  [1] 0.0,2.0,0.0,0.0\n",
        "  [2] 0.0,0.0,2.0,0.0\n",
        "  [3] 0.0,0.0,0.0,1.0"
    );
    let compact = "transform: [2.0,0.0,0.0,0.0; 0.0,2.0,0.0,0.0; 0.0,0.0,2.0,0.0; 0.0,0.0,0.0,1.0]";
    assert_eq!(property.name(), "transform");
    assert_eq!(property.value(), Some(&matrix));
    assert_eq!(property.to_string(), sparse);
    assert_eq!(format!("{property:#}"), compact);

    let null = TransformProperty::new("transform", None);
    assert_eq!(null.name(), "transform");
    assert_eq!(null.value(), None);
    assert_eq!(null.to_string(), "transform: null");
    assert_eq!(format!("{null:#}"), "transform: null");
    let default_null = null.default_value(None);
    assert_eq!(default_null.effective_level(), DiagnosticLevel::Fine);
    assert_eq!(default_null.value(), None);
    assert_eq!(default_null.to_string(), "transform: null");

    let property_node = DiagnosticsNode::property(&*property);
    assert_eq!(property_node.node_type(), "TransformProperty");
    if cfg!(debug_assertions) {
        let parent = DiagnosticsNode::new("scene", "Scene")
            .style(DiagnosticsTreeStyle::SingleLine)
            .with_properties(vec![property_node]);
        assert_eq!(
            parent.to_string_deep(DiagnosticLevel::Info).trim_end(),
            format!("scene({compact})"),
        );
    }
}

#[test]
fn translation_and_perspective_stay_in_different_rows() {
    let transform = Matrix4::from_columns([
        1., 0., 0., 0.25, 0., 2., 0., 0.5, 0., 0., 3., 0., -4., 5., 6., 1.,
    ]);
    let actual = debug_describe_transform(Some(&transform));
    assert_eq!(actual[0], "[0] 1.0,0.0,0.0,-4.0");
    assert_eq!(actual[1], "[1] 0.0,2.0,0.0,5.0");
    assert_eq!(actual[2], "[2] 0.0,0.0,3.0,6.0");
    assert_eq!(actual[3], "[3] 0.3,0.5,0.0,1.0");
}
