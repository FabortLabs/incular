//! Native result envelope and request validation for mounted accessibility rules.

use std::collections::HashMap;

use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{Size, time::Instant};
use incular_runtime::{FlutterAccessibilityEvaluationError as Error, Runtime};
use incular_widgets::{Center, Semantics, SizedBox};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn parameters(items: &[(&str, &str)]) -> HashMap<String, String> {
    items
        .iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect()
}

fn mounted_target(size: f32, label: Option<&str>) -> Runtime {
    let node = Semantics::new(SizedBox::square(size))
        .container(true)
        .on_tap(|| {});
    let node = label.map_or(node.clone(), |label| node.label(label));
    let mut runtime = Runtime::new(Center::new(node).into()).unwrap();
    runtime.set_environment(RuntimeEnvironment {
        viewport: VIEW,
        ..Default::default()
    });
    runtime.set_platform_semantics_enabled(true);
    runtime
        .run_frame_at(Constraints::tight(VIEW), Instant::now())
        .unwrap();
    runtime
}

#[test]
fn request_reports_one_mounted_tap_size_violation_and_honors_the_parameter() {
    let runtime = mounted_target(40., Some("small button"));
    let args = |size| parameters(&[("type", "minimumTapTarget"), ("targetSize", size)]);
    let response = runtime
        .flutter_accessibility_evaluations(&args("48.0"), None)
        .unwrap();
    let [finding] = response.result.as_slice() else {
        panic!("{response:?}")
    };
    assert!(finding.message.contains("expected tap target size"));
    let id = finding.node_id.parse::<u64>().unwrap();
    let selected = runtime
        .tree()
        .semantics()
        .iter()
        .find(|(_, node)| node.label.as_deref() == Some("small button"))
        .unwrap();
    assert_eq!(
        id,
        runtime.flutter_semantics_node_json(selected.0).unwrap()["id"]
            .as_u64()
            .unwrap()
    );
    let encoded = serde_json::to_value(response).unwrap();
    assert_eq!(
        encoded["result"][0]["nodeId"],
        serde_json::json!(id.to_string())
    );
    assert!(encoded["result"][0]["message"].is_string());
    assert!(
        runtime
            .flutter_accessibility_evaluations(&args("32.0"), None)
            .unwrap()
            .result
            .is_empty()
    );
}

#[test]
fn unlabeled_tappable_nodes_report_the_published_semantics_id() {
    let runtime = mounted_target(48., None);
    let args = parameters(&[("type", "labeledTapTarget")]);
    let response = runtime
        .flutter_accessibility_evaluations(&args, None)
        .unwrap();
    let [finding] = response.result.as_slice() else {
        panic!("{response:?}")
    };
    assert!(
        finding
            .message
            .contains("expected tappable node to have semantic label")
    );
    assert!(finding.node_id.parse::<u64>().is_ok());
}

#[test]
fn matching_target_size_and_label_produces_empty_result_arrays_not_missing_keys() {
    let runtime = mounted_target(48., Some("valid button"));
    for args in [
        parameters(&[("type", "minimumTapTarget"), ("targetSize", "48")]),
        parameters(&[("type", "labeledTapTarget")]),
    ] {
        let report = runtime
            .flutter_accessibility_evaluations(&args, None)
            .unwrap();
        assert_eq!(
            serde_json::to_value(report).unwrap(),
            serde_json::json!({"result": []})
        );
    }
}

#[test]
fn missing_or_unsupported_request_type_is_distinct_from_bad_parameters() {
    let runtime = mounted_target(48., Some("button"));
    let request =
        |args: &[(&str, &str)]| runtime.flutter_accessibility_evaluations(&parameters(args), None);
    assert_eq!(request(&[]), Err(Error::MissingType));
    assert_eq!(Error::MissingType.to_string(), "type parameter is required");
    for name in [
        "UnknownType",
        "unlabeledLeafNode",
        "minimumNonTextContrast",
        "title",
    ] {
        assert_eq!(
            request(&[("type", name)]),
            Err(Error::UnknownType(name.into()))
        );
    }
    assert_eq!(
        request(&[("type", "minimumTapTarget")]),
        Err(Error::MissingArguments)
    );
    assert_eq!(
        request(&[("type", "minimumTextContrast")]),
        Err(Error::MissingArguments)
    );
    assert_eq!(
        request(&[
            ("type", "minimumTextContrast"),
            ("minNormalTextContrastRatio", "4.5")
        ]),
        Err(Error::MissingArguments)
    );
    assert_eq!(Error::MissingArguments.to_string(), "Invalid arguments");
}

#[test]
fn malformed_numbers_are_rejected_before_any_capture_is_needed() {
    let runtime = mounted_target(48., Some("button"));
    let request =
        |args: &[(&str, &str)]| runtime.flutter_accessibility_evaluations(&parameters(args), None);
    assert_eq!(
        request(&[("type", "minimumTapTarget"), ("targetSize", "foo")]),
        Err(Error::MalformedNumber("targetSize"))
    );
    assert_eq!(
        request(&[
            ("type", "minimumTextContrast"),
            ("minNormalTextContrastRatio", "foo"),
            ("minLargeTextContrastRatio", "3.0"),
        ]),
        Err(Error::MalformedNumber("minNormalTextContrastRatio"))
    );
    assert_eq!(
        request(&[
            ("type", "minimumTextContrast"),
            ("minNormalTextContrastRatio", " 4.5 "),
            ("minLargeTextContrastRatio", "3.0"),
        ]),
        Err(Error::MissingCapture)
    );
}

#[test]
fn current_frame_evaluation_does_not_rasterize_semantic_or_invalid_requests() {
    let mut runtime = mounted_target(40., Some("target"));
    let no_capture =
        |_: &incular_rendering::LayerImageScene| -> Result<incular_runtime::Screenshot, String> {
            panic!("non-contrast requests must not read pixels")
        };
    let small = parameters(&[("type", "minimumTapTarget"), ("targetSize", "48")]);
    let before = runtime.tree().diagnostics();
    assert_eq!(
        runtime
            .flutter_accessibility_evaluations_from_current_frame(&small, no_capture)
            .unwrap()
            .result
            .len(),
        1,
    );
    let invalid = parameters(&[
        ("type", "minimumTextContrast"),
        ("minNormalTextContrastRatio", "invalid"),
        ("minLargeTextContrastRatio", "3"),
    ]);
    assert_eq!(
        runtime.flutter_accessibility_evaluations_from_current_frame(&invalid, no_capture),
        Err(Error::MalformedNumber("minNormalTextContrastRatio")),
    );
    assert_eq!(runtime.tree().diagnostics(), before);
}
