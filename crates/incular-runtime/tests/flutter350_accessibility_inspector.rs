//! Mounted comparisons for Flutter 3.50.0 accessibility_inspector_test.dart.
use incular_config::{
    Alignment, Constraints, EdgeInsets, RuntimeEnvironment, TargetPlatform, TextDirection,
};
use incular_core::{Matrix4, Size};
use incular_runtime::{FlutterAccessibilityInspector, Runtime};
use incular_semantics::SemanticRole;
use incular_widgets::{
    Center, Column, Directionality, Padding, Semantics, SizedBox, Transform, Widget,
    internal::ExplicitSemantics,
};
use serde_json::{Map, Value, json};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn frame(runtime: &mut Runtime) {
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
}

fn mounted(child: impl Into<Widget>) -> Runtime {
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, child).into()).unwrap();
    runtime.set_environment(RuntimeEnvironment {
        viewport: VIEW,
        ..Default::default()
    });
    runtime.set_platform_semantics_enabled(false);
    frame(&mut runtime);
    runtime
}

fn labeled<'a>(data: &'a Map<String, Value>, label: &str) -> &'a Value {
    data.values()
        .find(|node| {
            node["label"]
                .as_str()
                .is_some_and(|text| text.contains(label))
        })
        .unwrap_or_else(|| panic!("missing {label:?}: {data:?}"))
}

fn contains(node: &Value, field: &str, value: Value) {
    assert!(node[field].as_array().unwrap().contains(&value), "{node}");
}

#[test]
fn tree_reports_real_nodes_in_both_orders_after_the_first_semantics_frame() {
    let button = Semantics::new(SizedBox::square(48.))
        .label("Child Node 1")
        .button(true)
        .tooltip("This is a tooltip");
    let stepper = Semantics::new(SizedBox::square(48.))
        .label("Child Node 2")
        .value("42")
        .increased_value("43")
        .decreased_value("41")
        .on_increase(|| {})
        .on_decrease(|| {});
    let scaled = Transform::scale(
        2.,
        Semantics::new(SizedBox::square(48.)).label("Child Node 3"),
    );
    let scene = Semantics::new(Column::new([
        Widget::from(button),
        Widget::from(stepper),
        Widget::from(scaled),
    ]))
    .label("Root Node")
    .container(true)
    .explicit_child_nodes(true);
    let mut runtime = mounted(scene);
    let mut inspector = FlutterAccessibilityInspector::default();
    assert_eq!(
        inspector.get_semantics_tree(&mut runtime)["error"],
        "Semantics not enabled."
    );
    let mut reply = inspector.enable_semantics(&mut runtime);
    assert!(reply.is_empty());
    reply.insert("type".into(), json!("_extensionType"));
    assert!(inspector.enable_semantics(&mut runtime).is_empty());
    assert_eq!(
        inspector.get_semantics_tree(&mut runtime)["error"],
        "rootSemanticsNode is null, needs a frame."
    );
    assert!(runtime.frame_requested());
    frame(&mut runtime);
    let response = inspector.get_semantics_tree(&mut runtime);
    assert!(!response.contains_key("error"));
    assert!(!response.contains_key("issues"));
    let data = response["data"].as_object().unwrap();
    let root = labeled(data, "Root Node");
    let button = labeled(data, "Child Node 1");
    let stepper = labeled(data, "Child Node 2");
    let scaled = labeled(data, "Child Node 3");
    assert_eq!(data[&root["id"].as_u64().unwrap().to_string()], *root);
    contains(button, "flags", json!("isButton"));
    assert_eq!(button["tooltip"], "This is a tooltip");
    assert_eq!(stepper["value"], "42");
    assert_eq!(stepper["increasedValue"], "43");
    assert_eq!(stepper["decreasedValue"], "41");
    contains(stepper, "actions", json!("increase"));
    contains(stepper, "actions", json!("decrease"));
    assert_eq!(scaled["rect"]["width"].as_f64(), Some(48.));
    assert_eq!(scaled["rect"]["height"].as_f64(), Some(48.));
    let transform = scaled["transform"].as_array().unwrap();
    assert_eq!(transform.len(), 16);
    assert_eq!(transform[0].as_f64(), Some(2.));
    assert_eq!(transform[5].as_f64(), Some(2.));
    let (_, published) = runtime
        .tree()
        .semantics()
        .iter()
        .find(|(_, node)| node.label.as_deref() == Some("Child Node 3"))
        .unwrap();
    assert_eq!(published.bounds.size, Size::new(96., 96.));
    for field in ["childrenInTraversalOrder", "childrenInHitTestOrder"] {
        for child in [button, stepper, scaled] {
            contains(root, field, child["id"].clone());
        }
    }

    let screen_reader = runtime.ensure_semantics();
    let mut reply = inspector.dispose_semantics();
    assert!(reply.is_empty());
    reply.insert("type".into(), json!("_extensionType"));
    assert_eq!(inspector.get_semantics_tree(&mut runtime), response);
    drop(screen_reader);
    assert_eq!(
        inspector.get_semantics_tree(&mut runtime)["error"],
        "Semantics not enabled."
    );
}

