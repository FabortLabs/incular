use incular_config::Constraints;
use incular_core::DiagnosticLevel;
use incular_widgets::{ConstraintsTransformBox, SizedBox, internal::WidgetTree};

#[test]
fn negative_intrinsic_inputs_report_the_right_argument_summary_and_hint() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            ConstraintsTransformBox::new(
                ConstraintsTransformBox::unconstrained,
                SizedBox::new().width(200.).height(40.),
            )
            .into(),
        )
        .unwrap();
    tree.layout(Constraints::at_most(100., 100.)).unwrap();
    let render = tree.render_id(root).unwrap();
    let cases = [
        (
            "height",
            "getMinIntrinsicWidth",
            tree.try_min_intrinsic_width(render, -1.),
        ),
        (
            "width",
            "getMinIntrinsicHeight",
            tree.try_min_intrinsic_height(render, -1.),
        ),
        (
            "height",
            "getMaxIntrinsicWidth",
            tree.try_max_intrinsic_width(render, -1.),
        ),
        (
            "width",
            "getMaxIntrinsicHeight",
            tree.try_max_intrinsic_height(render, -1.),
        ),
    ];
    for (dimension, method, value) in cases {
        let error = value.unwrap_err();
        // "width" is one character shorter, so "to" fits on that line.
        let wrap = if dimension == "width" {
            " to\n   "
        } else {
            "\n   to "
        };
        let expected = format!(
            "FlutterError\n   The {dimension} argument to {method} was negative.\n   The argument to {method} must not be negative or\n   null.\n   If you perform computations on another {dimension} before passing it{wrap}{method}, consider using math.max() or\n   double.clamp() to force the value into the valid range.\n"
        );
        assert_eq!(error.to_string_deep(), expected);
        let diagnostics = error.diagnostics();
        assert_eq!(
            diagnostics
                .iter()
                .map(|element| element.level())
                .collect::<Vec<_>>(),
            [
                DiagnosticLevel::Summary,
                DiagnosticLevel::Info,
                DiagnosticLevel::Hint
            ],
        );
        assert_eq!(
            diagnostics[2].to_string(),
            format!(
                "If you perform computations on another {dimension} before passing it to {method}, consider using math.max() or double.clamp() to force the value into the valid range."
            ),
        );
    }

    assert_eq!(tree.min_intrinsic_width(render, -1.), None);
    assert!(
        tree.try_max_intrinsic_height(render, f32::NAN)
            .unwrap_err()
            .to_string()
            .contains("NaN")
    );
    assert_eq!(
        tree.try_min_intrinsic_width(render, f32::INFINITY).unwrap(),
        Some(200.)
    );
    assert_eq!(
        tree.try_max_intrinsic_height(render, -0.).unwrap(),
        Some(40.)
    );
}
