//! Compact, visible, read-only screen data. Do not copy editing values,
//! hidden semantics, arbitrary properties or full source/preview URIs.
use crate::tree::WidgetTree;
use incular_core::Size;
use incular_devtools_protocol::automation::{
    AutomationNode, AutomationSource, MAX_LABEL_BYTES, MAX_SCREEN_ROWS, bounded_data,
};
use incular_semantics::{Role as SemanticRole, SemanticNodeId};
use std::collections::HashMap;

impl WidgetTree {
    /// Visible semantic rows in logical pixels, with source locations when
    /// an element has one. The selected mapping is inverted in one pass
    /// rather than scanning all elements for each row.
    pub fn devtools_automation_rows(&self, size: Size) -> (Vec<AutomationNode>, bool) {
        let mut rows = Vec::new();
        let mut selected = HashMap::<SemanticNodeId, usize>::new();
        let mut truncated = false;
        let semantics = self.semantics();
        // Walk the published forest, not all arena slots: a hidden ancestor
        // must hide its descendants too. Stack size and visits are bounded
        // independently of a pathological semantic tree's fanout/depth.
        const MAX_VISITS: usize = 8_192;
        const MAX_DEPTH: usize = 128;
        let mut levels = vec![semantics.roots().iter()];
        let mut visits = 0;
        while let Some(level) = levels.last_mut() {
            let Some(&id) = level.next() else {
                levels.pop();
                continue;
            };
            if visits >= MAX_VISITS {
                truncated = true;
                break;
            }
            visits += 1;
            let Some(node) = semantics.node(id) else {
                continue;
            };
            if node.state.hidden {
                continue;
            }
            if !node.state.obscured && !node.children.is_empty() {
                if levels.len() < MAX_DEPTH {
                    levels.push(node.children.iter());
                } else {
                    truncated = true;
                }
            }
            let rect = node.bounds;
            let x = rect.origin.x.max(0.);
            let y = rect.origin.y.max(0.);
            let right = (rect.origin.x + rect.size.width).min(size.width);
            let bottom = (rect.origin.y + rect.size.height).min(size.height);
            if ![x, y, right, bottom].iter().all(|v| v.is_finite()) || right <= x || bottom <= y {
                continue;
            }
            if node.state.obscured
                || node
                    .label
                    .as_ref()
                    .is_some_and(|label| !label.trim().is_empty())
                || !node.actions.is_empty()
                || matches!(node.role, SemanticRole::TextField | SemanticRole::TextArea)
            {
                if rows.len() >= MAX_SCREEN_ROWS {
                    truncated = true;
                    break;
                }
                let label = if node.state.obscured {
                    Some("[redacted]".into())
                } else {
                    node.label
                        .as_deref()
                        .map(|text| bounded_data(text, MAX_LABEL_BYTES))
                };
                selected.insert(id, rows.len());
                rows.push(AutomationNode {
                    label,
                    role: bounded_data(&format!("{:?}", node.role), 48),
                    bounds: [x, y, right - x, bottom - y],
                    source: None,
                });
            }
        }
        if !selected.is_empty() {
            for (&element_id, semantic_id) in self.dev_semantic_ids() {
                let Some(index) = selected.remove(semantic_id) else {
                    continue;
                };
                let Some(element) = self.dev_elements().get(element_id.0) else {
                    continue;
                };
                let row = &mut rows[index];
                if row.label.as_ref().is_none_or(|label| label.is_empty())
                    && let Some(placeholder) = self.text_field_placeholder(element_id)
                {
                    row.label = Some(bounded_data(placeholder, MAX_LABEL_BYTES));
                }
                let source = self
                    .preview_inspector_source(element_id)
                    .and_then(|source| {
                        Some(AutomationSource {
                            file: safe_file(&source.uri),
                            line: source.line?,
                        })
                    })
                    .or_else(|| {
                        let source = element.widget.inspector_source()?;
                        Some(AutomationSource {
                            file: safe_file(source.file()),
                            line: source.line(),
                        })
                    });
                row.source = source;
                if selected.is_empty() {
                    break;
                }
            }
        }
        rows.sort_by(|a, b| {
            a.bounds[1]
                .total_cmp(&b.bounds[1])
                .then_with(|| a.bounds[0].total_cmp(&b.bounds[0]))
        });
        (rows, truncated)
    }
}

// Retain relative source paths, but omit potentially private absolute path
// prefixes and URI credentials/query strings. Only the source filename is
// needed to navigate an absolute location.
fn safe_file(path: &str) -> String {
    let path = path.split(['?', '#']).next().unwrap_or_default();
    if path.starts_with(['/', '\\']) || path.contains(':') {
        bounded_data(path.rsplit(['/', '\\']).next().unwrap_or_default(), 120)
    } else {
        bounded_data(path, 120)
    }
}
