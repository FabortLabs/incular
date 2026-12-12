//! Flutter-shaped accessibility evaluation requests for native tooling.

use std::collections::HashMap;

use incular_core::{Offset, Rect, Size};
use incular_semantics::{AccessibilityEvaluation, ContrastImage, TextContrastSettings};
use serde::Serialize;

use crate::{Runtime, Screenshot};

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum FlutterAccessibilityEvaluationError {
    #[error("type parameter is required")]
    MissingType,
    #[error("unknown type: {0}")]
    UnknownType(String),
    #[error("Invalid arguments")]
    MissingArguments,
    #[error("invalid numeric value for {0}")]
    MalformedNumber(&'static str),
    #[error("minimumTextContrast needs a captured frame for this view")]
    MissingCapture,
    #[error("could not capture the current view for accessibility evaluation: {0}")]
    CaptureFailed(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FlutterAccessibilityEvaluationResult {
    pub result: Vec<FlutterAccessibilityFinding>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FlutterAccessibilityFinding {
    #[serde(rename = "nodeId")]
    pub node_id: String,
    pub message: String,
}

enum ParsedRule {
    MinimumTapTarget(f32),
    LabeledTapTarget,
    MinimumTextContrast(TextContrastSettings),
}

impl ParsedRule {
    fn parse(
        parameters: &HashMap<String, String>,
    ) -> Result<Self, FlutterAccessibilityEvaluationError> {
        use FlutterAccessibilityEvaluationError as Error;
        let get = |name| {
            parameters
                .get(name)
                .map(String::as_str)
                .ok_or(Error::MissingArguments)
        };
        let number = |name, input: &str| {
            input
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite() && *x >= 0.)
                .ok_or(Error::MalformedNumber(name))
        };
        match parameters.get("type").map(String::as_str) {
            None => Err(Error::MissingType),
            Some("labeledTapTarget") => Ok(Self::LabeledTapTarget),
            Some("minimumTapTarget") => {
                let size = number("targetSize", get("targetSize")?)? as f32;
                if !size.is_finite() {
                    return Err(Error::MalformedNumber("targetSize"));
                }
                Ok(Self::MinimumTapTarget(size))
            }
            Some("minimumTextContrast") => {
                let normal = get("minNormalTextContrastRatio")?;
                let large = get("minLargeTextContrastRatio")?;
                Ok(Self::MinimumTextContrast(TextContrastSettings {
                    normal: number("minNormalTextContrastRatio", normal)?,
                    large: number("minLargeTextContrastRatio", large)?,
                }))
            }
            Some(other) => Err(Error::UnknownType(other.to_owned())),
        }
    }
}

impl Runtime {
    /// Runs the portable equivalent of Flutter's accessibility evaluation
    /// command on the mounted view. Text contrast requires a supplied
    /// current logical-pixel render capture; no readback is performed
    /// by the request parser itself.
    pub fn flutter_accessibility_evaluations(
        &self,
        parameters: &HashMap<String, String>,
        capture: Option<ContrastImage<'_>>,
    ) -> Result<FlutterAccessibilityEvaluationResult, FlutterAccessibilityEvaluationError> {
        self.evaluate_flutter_accessibility_rule(ParsedRule::parse(parameters)?, capture)
    }

    /// Runs an evaluation against the last painted view. Text contrast
    /// records the view in logical pixels and asks the current renderer to
    /// rasterize exactly that scene. Semantic-only rules and invalid
    /// requests do not touch the renderer. This never draws or presents
    /// a new application frame.
    pub fn flutter_accessibility_evaluations_from_current_frame<E: std::fmt::Display>(
        &mut self,
        parameters: &HashMap<String, String>,
        rasterize: impl FnOnce(&incular_rendering::LayerImageScene) -> Result<Screenshot, E>,
    ) -> Result<FlutterAccessibilityEvaluationResult, FlutterAccessibilityEvaluationError> {
        let rule = ParsedRule::parse(parameters)?;
        if !matches!(rule, ParsedRule::MinimumTextContrast(_)) {
            return self.evaluate_flutter_accessibility_rule(rule, None);
        }
        let scene = self
            .tree_mut()
            .record_painted_view_for_image(1.)
            .ok_or(FlutterAccessibilityEvaluationError::MissingCapture)?;
        let screenshot = rasterize(&scene).map_err(|error| {
            FlutterAccessibilityEvaluationError::CaptureFailed(error.to_string())
        })?;
        if scene.physical_size() != (screenshot.width(), screenshot.height()) {
            return Err(FlutterAccessibilityEvaluationError::CaptureFailed(
                "image dimensions do not match the recorded view".into(),
            ));
        }
        let image =
            ContrastImage::from_rgba8(screenshot.width(), screenshot.height(), screenshot.pixels())
                .map_err(|error| {
                    FlutterAccessibilityEvaluationError::CaptureFailed(error.to_string())
                })?;
        self.evaluate_flutter_accessibility_rule(rule, Some(image))
    }

    fn evaluate_flutter_accessibility_rule(
        &self,
        rule: ParsedRule,
        capture: Option<ContrastImage<'_>>,
    ) -> Result<FlutterAccessibilityEvaluationResult, FlutterAccessibilityEvaluationError> {
        let tree = self.tree().semantics();
        let finding = |id, message| FlutterAccessibilityFinding {
            node_id: crate::semantics_inspection::semantic_key(id).to_string(),
            message,
        };
        let result = match rule {
            ParsedRule::MinimumTextContrast(settings) => {
                let capture = capture.ok_or(FlutterAccessibilityEvaluationError::MissingCapture)?;
                self.evaluate_text_contrast(capture, settings)
                    .into_iter()
                    .map(|entry| finding(entry.node, entry.to_string()))
                    .collect()
            }
            rule => {
                let evaluation = match rule {
                    ParsedRule::MinimumTapTarget(size) => {
                        let environment = self.tree().environment();
                        AccessibilityEvaluation::MinimumTapTarget {
                            minimum: Size::new(size, size),
                            viewport: Rect::from_origin_size(Offset::ZERO, environment.viewport),
                            device_pixel_ratio: environment.scale_factor as f32,
                        }
                    }
                    ParsedRule::LabeledTapTarget => AccessibilityEvaluation::LabeledTapTarget,
                    ParsedRule::MinimumTextContrast(_) => unreachable!(),
                };
                evaluation
                    .evaluate(tree)
                    .into_iter()
                    .map(|entry| finding(entry.node, entry.issue.to_string()))
                    .collect()
            }
        };
        Ok(FlutterAccessibilityEvaluationResult { result })
    }
}
