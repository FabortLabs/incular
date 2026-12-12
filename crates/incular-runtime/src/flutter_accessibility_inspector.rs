//! Mounted, per-view counterpart to Flutter's accessibility inspector.

use std::collections::{HashMap, HashSet};

use incular_config::TargetPlatform;
use incular_core::{Matrix4, Offset, Rect, Size, Transform};
use incular_semantics::AccessibilityEvaluation;
use serde_json::{Map, Value, json};

use crate::{Runtime, SemanticsHandle, semantics_inspection::semantic_key};

/// One inspector's independent semantics lease. Releasing it does not
/// disable a native screen reader or another app-owned semantics handle.
#[derive(Default)]
pub struct FlutterAccessibilityInspector {
    lease: Option<(u64, SemanticsHandle)>,
    platform: Option<TargetPlatform>,
}

impl FlutterAccessibilityInspector {
    /// Uses a specific platform's minimum target policy for the inspected view.
    #[must_use]
    pub fn for_platform(platform: TargetPlatform) -> Self {
        Self {
            platform: Some(platform),
            ..Self::default()
        }
    }

    /// Requests semantics on the selected runtime, without claiming that its
    /// first semantics frame has already been published.
    pub fn enable_semantics(&mut self, runtime: &mut Runtime) -> Map<String, Value> {
        let id = runtime.id();
        if self.lease.as_ref().is_none_or(|(owner, _)| *owner != id) {
            self.lease = Some((id, runtime.ensure_semantics()));
        }
        Map::new()
    }

    /// Releases just this inspector's demand.
    pub fn dispose_semantics(&mut self) -> Map<String, Value> {
        self.lease.take();
        Map::new()
    }

    /// Returns the latest published semantics graph, without evaluating rules.
    /// Exact affine nodes carry local rectangles and parent-relative matrices.
    /// Nodes without one exact local basis identify their published window
    /// bounds with `rectSpace: "window"` instead.
    pub fn get_semantics_tree(&self, runtime: &mut Runtime) -> Map<String, Value> {
        match prepare(runtime) {
            Ok(()) => Map::from_iter([("data".into(), Value::Object(nodes(runtime)))]),
            Err(reason) => error(reason),
        }
    }

    /// Evaluates the three Flutter inspector rules against the same
    /// published graph. Neither evaluation nor serialization reruns layout.
    pub fn get_issues_and_semantics_tree(&self, runtime: &mut Runtime) -> Map<String, Value> {
        if let Err(reason) = prepare(runtime) {
            return error(reason);
        }
        let tree = runtime.tree().semantics();
        let data = nodes(runtime);
        let view = runtime.environment();
        let platform = self.platform.unwrap_or_else(TargetPlatform::current);
        let minimum = if matches!(platform, TargetPlatform::Ios | TargetPlatform::MacOs) {
            44.
        } else {
            48.
        };
        let rules = [
            (
                "minimumTapTarget",
                AccessibilityEvaluation::MinimumTapTarget {
                    minimum: Size::new(minimum, minimum),
                    viewport: Rect::from_origin_size(Offset::ZERO, view.viewport),
                    device_pixel_ratio: view.scale_factor as f32,
                },
            ),
            (
                "labeledTapTarget",
                AccessibilityEvaluation::LabeledTapTarget,
            ),
            (
                "unlabeledLeafNode",
                AccessibilityEvaluation::UnlabeledLeafNode,
            ),
        ];
        let mut issues = Vec::new();
        for (rule, evaluation) in rules {
            issues.extend(evaluation.evaluate(tree).into_iter().filter_map(|entry| {
                let node_id = semantic_key(entry.node);
                data.contains_key(&node_id.to_string()).then(|| {
                    json!({
                        "nodeId": node_id,
                        "rule": rule,
                        "description": entry.issue.to_string(),
                    })
                })
            }));
        }
        Map::from_iter([
            ("data".into(), Value::Object(data)),
            ("issues".into(), Value::Array(issues)),
        ])
    }
}

fn prepare(runtime: &mut Runtime) -> Result<(), &'static str> {
    if !runtime.semantics_enabled() {
        return Err("Semantics not enabled.");
    }
    let Some(tree) = runtime.semantics_owner() else {
        return Err("No PipelineOwner with SemanticsOwner found");
    };
    if tree.roots().is_empty() {
        runtime.request_frame();
        return Err("rootSemanticsNode is null, needs a frame.");
    }
    Ok(())
}

fn nodes(runtime: &Runtime) -> Map<String, Value> {
    let tree = runtime.tree();
    let semantics = tree.semantics();
    let geometry = tree.semantic_inspector_geometry();
    let parents: HashMap<_, _> = semantics
        .iter()
        .flat_map(|(id, node)| node.children.iter().copied().map(move |child| (child, id)))
        .collect();
    let mut pending = semantics.roots().to_vec();
    let mut seen = HashSet::new();
    let mut result = Map::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        let (Some(node), Some(inverse_hit_order)) = (
            semantics.node(id),
            tree.semantic_inverse_hit_test_children(id),
        ) else {
            continue;
        };
        pending.extend(node.children.iter().copied());
        pending.extend(inverse_hit_order.iter().copied());
        let mut wire = crate::flutter_semantics_node_json(node, &inverse_hit_order);
        if let Some(&(rect, world)) = geometry.get(&id) {
            let parent_inverse = parents
                .get(&id)
                .and_then(|parent| geometry.get(parent))
                .and_then(|&(_, basis)| basis.inverse())
                .unwrap_or(Transform::IDENTITY);
            let relative = parent_inverse.then(world);
            wire["rect"] = json!({
                "left": rect.origin.x,
                "top": rect.origin.y,
                "width": rect.size.width,
                "height": rect.size.height,
            });
            if relative != Transform::IDENTITY {
                wire["transform"] = json!(Matrix4::from_affine(relative).columns());
            }
        } else {
            // The published rectangle is still useful, but it is not a
            // node-local rectangle to which an ancestor matrix can be applied.
            wire["rectSpace"] = json!("window");
        }
        result.insert(semantic_key(id).to_string(), wire);
    }
    result
}

fn error(reason: &'static str) -> Map<String, Value> {
    Map::from_iter([("error".into(), json!(reason))])
}
