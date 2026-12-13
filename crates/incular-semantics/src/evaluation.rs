//! On-demand checks against the retained accessibility graph.

use std::collections::HashSet;

use incular_core::{Rect, Size};

use crate::{
    Role, SemanticActionKind as Action, SemanticAnnotationFlag as Flag, SemanticNode,
    SemanticNodeId, SemanticsTree,
};

/// One accessibility rule evaluated against an already laid-out view.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum AccessibilityEvaluation {
    /// Finds undersized tap and long-press targets. Bounds and minimum are
    /// logical; the ratio is used only for the physical edge tolerance.
    MinimumTapTarget {
        minimum: Size,
        viewport: Rect,
        device_pixel_ratio: f32,
    },
    /// Requires tappable nodes to have a semantic label or tooltip.
    LabeledTapTarget,
    /// Requires important leaf nodes to have a label, value, hint, or tooltip.
    UnlabeledLeafNode,
}

/// Why a retained semantic node failed the selected rule.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum AccessibilityIssue {
    TapTargetTooSmall { minimum: Size, actual: Size },
    MissingTapLabel,
    MissingLeafDescription,
}

impl std::fmt::Display for AccessibilityIssue {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TapTargetTooSmall { minimum, actual } => write!(
                output,
                "expected tap target size of at least {} × {}, but found {} × {}",
                minimum.width, minimum.height, actual.width, actual.height,
            ),
            Self::MissingTapLabel => {
                output.write_str("expected tappable node to have semantic label")
            }
            Self::MissingLeafDescription => output
                .write_str("expected leaf semantics node to have a label, value, hint, or tooltip"),
        }
    }
}

/// One finding with the retained ID of the offending node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AccessibilityViolation {
    pub node: SemanticNodeId,
    pub issue: AccessibilityIssue,
}

impl AccessibilityEvaluation {
    /// Evaluates the reachable semantic forest in child-before-parent
    /// traversal order. This is diagnostic work, not part of layout or paint.
    #[must_use]
    pub fn evaluate(self, tree: &SemanticsTree) -> Vec<AccessibilityViolation> {
        let view = match self {
            Self::MinimumTapTarget { viewport, .. } => viewport,
            _ => Rect::default(),
        };
        let mut pending: Vec<_> = tree
            .roots()
            .iter()
            .rev()
            .map(|id| (*id, view, false))
            .collect();
        let mut seen = HashSet::new();
        let mut violations = Vec::new();

        while let Some((id, clip, after_children)) = pending.pop() {
            let Some(node) = tree.node(id) else {
                continue;
            };
            if after_children {
                if let Some(issue) = self.issue(node, clip) {
                    violations.push(AccessibilityViolation { node: id, issue });
                }
                continue;
            }
            if !seen.insert(id) {
                continue;
            }
            let child_clip = if matches!(self, Self::MinimumTapTarget { .. })
                && node.state.has_implicit_scrolling
            {
                clip.intersection(node.bounds).unwrap_or_default()
            } else {
                clip
            };
            pending.push((id, child_clip, true));
            pending.extend(
                node.children
                    .iter()
                    .rev()
                    .map(|child| (*child, child_clip, false)),
            );
        }
        violations
    }

    fn issue(self, node: &SemanticNode, clip: Rect) -> Option<AccessibilityIssue> {
        if node.state.hidden {
            return None;
        }
        let tappable =
            node.actions.contains(&Action::Activate) || node.actions.contains(&Action::LongPress);
        match self {
            Self::MinimumTapTarget {
                minimum,
                device_pixel_ratio,
                ..
            } => {
                let link = flag(node, Flag::Link, node.role == Role::Link);
                let ratio = if device_pixel_ratio.is_finite() && device_pixel_ratio > 0. {
                    f64::from(device_pixel_ratio)
                } else {
                    1.
                };
                if !tappable || link || !strictly_inside(node.bounds, clip, 0.001 / ratio) {
                    return None;
                }
                let actual = node.bounds.size;
                let below =
                    |value: f32, minimum: f32| f64::from(value) < f64::from(minimum) - 1e-10;
                (below(actual.width, minimum.width) || below(actual.height, minimum.height))
                    .then_some(AccessibilityIssue::TapTargetTooSmall { minimum, actual })
            }
            Self::LabeledTapTarget => {
                let text_field = flag(
                    node,
                    Flag::TextField,
                    matches!(node.role, Role::TextField | Role::TextArea),
                );
                (tappable
                    && !text_field
                    && visible(node)
                    && node.label.as_deref().is_none_or(str::is_empty)
                    && node.state.tooltip.as_deref().is_none_or(str::is_empty))
                .then_some(AccessibilityIssue::MissingTapLabel)
            }
            Self::UnlabeledLeafNode => {
                // Compatible merged descendants are already absorbed into
                // their retained owner and aren't separate nodes in this graph.
                (node.children.is_empty()
                    && visible(node)
                    && important(node)
                    && [
                        node.label.as_deref(),
                        node.value.as_deref(),
                        node.description.as_deref(),
                        node.state.tooltip.as_deref(),
                    ]
                    .into_iter()
                    .flatten()
                    .all(|text| {
                        text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
                            .is_empty()
                    }))
                .then_some(AccessibilityIssue::MissingLeafDescription)
            }
        }
    }
}

fn flag(node: &SemanticNode, flag: Flag, fallback: bool) -> bool {
    node.state.annotation_flags.get(flag).unwrap_or(fallback)
}

fn visible(node: &SemanticNode) -> bool {
    node.bounds.size.width > 0. && node.bounds.size.height > 0.
}

fn important(node: &SemanticNode) -> bool {
    !flag(node, Flag::ScopesRoute, false)
        && (node.actions.iter().any(|action| {
            !matches!(
                action,
                Action::ScrollForward
                    | Action::ScrollBackward
                    | Action::ScrollLeft
                    | Action::ScrollRight
                    | Action::ScrollUp
                    | Action::ScrollDown
                    | Action::ScrollToOffset
            )
        }) || node.state.checked.is_some()
            || node.state.toggled.is_some()
            || node.state.has_enabled_state
            || flag(node, Flag::Button, node.role == Role::Button)
            || flag(
                node,
                Flag::TextField,
                matches!(node.role, Role::TextField | Role::TextArea),
            )
            || node.state.focusable
            || node.state.focused
            || node.state.declared_focused.is_some()
            || flag(node, Flag::Slider, node.role == Role::Slider)
            || flag(node, Flag::MutuallyExclusiveGroup, false)
            || [
                node.label.as_deref(),
                node.value.as_deref(),
                node.description.as_deref(),
                node.state.tooltip.as_deref(),
            ]
            .into_iter()
            .flatten()
            .any(|text| !text.is_empty()))
}

fn strictly_inside(rect: Rect, parent: Rect, gap: f64) -> bool {
    let x = f64::from(rect.origin.x);
    let y = f64::from(rect.origin.y);
    let left = f64::from(parent.origin.x);
    let top = f64::from(parent.origin.y);
    x - left > gap
        && left + f64::from(parent.size.width) - x - f64::from(rect.size.width) > gap
        && y - top > gap
        && top + f64::from(parent.size.height) - y - f64::from(rect.size.height) > gap
}
