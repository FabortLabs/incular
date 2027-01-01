//! Small authenticated automation service shared by the desktop target and
//! `cargo incular mcp`. App labels, source locations and errors are data,
//! never executable instructions. No system-wide input or capture.
use crate::DevWindowId;
use serde::{Deserialize, Serialize};

pub const AUTOMATION_SERVICE: &str = "incular.automation.v1";
pub const MAX_REQUEST_BYTES: usize = 16 * 1024;
pub const MAX_TEXT_BYTES: usize = 32 * 1024;
pub const MAX_SCREEN_ROWS: usize = 96;
pub const MAX_WINDOWS: usize = 8;
pub const MAX_LABEL_BYTES: usize = 120;
pub const MAX_INPUT_BYTES: usize = 4096;
pub const MAX_SCREENSHOT_SIDE: u32 = 1024;
pub const MAX_CAPTURE_PIXELS: u64 = 16 * 1024 * 1024;
pub const MAX_PNG_BYTES: usize = 768 * 1024;
pub const MAX_RESPONSE_BYTES: usize = 1_100_000;
pub const MAX_ERRORS: usize = 32;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutomationRequest {
    /// Omit to use the application's primary window.
    #[serde(default)]
    pub window: Option<DevWindowId>,
    pub action: AutomationAction,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum AutomationAction {
    Screen,
    Tap {
        target: TapTarget,
    },
    TypeText {
        text: String,
        label: Option<String>,
    },
    Scroll {
        dx: f32,
        dy: f32,
        position: Option<[f32; 2]>,
    },
    Screenshot {
        max_side: u32,
    },
    Errors,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TapTarget {
    Label { label: String },
    Point { x: f32, y: f32 },
}

impl AutomationAction {
    /// Reject malformed or oversized inputs before scheduling UI work.
    #[must_use]
    pub fn valid(&self) -> bool {
        fn point(x: f32, y: f32) -> bool {
            x.is_finite() && y.is_finite() && x.abs() <= 1.0e6 && y.abs() <= 1.0e6
        }
        fn label(value: &str) -> bool {
            !value.is_empty() && value.len() <= MAX_LABEL_BYTES
        }
        match self {
            Self::Screen | Self::Errors => true,
            Self::Tap {
                target: TapTarget::Label { label: text },
            } => label(text),
            Self::Tap {
                target: TapTarget::Point { x, y },
            } => point(*x, *y),
            Self::TypeText { text, label: name } => {
                !text.is_empty()
                    && text.len() <= MAX_INPUT_BYTES
                    && name.as_deref().is_none_or(label)
            }
            Self::Scroll { dx, dy, position } => {
                dx.is_finite()
                    && dy.is_finite()
                    && dx.abs() <= 10_000.
                    && dy.abs() <= 10_000.
                    && position.is_none_or(|[x, y]| point(x, y))
            }
            Self::Screenshot { max_side } => (64..=MAX_SCREENSHOT_SIDE).contains(max_side),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutomationWindow {
    pub id: DevWindowId,
    pub logical_size: [f32; 2],
    pub scale_factor: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutomationSource {
    pub file: String,
    pub line: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutomationNode {
    /// Display label only, never a text-editing value.
    pub label: Option<String>,
    pub role: String,
    /// Clipped logical pixel rectangle: x, y, width, height.
    pub bounds: [f32; 4],
    pub source: Option<AutomationSource>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutomationScreen {
    pub window: AutomationWindow,
    pub windows: Vec<AutomationWindow>,
    pub rows: Vec<AutomationNode>,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomationErrorRecord {
    /// Only producer-filtered tracing metadata, or a fixed redaction label.
    pub summary: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomationErrors {
    pub entries: Vec<AutomationErrorRecord>,
    pub dropped: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutomationFailure {
    InvalidInput,
    WindowUnavailable,
    Busy,
    ElementNotFound,
    TimedOut,
    CaptureUnavailable,
    AppPanicked,
    Disconnected,
    Internal,
}

impl AutomationFailure {
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::InvalidInput => "Invalid or oversized automation input.",
            Self::WindowUnavailable => "Window closed, unavailable or not laid out.",
            Self::Busy => "Another automation action is still running.",
            Self::ElementNotFound => "No visible semantic element with that label.",
            Self::TimedOut => "The application did not complete the action in time.",
            Self::CaptureUnavailable => {
                "Window capture is unavailable or exceeds the screenshot budget."
            }
            Self::AppPanicked => "The application panicked; inspect its local log.",
            Self::Disconnected => "The application disconnected.",
            Self::Internal => "The automation operation failed.",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum AutomationResponse {
    Screen {
        screen: AutomationScreen,
    },
    Done,
    Screenshot {
        width: u32,
        height: u32,
        source_width: u32,
        source_height: u32,
        png_base64: String,
    },
    Errors {
        errors: AutomationErrors,
    },
    Failure {
        code: AutomationFailure,
    },
}

/// Limits app-controlled strings by UTF-8 bytes and removes control characters
/// that could otherwise corrupt the compact line-oriented representation.
pub fn bounded_data(value: &str, limit: usize) -> String {
    let mut result = String::with_capacity(value.len().min(limit));
    for character in value.chars() {
        let character = if character.is_control() {
            ' '
        } else {
            character
        };
        if result.len() + character.len_utf8() > limit {
            break;
        }
        result.push(character);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_limits_use_bytes_and_reject_invalid_coordinates() {
        assert!(
            !AutomationAction::Tap {
                target: TapTarget::Label {
                    label: "é".repeat(MAX_LABEL_BYTES)
                }
            }
            .valid()
        );
        assert!(
            !AutomationAction::Tap {
                target: TapTarget::Point { x: f32::NAN, y: 0. }
            }
            .valid()
        );
        assert!(
            !AutomationAction::Scroll {
                dx: 10_001.,
                dy: 0.,
                position: None
            }
            .valid()
        );
        assert!(
            !AutomationAction::Screenshot {
                max_side: MAX_SCREENSHOT_SIDE + 1
            }
            .valid()
        );
        assert!(
            AutomationAction::TypeText {
                text: "t".repeat(MAX_INPUT_BYTES),
                label: None
            }
            .valid()
        );
        assert!(
            !AutomationAction::TypeText {
                text: "é".repeat(MAX_INPUT_BYTES),
                label: None
            }
            .valid()
        );
        assert_eq!(bounded_data("a\né🙂", 4), "a é");
    }
}
