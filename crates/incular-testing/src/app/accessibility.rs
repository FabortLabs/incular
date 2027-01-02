//! On-demand accessibility guidelines over the actual retained semantic tree.
use super::{Offset, Rect, TestApp};
use incular_core::Size;
use incular_semantics::AccessibilityEvaluation;

impl TestApp {
    /// Checks the current view for the platform minimum touch target
    /// (44 logical pixels on Apple, 48 elsewhere), tappable labels and
    /// important leaf descriptions. This is not an exhaustive WCAG audit.
    /// Diagnostics contain only roles, retained IDs and guideline findings,
    /// never labels or field values.
    #[track_caller]
    pub fn assert_accessible(&mut self) -> &mut Self {
        let minimum = if matches!(
            self.platform,
            incular_config::TargetPlatform::Ios | incular_config::TargetPlatform::MacOs
        ) {
            44.
        } else {
            48.
        };
        self.inside(|app| {
            app.ready_for_query();
            let viewport = Rect::from_origin_size(Offset::ZERO, app.window_size);
            let rules = [
                AccessibilityEvaluation::MinimumTapTarget {
                    minimum: Size::new(minimum, minimum),
                    viewport,
                    device_pixel_ratio: app.scale as f32,
                },
                AccessibilityEvaluation::LabeledTapTarget,
                AccessibilityEvaluation::UnlabeledLeafNode,
            ];
            let failures = app.runtime(|runtime| {
                let tree = runtime.tree().semantics();
                let mut failures = Vec::new();
                for rule in rules {
                    for failure in rule.evaluate(tree) {
                        let role = tree.node(failure.node).map(|node| node.role);
                        failures.push(format!("{role:?} {:?}: {}", failure.node, failure.issue));
                    }
                }
                failures
            });
            assert!(
                failures.is_empty(),
                "accessibility guidelines failed:\n{}",
                failures.join("\n")
            );
        });
        self
    }
}
