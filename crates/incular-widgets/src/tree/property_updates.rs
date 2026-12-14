//! Direct render inputs. The element's render context collects the source at
//! mount or replacement. An immutable descriptor has a fixed set of inputs;
//! a write can update the mounted snapshot without creating a new descriptor,
//! replacing a render payload or tearing down and re-registering the edge.

use super::*;

impl WidgetTree {
    pub(super) fn refresh_bound_property(&mut self, id: ElementId, render: RenderObjectId) -> bool {
        let element = self.elements.get(id.0).expect("live property consumer");
        let kind = element.widget.kind();
        let live = match kind {
            WidgetKind::Colored { color, .. } => color.source().is_some(),
            WidgetKind::Opacity { alpha, .. } => alpha.source().is_some(),
            WidgetKind::Transform { transform, .. } => transform.source().is_some(),
            WidgetKind::Constrained { constraints, .. } => constraints.source().is_some(),
            _ => false,
        };
        if !live {
            return false;
        }
        // These primitives can also have a semantic bounds notifier on the
        // same render consumer. Neither subscription changes during a write.
        let semantic = element.widget.semantic_properties();
        let insets = semantic
            .bounds_insets
            .as_ref()
            .map(|source| source.0.value_untracked())
            .filter(|insets| !insets.is_zero());
        let node = self
            .renders
            .get_mut(render.0)
            .expect("live property target");
        let parent = node.parent;
        match (kind, node.object.kind_mut()) {
            (WidgetKind::Colored { color, .. }, RenderKind::Colored { color: old, .. }) => {
                let next = color.current();
                if old.current() != next {
                    *old = next.into();
                    self.mark_render_dirty(render, DirtyFlags::PAINT, false);
                }
            }
            // Leave the layer write to the existing dynamic pass. It compares
            // against the presented value and updates focus, hover, accessibility
            // geometry and parked pictures together, even for singular matrices.
            (
                WidgetKind::Transform { transform, .. },
                RenderKind::Transform { transform: old, .. },
            ) => {
                let next = transform.current();
                if *old != next {
                    *old = next;
                    self.invalidate_child_hit_index(parent);
                }
            }
            (
                WidgetKind::Opacity { alpha, .. },
                RenderKind::Opacity {
                    alpha: old,
                    controller: None,
                },
            ) => {
                let next = alpha.current();
                let visibility_changed = incular_rendering::opacity_is_transparent(*old)
                    != incular_rendering::opacity_is_transparent(next);
                *old = next;
                if visibility_changed && !semantic.always_include_semantics {
                    self.mark_render_semantics(render, SemanticsDirty::Subtree);
                }
            }
            (
                WidgetKind::Constrained { constraints, .. },
                RenderKind::Constrained {
                    constraints: old, ..
                },
            ) => {
                let next = constraints.current();
                if *old != next {
                    *old = next;
                    self.invalidate_child_hit_index(parent);
                    self.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
                    self.invalidate_enclosing_sliver_measurement(id);
                }
            }
            _ => return false,
        }
        self.update_semantic_bounds_insets(render, insets);
        true
    }
}