#[test]
fn three_rules_reference_the_same_mounted_tree_as_the_plain_query() {
    let small = Semantics::new(SizedBox::square(20.)).on_tap(|| {});
    let image = Semantics::new(SizedBox::square(50.)).image(true);
    let valid = Semantics::new(SizedBox::square(48.))
        .button(true)
        .label("Accessible Button")
        .on_tap(|| {});
    let mut runtime = mounted(Padding::all(50., Column::new([small, image, valid])));
    let mut inspector = FlutterAccessibilityInspector::for_platform(TargetPlatform::Android);
    inspector.enable_semantics(&mut runtime);
    frame(&mut runtime);
    let plain = inspector.get_semantics_tree(&mut runtime);
    let report = inspector.get_issues_and_semantics_tree(&mut runtime);
    assert_eq!(report["data"], plain["data"]);
    let data = report["data"].as_object().unwrap();
    let issues = report["issues"].as_array().unwrap();
    let small_id = issues
        .iter()
        .find(|issue| issue["rule"] == "minimumTapTarget")
        .unwrap()["nodeId"]
        .clone();
    let image_id = data
        .values()
        .find(|node| {
            node["flags"]
                .as_array()
                .unwrap()
                .contains(&json!("isImage"))
        })
        .unwrap()["id"]
        .clone();
    let valid_id = &labeled(data, "Accessible Button")["id"];
    for (rule, contents) in [
        ("minimumTapTarget", "expected tap target size"),
        (
            "labeledTapTarget",
            "expected tappable node to have semantic label",
        ),
        (
            "unlabeledLeafNode",
            "expected leaf semantics node to have a label, value, hint, or tooltip",
        ),
    ] {
        let issue = issues
            .iter()
            .find(|issue| issue["rule"] == rule && issue["nodeId"] == small_id)
            .unwrap_or_else(|| panic!("{rule}: {issues:?}"));
        assert!(issue["description"].as_str().unwrap().contains(contents));
    }
    // The pinned rule ignores a passive image flag by itself.
    assert!(issues.iter().all(|issue| issue["nodeId"] != image_id));
    assert!(issues.iter().all(|issue| &issue["nodeId"] != valid_id
        && data.contains_key(&issue["nodeId"].as_u64().unwrap().to_string())));
}

#[test]
fn forty_five_pixels_pass_on_ios_but_not_android() {
    let mut runtime = mounted(Center::new(
        Semantics::new(SizedBox::square(45.))
            .container(true)
            .label("45 px")
            .on_tap(|| {}),
    ));
    let mut android = FlutterAccessibilityInspector::for_platform(TargetPlatform::Android);
    android.enable_semantics(&mut runtime);
    frame(&mut runtime);
    let ios = FlutterAccessibilityInspector::for_platform(TargetPlatform::Ios);
    assert_eq!(
        android.get_issues_and_semantics_tree(&mut runtime)["issues"][0]["rule"],
        "minimumTapTarget"
    );
    assert_eq!(
        ios.get_issues_and_semantics_tree(&mut runtime)["issues"],
        json!([])
    );
}

#[test]
fn nested_geometry_keeps_each_transform_relative_to_its_semantic_parent() {
    let leaf = Semantics::new(SizedBox::new().width(40.).height(30.)).label("Leaf");
    let parent_content = Padding::new(
        EdgeInsets::only(11., 13., 0., 0.),
        Transform::scale(0.5, leaf).alignment(Alignment::TOP_LEFT),
    );
    let parent = Semantics::new(parent_content)
        .container(true)
        .explicit_child_nodes(true)
        .label("Parent");
    let root = Semantics::new(Center::new(
        Transform::scale(2., parent).alignment(Alignment::TOP_LEFT),
    ))
    .container(true)
    .explicit_child_nodes(true)
    .label("Root");
    let mut runtime = mounted(root);
    let mut inspector = FlutterAccessibilityInspector::default();
    inspector.enable_semantics(&mut runtime);
    frame(&mut runtime);
    let reply = inspector.get_semantics_tree(&mut runtime);
    let data = reply["data"].as_object().unwrap();
    let parent = labeled(data, "Parent");
    let leaf = labeled(data, "Leaf");
    contains(parent, "childrenInTraversalOrder", leaf["id"].clone());
    assert_eq!(
        parent["rect"],
        json!({"left":0.0,"top":0.0,"width":51.0,"height":43.0})
    );
    assert_eq!(parent["transform"][0].as_f64(), Some(2.));
    assert_eq!(
        leaf["rect"],
        json!({"left":0.0,"top":0.0,"width":40.0,"height":30.0})
    );
    assert_eq!(
        leaf["transform"],
        json!([
            0.5, 0., 0., 0., 0., 0.5, 0., 0., 0., 0., 1., 0., 11., 13., 0., 1.
        ])
    );
}

#[test]
fn a_depth_transform_keeps_published_window_bounds_without_a_fake_affine_matrix() {
    let leaf = Semantics::new(SizedBox::square(48.)).label("depth");
    let mut runtime = mounted(Center::new(
        Transform::from_matrix4(Matrix4::translation(0., 0., 30.), leaf).unwrap(),
    ));
    let mut inspector = FlutterAccessibilityInspector::default();
    inspector.enable_semantics(&mut runtime);
    frame(&mut runtime);
    let reply = inspector.get_semantics_tree(&mut runtime);
    let node = labeled(reply["data"].as_object().unwrap(), "depth");
    assert_eq!(node["rectSpace"], "window");
    assert!(node.get("transform").is_none());
    assert_eq!(node["rect"]["width"].as_f64(), Some(48.));
}

#[test]
fn an_annotations_own_depth_basis_is_not_replaced_with_a_flat_transform() {
    let base =
        Transform::from_matrix4(Matrix4::translation(0., 0., 30.), SizedBox::square(48.)).unwrap();
    let annotated =
        Widget::from(base).semantics(ExplicitSemantics::new(SemanticRole::Text).label("own depth"));
    let mut runtime = mounted(Center::new(annotated));
    let mut inspector = FlutterAccessibilityInspector::default();
    inspector.enable_semantics(&mut runtime);
    frame(&mut runtime);
    let reply = inspector.get_semantics_tree(&mut runtime);
    let node = labeled(reply["data"].as_object().unwrap(), "own depth");
    assert_eq!(node["rectSpace"], "window");
    assert!(node.get("transform").is_none());
}
