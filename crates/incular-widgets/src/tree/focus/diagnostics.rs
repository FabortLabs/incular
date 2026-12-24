//! On-demand diagnostics of the mounted focus topology and notifications.

use incular_core::compact_sort::CompactSort as _;
use std::{collections::HashMap, fmt::Write as _, rc::Rc};

use incular_gestures::FocusNode;

use crate::tree::WidgetTree;

type FocusDebugSink = Rc<dyn Fn(&str)>;

/// Optional, per-tree diagnostics. No labels or widget paths are formatted
/// unless the host has requested a trace.
#[derive(Default)]
pub(in crate::tree) struct FocusDebug {
    pub(super) sink: Option<FocusDebugSink>,
}

impl WidgetTree {
    /// Enables or disables printed focus-transition diagnostics for this tree.
    /// The closure runs synchronously during focus publication, not when a
    /// deferred request is queued.
    pub fn set_debug_focus_changes(&mut self, sink: Option<FocusDebugSink>) {
        self.focus_debug.sink = sink;
    }

    /// Describes the live focus hierarchy, which may differ from visual
    /// ancestry when a Focus specifies a different parent. This is an
    /// on-demand snapshot; it does not apply pending focus requests.
    #[must_use]
    pub fn debug_describe_focus_tree(&self) -> String {
        let mut text = format!("FocusManager#{:05x}\n", self.tree_id() & 0xfffff);
        let primary = self
            .hosted_focus_chain
            .entries
            .iter()
            .find(|(node, primary)| *primary && node.has_primary_focus())
            .map(|(node, _)| node);
        if let Some(primary) = primary {
            let _ = writeln!(text, " │ primaryFocus: {}", primary.to_string_short());
            if let Some(id) = self.hosted_focus_chain.target {
                let mut current = Some(id);
                let mut path = Vec::new();
                while let Some(id) = current {
                    let Some(element) = self.elements.get(id.0) else {
                        break;
                    };
                    path.push(element.widget.debug_type_name());
                    current = element.parent;
                }
                if !path.is_empty() {
                    let _ = writeln!(text, " │ primaryFocusCreator: {}", path.join(" ← "));
                }
            }
            text.push_str(" │\n");
        }
        let root_path = if primary.is_some() {
            " [IN FOCUS PATH]"
        } else {
            ""
        };
        let _ = writeln!(
            text,
            " └─rootScope: FocusScopeNode#{:05x}(Root Focus Scope{root_path})",
            self.tree_id().rotate_left(7) & 0xfffff
        );
        if let Some(primary) = primary {
            let mut child = primary.clone();
            while let Some(parent) = child.parent() {
                child = parent;
            }
            text.push_str("   │ IN FOCUS PATH\n");
            let _ = writeln!(text, "   │ focusedChildren: {}", child.to_string_short());
        }
        let mut roots: Vec<_> = self
            .hosted_focus_nodes
            .iter()
            .flat_map(|nodes| nodes.values())
            .filter(|binding| binding.node().parent().is_none())
            .collect();
        roots.compact_sort_by_key(|binding| binding.mount_sequence());
        let roots = roots
            .into_iter()
            .map(|binding| binding.node().clone())
            .collect::<Vec<_>>();
        let contexts = self
            .hosted_focus_nodes
            .iter()
            .flat_map(|nodes| nodes.iter())
            .filter_map(|(id, binding)| {
                self.elements.get(id.0).map(|element| {
                    let node = binding.node();
                    let name = if node.scope_owner().is_some() {
                        "FocusScope"
                    } else if element.widget.debug_type_name() == "GestureDetector" {
                        "Focus"
                    } else {
                        element.widget.debug_type_name()
                    };
                    (node.clone(), name)
                })
            })
            .collect::<HashMap<_, _>>();
        Self::write_focus_children(&mut text, "   ", &roots, &contexts, 0);
        text
    }

    fn write_focus_children(
        text: &mut String,
        indent: &str,
        children: &[FocusNode],
        contexts: &HashMap<FocusNode, &'static str>,
        depth: usize,
    ) {
        if children.is_empty() {
            return;
        }
        if depth >= 128 {
            let _ = writeln!(text, "{indent}…");
            return;
        }
        let _ = writeln!(text, "{indent}│");
        for (index, node) in children.iter().enumerate() {
            let last = index + 1 == children.len();
            let edge = if last { "└─" } else { "├─" };
            let _ = writeln!(
                text,
                "{indent}{edge}Child {}: {}",
                index + 1,
                node.to_string_short()
            );
            let continuation = format!("{indent}{}", if last { "  " } else { "│ " });
            if let Some(context) = contexts.get(node) {
                let _ = writeln!(text, "{continuation}  context: {context}");
            }
            if !node.can_request_focus() {
                let _ = writeln!(text, "{continuation}  NOT FOCUSABLE");
            }
            if node.has_primary_focus() {
                let _ = writeln!(text, "{continuation}  PRIMARY FOCUS");
            } else if node.has_focus() {
                let _ = writeln!(text, "{continuation}  IN FOCUS PATH");
            }
            if let Some(child) = node.scope_owner().and_then(|scope| scope.focused_child()) {
                let _ = writeln!(
                    text,
                    "{continuation}  focusedChildren: {}",
                    child.to_string_short()
                );
            }
            Self::write_focus_children(text, &continuation, &node.children(), contexts, depth + 1);
        }
    }
}

pub(super) fn report(sink: &FocusDebugSink, line: &str) {
    // A failing diagnostic sink cannot interfere with focus notifications.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sink(line)));
}
