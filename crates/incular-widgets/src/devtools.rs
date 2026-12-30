//! DevTools introspection over the retained widget tree.
//!
//! Enabled only by the `devtools` feature. Everything here is read-only:
//! requesting data never marks anything dirty and never triggers rebuilds.

use crate::inspector_scope::InspectorScope;
use crate::tree::{ElementId, InvalidationCause, Key, RenderKind, WidgetKind, WidgetTree};
use crate::util::truncate;
use incular_config::{Alignment, Axis};
use incular_core::{ArenaId, Rect, Size};
use incular_devtools_protocol::{
    DebugValue, DevSemanticsId, DevWidgetId, DevWindowId, ElementState, ErrorCode,
    FlexChildInspection, FlexParentData, FlexParentFit, InspectorNode, InspectorPathNode,
    InvalidationReason, LayoutDetails, LayoutHistoryEntry, LayoutInspection, NodeDetails,
    StackChildInspection, WidgetNode, WorkReasons,
};

pub use crate::devtools_edit::DevEdit;

/// Shapes a single-line label with the thread's shared text engine and
/// returns glyph commands positioned at `origin` plus the label size. Used by
/// compositor-only DevTools adornments (highlight chips) that must draw text
/// outside the widget tree.
pub fn label_commands(
    text: &str,
    size: f32,
    color: incular_core::Color,
    origin: incular_core::Offset,
) -> (Vec<incular_rendering::PaintCommand>, Size) {
    use incular_rendering::PaintCommand;
    use incular_text::{TextAlign, TextEngine, TextLayoutOptions, TextStyle};
    let style = TextStyle::new().size(size).color(color);
    let layout = TextEngine::with_shared(|engine| {
        engine.layout_with_options(
            text,
            &style,
            TextLayoutOptions::new(None, TextAlign::Start).soft_wrap(false),
        )
    });
    let mut commands = vec![PaintCommand::PushTransform {
        transform: incular_core::Transform::translation(origin),
    }];
    for line in layout.lines.iter() {
        for run in line.runs.iter() {
            commands.push(PaintCommand::GlyphRun {
                run: run.clone(),
                color,
            });
        }
    }
    commands.push(PaintCommand::PopTransform);
    (commands, layout.metrics.size)
}

/// Maximum nodes serialized in one snapshot. Larger trees stream via deltas
/// after the client scrolls/requests; truncation is reported explicitly.
pub const MAX_SNAPSHOT_NODES: usize = 20_000;
/// Explicit ceiling for a whole-window geometry overlay.  The target never
/// creates unbounded debug display-list commands for pathological trees.
pub const MAX_OVERLAY_NODES: usize = 10_000;

/// Minimal target-side geometry needed by compositor-only overlay rendering.
/// It deliberately has no mutable retained IDs or widget handles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DevOverlayGeometry {
    pub bounds: [f32; 4],
    pub content_bounds: Option<[f32; 4]>,
    pub baseline_y: Option<f32>,
    pub clip_bounds: Option<[f32; 4]>,
}

/// Counter snapshot used exclusively by target-side phase flashes.  It is
/// derived from existing feature-gated retained counters; no timestamps or
/// additional tree traversal occur unless a phase overlay is enabled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DevPhaseNode {
    pub id: DevWidgetId,
    pub bounds: [f32; 4],
    pub builds: u64,
    pub layouts: u64,
    pub paints: u64,
    pub semantics: u64,
    pub composites: u64,
}

impl WidgetTree {
    /// Serializes the application-facing tree under `root`. Framework
    /// plumbing and explicitly hidden descendants are excluded unless
    /// `include_internal`. Returns the depth-first nodes and whether the
    /// traversal reached the snapshot limit.
    pub fn devtools_snapshot(
        &self,
        root: ElementId,
        include_internal: bool,
    ) -> (Vec<WidgetNode>, bool) {
        let mut nodes = Vec::new();
        let truncated = self.walk_dev(root, None, include_internal, &mut nodes, MAX_SNAPSHOT_NODES);
        (nodes, truncated)
    }

    fn walk_dev(
        &self,
        id: ElementId,
        parent: Option<DevWidgetId>,
        include_internal: bool,
        out: &mut Vec<WidgetNode>,
        max_nodes: usize,
    ) -> bool {
        if out.len() >= max_nodes {
            return true;
        }
        let Some(element) = self.dev_elements().get(id.0) else {
            return false;
        };
        // An element arena slot and generation are already a stable opaque
        // identity.  Reusing a snapshot counter here made every refresh look
        // like a completely new tree and rendered incremental deltas useless.
        let widget_id = dev_id(self.tree_id(), id);

        let children = self.dev_visible_child_elements(element, include_internal);
        if !include_internal && is_element_internal(element) {
            for child in children {
                if self.walk_dev(child, parent, include_internal, out, max_nodes) {
                    return true;
                }
            }
            return false;
        }

        out.push(WidgetNode {
            id: widget_id,
            parent,
            type_name: inspector_type_name(element),
            key: element.widget.key().map(key_display),
            label: leaf_label(element.widget.kind()),
            child_ids: children
                .iter()
                .map(|&child| dev_id(self.tree_id(), child))
                .collect(),
            revision: dev_revision(element),
        });

        for child in children {
            if self.walk_dev(child, Some(widget_id), include_internal, out, max_nodes) {
                return true;
            }
        }
        false
    }

    /// Collapses hidden wrappers without changing mounted ancestry. An
    /// explicit enable scope encountered below a disabled scope promotes
    /// its visible descendants into the nearest visible parent's children.
    fn dev_visible_child_elements(
        &self,
        root: &crate::tree::Element,
        include_internal: bool,
    ) -> Vec<ElementId> {
        if include_internal {
            return root.children.to_vec();
        }
        let mut visible = Vec::new();
        let mut frames = Vec::new();
        let mut siblings = root.children.iter();
        let mut disabled = inspector_scope_disabled(root, false);
        loop {
            let Some(&child) = siblings.next() else {
                let Some((parent_siblings, parent_disabled)) = frames.pop() else {
                    break;
                };
                siblings = parent_siblings;
                disabled = parent_disabled;
                continue;
            };
            let Some(element) = self.dev_elements().get(child.0) else {
                continue;
            };
            let next_disabled = inspector_scope_disabled(element, disabled);
            if disabled || next_disabled || is_element_internal(element) {
                frames.push((siblings, disabled));
                siblings = element.children.iter();
                disabled = next_disabled;
            } else {
                visible.push(child);
            }
        }
        visible
    }

    /// Returns the actual element path, even through hidden inspector scopes.
    /// Each step reports its unfiltered immediate children, not a full tree.
    pub fn devtools_parent_chain(
        &self,
        target: ElementId,
    ) -> Result<Vec<InspectorPathNode>, ErrorCode> {
        let mut path = Vec::new();
        let mut current = Some(target);
        let mut next = None;
        let mut remaining = MAX_SNAPSHOT_NODES;
        while let Some(id) = current {
            let element = self.dev_elements().get(id.0).ok_or(ErrorCode::StaleId)?;
            remaining = remaining
                .checked_sub(1 + element.children.len())
                .ok_or(ErrorCode::InternalError)?;
            let child_index = next
                .map(|next_id| {
                    element
                        .children
                        .iter()
                        .position(|&child| child == next_id)
                        .ok_or(ErrorCode::InternalError)
                })
                .transpose()?;
            let children = element
                .children
                .iter()
                .map(|&child| {
                    let element = self.dev_elements().get(child.0).ok_or(ErrorCode::StaleId)?;
                    Ok(inspector_node(self.tree_id(), child, element))
                })
                .collect::<Result<_, ErrorCode>>()?;
            path.push(InspectorPathNode {
                node: inspector_node(self.tree_id(), id, element),
                children,
                child_index,
            });
            next = current;
            current = element.parent;
        }
        path.reverse();
        Ok(path)
    }

    /// Returns immediate diagnostic children, promoting descendants through
    /// disabled scopes in place. An enable scope encountered while already
    /// enabled is itself visible; a scope that changes visibility is elided.
    pub fn devtools_inspector_children(
        &self,
        id: ElementId,
    ) -> Result<Vec<InspectorNode>, ErrorCode> {
        self.devtools_inspector_children_matching(id, |_| true)
    }

    /// Returns nearest visible source-local descendants in sibling order.
    /// Nonlocal nodes are transparent, not dead ends, and disabled inspector
    /// scopes still hide their contents unless explicitly re-enabled.
    pub fn devtools_inspector_summary_children(
        &self,
        id: ElementId,
        roots: &crate::FlutterInspectorProjectRoots,
    ) -> Result<Vec<InspectorNode>, ErrorCode> {
        self.devtools_inspector_children_matching(id, |child| {
            !cfg!(feature = "devtools") || self.is_element_local_creation(child, roots)
        })
    }

    fn devtools_inspector_children_matching(
        &self,
        id: ElementId,
        include: impl Fn(ElementId) -> bool,
    ) -> Result<Vec<InspectorNode>, ErrorCode> {
        self.devtools_inspector_child_ids(id, include)?
            .into_iter()
            .map(|child| {
                let element = self.dev_elements().get(child.0).ok_or(ErrorCode::StaleId)?;
                Ok(inspector_node(self.tree_id(), child, element))
            })
            .collect()
    }

    /// The nearest descendants an inspector shows below an element: those
    /// that no scope hides and that `include` accepts.
    pub fn devtools_inspector_child_ids(
        &self,
        id: ElementId,
        include: impl Fn(ElementId) -> bool,
    ) -> Result<Vec<ElementId>, ErrorCode> {
        let root = self.dev_elements().get(id.0).ok_or(ErrorCode::StaleId)?;
        // Iterator frames preserve sibling order and use O(depth) work
        // memory, including for wide, hidden subtrees.
        let mut frames = vec![(root.children.iter(), false)];
        let mut result = Vec::new();
        while let Some((siblings, disabled)) = frames.last_mut() {
            let Some(&child) = siblings.next() else {
                frames.pop();
                continue;
            };
            let disabled = *disabled;
            let element = self.dev_elements().get(child.0).ok_or(ErrorCode::StaleId)?;
            let next_disabled = inspector_scope_disabled(element, disabled);
            if disabled || next_disabled || !include(child) {
                frames.push((element.children.iter(), next_disabled));
            } else {
                if result.len() == MAX_SNAPSHOT_NODES {
                    return Err(ErrorCode::InternalError);
                }
                result.push(child);
            }
        }
        Ok(result)
    }

    /// Resolves an opaque DevTools id to a currently mounted element.  The
    /// generation check rejects stale arena slots after unmount/reuse.
    pub fn devtools_resolve_id(&self, target: DevWidgetId) -> Option<ElementId> {
        let (tree, slot, generation) = target.retained_tree_parts();
        if tree != self.tree_id() {
            return None;
        }
        let raw = ArenaId::try_from_parts(slot, generation)?;
        self.dev_elements().get(raw).map(|_| ElementId(raw))
    }

    /// Opaque DevTools identity for a currently mounted element.
    pub fn devtools_id_for_element(&self, id: ElementId) -> Option<DevWidgetId> {
        self.element_exists(id)
            .then_some(dev_id(self.tree_id(), id))
    }

    /// Bounded world bounds from existing retained geometry. The caller owns
    /// the returned compact rectangles and may turn them into one diagnostic
    /// display list; this method never marks a render node dirty.
    pub fn devtools_layout_bounds(&self, limit: usize) -> Vec<[f32; 4]> {
        self.dev_elements()
            .iter()
            .filter_map(|(raw, _)| self.element_bounds(ElementId(raw)).map(rect_array))
            .take(limit.min(MAX_OVERLAY_NODES))
            .collect()
    }

    /// Bounded selected-subtree geometry. The selected node itself is
    /// included and traversal follows retained child links exactly.
    pub fn devtools_subtree_layout_bounds(&self, root: ElementId, limit: usize) -> Vec<[f32; 4]> {
        let mut out = Vec::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if out.len() == limit.min(MAX_OVERLAY_NODES) {
                break;
            }
            if let Some(bounds) = self.element_bounds(id) {
                out.push(rect_array(bounds));
            }
            if let Some(element) = self.dev_elements().get(id.0) {
                stack.extend(element.children.iter().rev().copied());
            }
        }
        out
    }

    /// Type label for a retained target without serializing its properties.
    pub fn devtools_node_type_name(&self, id: ElementId) -> Option<String> {
        Some(
            self.dev_elements()
                .get(id.0)?
                .widget
                .kind()
                .dev_type_name_widget(),
        )
    }

    /// Exact stored baseline and clip geometry for a selected node. Baselines
    /// are transformed through the same retained Kurbo world transform used
    /// for painting and semantics.
    pub fn devtools_overlay_geometry(&self, id: ElementId) -> Option<DevOverlayGeometry> {
        let element = self.dev_elements().get(id.0)?;
        let render = self.dev_renders().get(element.render.0)?;
        let bounds = self.element_bounds(id).map(rect_array)?;
        let (_, world, _) = self.devtools_layout_transforms(id)?;
        let baseline_y = render.baseline.map(|baseline| {
            world
                .transform_point(incular_core::Offset::new(0., baseline))
                .y
        });
        let content_bounds = if let RenderKind::Padding { padding } = render.object.kind() {
            let local = Rect::from_origin_size(
                incular_core::Offset::new(padding.left, padding.top),
                Size::new(
                    (render.size.width - padding.horizontal()).max(0.),
                    (render.size.height - padding.vertical()).max(0.),
                ),
            );
            Some(rect_array(world.transform_rect_bbox(local)))
        } else {
            None
        };
        Some(DevOverlayGeometry {
            bounds,
            content_bounds,
            baseline_y,
            clip_bounds: render.object.layers.may_clip().then_some(bounds),
        })
    }

    /// Existing semantic bounds, in retained reading order. Labels stay in
    /// the semantic tree and are intentionally not copied into overlay state.
    pub fn devtools_semantics_bounds(&self, limit: usize) -> Vec<[f32; 4]> {
        self.semantics()
            .iter()
            .map(|(_, node)| rect_array(node.bounds))
            .take(limit.min(MAX_OVERLAY_NODES))
            .collect()
    }

    /// Bounds of retained nodes that participate in real pointer routing.
    /// IgnorePointer regions are omitted; AbsorbPointer remains visible as it
    /// is itself the resolved hit target.
    pub fn devtools_hit_regions(&self, limit: usize) -> Vec<[f32; 4]> {
        self.dev_elements()
            .iter()
            .filter(|(_, element)| {
                matches!(
                    element.widget.kind(),
                    WidgetKind::Button(_)
                        | WidgetKind::TextField(_)
                        | WidgetKind::SelectableText { .. }
                        | WidgetKind::SelectionArea { .. }
                        | WidgetKind::SelectionContainer { .. }
                        | WidgetKind::SelectionListener { .. }
                        | WidgetKind::Gesture { .. }
                        | WidgetKind::RawInput { .. }
                        | WidgetKind::Draggable { .. }
                        | WidgetKind::DragTarget { .. }
                        | WidgetKind::AbsorbPointer {
                            absorbing: true,
                            ..
                        }
                        | WidgetKind::Scroll { .. }
                        | WidgetKind::SliverViewport { .. }
                )
            })
            .filter_map(|(raw, _)| self.element_bounds(ElementId(raw)).map(rect_array))
            .take(limit.min(MAX_OVERLAY_NODES))
            .collect()
    }

    /// Actual retained scroll viewport bounds. Sliver materialization remains
    /// visible through its existing child layout rectangles.
    pub fn devtools_scroll_viewports(&self, limit: usize) -> Vec<[f32; 4]> {
        self.dev_elements()
            .iter()
            .filter(|(_, element)| {
                matches!(
                    element.widget.kind(),
                    WidgetKind::Scroll { .. } | WidgetKind::SliverViewport { .. }
                )
            })
            .filter_map(|(raw, _)| self.element_bounds(ElementId(raw)).map(rect_array))
            .take(limit.min(MAX_OVERLAY_NODES))
            .collect()
    }

    /// Application-relevant retained compositor boundaries, projected via
    /// their owning elements. Internal transform plumbing is not duplicated.
    pub fn devtools_layer_bounds(&self, limit: usize) -> Vec<[f32; 4]> {
        self.dev_elements()
            .iter()
            .filter(|(raw, _)| self.devtools_is_layer_boundary(ElementId(*raw)))
            .filter_map(|(raw, _)| self.element_bounds(ElementId(raw)).map(rect_array))
            .take(limit.min(MAX_OVERLAY_NODES))
            .collect()
    }

    /// Bounded per-node counters plus retained world geometry for phase
    /// flashes. The UI samples this only while a corresponding overlay is on.
    pub fn devtools_phase_nodes(&self, limit: usize) -> Vec<DevPhaseNode> {
        self.dev_elements()
            .iter()
            .filter_map(|(raw, element)| {
                let id = ElementId(raw);
                Some(DevPhaseNode {
                    id: dev_id(self.tree_id(), id),
                    bounds: self.element_bounds(id).map(rect_array)?,
                    builds: element.dev.builds,
                    layouts: element.dev.layouts,
                    paints: element.dev.paints,
                    semantics: element.dev.semantic_updates,
                    composites: element.dev.composites,
                })
            })
            .take(limit.min(MAX_OVERLAY_NODES))
            .collect()
    }

    /// The measured portion of inspector details. This reuses retained
    /// layout and does not build layout history, properties, or signal data.
    pub fn devtools_element_state(&self, id: ElementId) -> Option<ElementState> {
        let element = self.dev_elements().get(id.0)?;
        let render_node = self.dev_renders().get(element.render.0)?;
        // The arena starts with zero placeholders. Constraints are committed
        // alongside measured geometry, including a genuine zero-size result.
        let measured = render_node.constraints.is_some();
        let constraints = render_node.constraints.map(|c| DebugValue::Constraints {
            min_width: c.min_width(),
            max_width: c.max_width(),
            min_height: c.min_height(),
            max_height: c.max_height(),
        });
        Some(ElementState {
            mount_generation: u64::from(id.0.generation()),
            builds: per_node_builds(element),
            layouts: per_node_layouts(element),
            paints: per_node_paints(element),
            composites: per_node_composites(element),
            semantic_updates: per_node_semantic_updates(element),
            constraints,
            size: measured.then_some([render_node.size.width, render_node.size.height]),
            offset: measured.then_some([render_node.offset.x, render_node.offset.y]),
            world_bounds: if measured {
                self.element_bounds(id).map(rect_array)
            } else {
                None
            },
            baseline: render_node.baseline,
            clip: (measured && render_node.object.layers.may_clip()).then(|| {
                [
                    render_node.offset.x,
                    render_node.offset.y,
                    render_node.size.width,
                    render_node.size.height,
                ]
            }),
        })
    }

    /// Full details for one element: counters, layout state, invalidation
    /// cause, and curated Inspectable properties.
    pub fn devtools_node_details(
        &self,
        id: ElementId,
        dev_id: DevWidgetId,
        window_id: DevWindowId,
    ) -> Option<NodeDetails> {
        let element = self.dev_elements().get(id.0)?;
        let state = self.devtools_element_state(id)?;
        #[cfg(feature = "devtools")]
        let properties = crate::devtools_props::inspect_properties(element.widget.kind());
        #[cfg(not(feature = "devtools"))]
        let properties = Vec::new();

        let invalidation = last_invalidation(element);
        let layout = self.devtools_layout_inspection(id);

        Some(NodeDetails {
            id: dev_id,
            window: window_id,
            type_name: element.widget.kind().dev_type_name_widget(),
            key: element.widget.key().map(key_display),
            state,
            layout,
            layout_history: layout_history(element),
            work_reasons: WorkReasons {
                layout: element.dev.layout_reason.clone(),
                paint: element.dev.paint_reason.clone(),
                composite: element.dev.composite_reason.clone(),
            },
            properties,
            property_changes: property_changes(element),
            invalidation_causes: invalidation_causes(element),
            consumed_signals: Vec::new(),
            invalidation,
            render: Some(incular_devtools_protocol::DevRenderId::new(
                u64::from(element.render.0.index()),
                u64::from(element.render.0.generation()),
            )),
            semantics: self.dev_semantic_ids().get(&id).map(|semantic| {
                DevSemanticsId::new(
                    u64::from(semantic.0.index()),
                    u64::from(semantic.0.generation()),
                )
            }),
            // A preview's annotation is where it was written, not the
            // generated code that builds it.
            source: self
                .preview_inspector_source(id)
                .and_then(|source| {
                    Some(incular_devtools_protocol::SourceLocation {
                        file: source.uri.clone(),
                        line: source.line?,
                        column: source.column?,
                    })
                })
                .or_else(|| {
                    let source = element.widget.inspector_source()?;
                    Some(incular_devtools_protocol::SourceLocation {
                        file: source.file().into(),
                        line: source.line(),
                        column: source.column(),
                    })
                }),
        })
    }

    /// Converts exact retained layout and compositor geometry to a compact,
    /// immutable DevTools snapshot. No layout algorithms are duplicated here:
    /// child constraints, offsets, sizes and transforms are observations from
    /// the completed pass.
    pub fn devtools_layout_inspection(&self, id: ElementId) -> Option<LayoutInspection> {
        let element = self.dev_elements().get(id.0)?;
        let render = self.dev_renders().get(element.render.0)?;
        let constraints = Some(render.constraints?);
        let size = render.size;
        let offset = render.offset;
        let (local, world, content) = self.devtools_layout_transforms(id)?;
        let local_transform = transform_array(local);
        let world_transform = transform_array(world);
        let world_bounds = self.element_bounds(id).map(rect_array)?;
        let padding = match render.object.kind() {
            RenderKind::Padding { padding } => {
                Some([padding.left, padding.top, padding.right, padding.bottom])
            }
            _ => None,
        };
        let content_bounds = padding.map_or(
            [0., 0., size.width, size.height],
            |[left, top, right, bottom]| {
                [
                    left,
                    top,
                    (size.width - left - right).max(0.),
                    (size.height - top - bottom).max(0.),
                ]
            },
        );
        let details = self.devtools_layout_details(id, element, constraints, size, content);
        Some(LayoutInspection {
            node: dev_id(self.tree_id(), id),
            parent: element.parent.map(|parent| dev_id(self.tree_id(), parent)),
            incoming_constraints: constraints.map(debug_constraints),
            resolved_size: [size.width, size.height],
            local_offset: [offset.x, offset.y],
            local_transform,
            world_transform,
            world_bounds,
            content_bounds,
            padding,
            clip: render.object.layers.may_clip().then_some(world_bounds),
            baseline: render.baseline,
            parent_flex: self
                .devtools_flex_parent_data(id)
                .map(|(factor, fit)| FlexParentData {
                    factor,
                    fit: match fit {
                        incular_config::FlexFit::Tight => FlexParentFit::Tight,
                        incular_config::FlexFit::Loose => FlexParentFit::Loose,
                    },
                }),
            details,
        })
    }

    fn devtools_layout_details(
        &self,
        id: ElementId,
        element: &crate::tree::Element,
        constraints: Option<incular_config::Constraints>,
        size: Size,
        content_transform: incular_core::Transform,
    ) -> LayoutDetails {
        match element.widget.kind() {
            WidgetKind::Box { .. } | WidgetKind::Decorated { .. } | WidgetKind::Button(_) => {
                LayoutDetails::Box
            }
            WidgetKind::Flex { axis, spacing, .. } => {
                self.devtools_flex_details(element, *axis, *spacing, constraints, size)
            }
            kind @ (WidgetKind::Stack { .. } | WidgetKind::IndexedStack { .. }) => {
                let indexed = matches!(kind, WidgetKind::IndexedStack { .. });
                let (alignment, index) = self
                    .dev_renders()
                    .get(element.render.0)
                    .and_then(|render| match render.object.kind() {
                        RenderKind::Stack { stack } => Some((stack.alignment, None)),
                        RenderKind::IndexedStack {
                            alignment, index, ..
                        } => Some((*alignment, *index)),
                        _ => None,
                    })
                    .unwrap_or((Alignment::TOP_LEFT, None));
                self.devtools_stack_details(element, alignment, indexed, index)
            }
            WidgetKind::Positioned {
                left,
                right,
                top,
                bottom,
                width,
                height,
                ..
            } => LayoutDetails::Positioned {
                left: *left,
                right: *right,
                top: *top,
                bottom: *bottom,
                width: *width,
                height: *height,
            },
            WidgetKind::Transform { .. }
            | WidgetKind::Scale { .. }
            | WidgetKind::Affine { .. }
            | WidgetKind::Rotation { .. } => {
                let matrix = transform_array(content_transform);
                LayoutDetails::Transform {
                    determinant: matrix[0] * matrix[3] - matrix[1] * matrix[2],
                    invertible: content_transform.inverse().is_some(),
                    matrix,
                }
            }
            WidgetKind::FittedBox { .. } => {
                let Some(RenderKind::FittedBox { fit, alignment, .. }) = self
                    .dev_renders()
                    .get(element.render.0)
                    .map(|render| render.object.kind())
                else {
                    return LayoutDetails::Box;
                };
                let matrix = transform_array(content_transform);
                let source_size = element.children.first().and_then(|child| {
                    let child = self.dev_elements().get(child.0)?;
                    let render = self.dev_renders().get(child.render.0)?;
                    Some([render.size.width, render.size.height])
                });
                LayoutDetails::Fitted {
                    fit: format!("{fit:?}"),
                    alignment: [alignment.x, alignment.y],
                    source_size,
                    destination_size: [size.width, size.height],
                    determinant: matrix[0] * matrix[3] - matrix[1] * matrix[2],
                    invertible: content_transform.inverse().is_some(),
                    matrix,
                }
            }
            WidgetKind::Scroll { controller, .. } => LayoutDetails::Scroll {
                axis: "vertical".into(),
                viewport_extent: controller.viewport_extent(),
                content_extent: controller.content_extent(),
                offset: controller.offset(),
                min_scroll: 0.,
                max_scroll: controller.max_offset(),
            },
            WidgetKind::SliverViewport { .. } => {
                self.devtools_sliver_viewport_diagnostics(id).map_or_else(
                    || LayoutDetails::Custom {
                        layout_kind: "SliverViewport (unavailable)".into(),
                    },
                    |diagnostics| LayoutDetails::LazyViewport {
                        item_count: diagnostics.logical_item_count,
                        materialized_start: diagnostics.materialized_range.start,
                        materialized_end: diagnostics.materialized_range.end,
                        materialized_items: diagnostics.materialized_item_count,
                        viewport_extent: diagnostics.viewport_extent,
                        cache_extent: diagnostics.cache_extent,
                        scroll_offset: diagnostics.scroll_offset,
                    },
                )
            }
            WidgetKind::Text {
                text,
                max_lines,
                overflow,
                ..
            } => LayoutDetails::Text {
                text_length: text.chars().count(),
                max_lines: max_lines.flatten(),
                overflow: overflow
                    .map_or_else(|| "inherited".to_owned(), |value| format!("{value:?}")),
                line_count: self.devtools_text_line_count(id),
            },
            WidgetKind::SelectableText { text, .. } => LayoutDetails::Text {
                text_length: text.chars().count(),
                max_lines: None,
                overflow: "Visible".into(),
                line_count: self.devtools_text_line_count(id),
            },
            _ => LayoutDetails::Custom {
                layout_kind: element.widget.kind().dev_type_name_widget(),
            },
        }
    }

    fn devtools_flex_details(
        &self,
        element: &crate::tree::Element,
        axis: Axis,
        spacing: f32,
        constraints: Option<incular_config::Constraints>,
        size: Size,
    ) -> LayoutDetails {
        let children = element
            .children
            .iter()
            .enumerate()
            .filter_map(|(index, child_id)| {
                let child = self.dev_elements().get(child_id.0)?;
                let render = self.dev_renders().get(child.render.0)?;
                let (flex, fit) = self
                    .devtools_flex_slot(*child_id)
                    .map_or((None, None), |(_, flex, fit)| {
                        (Some(flex), Some(format!("{fit:?}")))
                    });
                let allocated_main_extent = render
                    .constraints
                    .map(|constraints| match axis {
                        Axis::Horizontal => constraints.max_width(),
                        Axis::Vertical => constraints.max_height(),
                    })
                    .filter(|extent| extent.is_finite());
                Some(FlexChildInspection {
                    node: dev_id(self.tree_id(), *child_id),
                    index,
                    type_name: child.widget.kind().dev_type_name_widget(),
                    size: [render.size.width, render.size.height],
                    offset: [render.offset.x, render.offset.y],
                    flex,
                    fit,
                    allocated_main_extent,
                    actual_main_extent: axis.main_extent(render.size),
                    cross_extent: axis.cross_extent(render.size),
                })
            })
            .collect::<Vec<_>>();
        let available_main = constraints.and_then(|constraints| {
            let value = match axis {
                Axis::Horizontal => constraints.max_width(),
                Axis::Vertical => constraints.max_height(),
            };
            value.is_finite().then_some(value)
        });
        let (mut non_flex_extent, mut flexible_extent) = (0.0, 0.0);
        for child in &children {
            let extent = f64::from(child.actual_main_extent);
            if available_main.is_some() && child.flex.is_some_and(|factor| factor > 0) {
                flexible_extent += extent;
            } else {
                non_flex_extent += extent;
            }
        }
        let gaps = f64::from(spacing) * children.len().saturating_sub(1) as f64;
        let fixed_occupancy = non_flex_extent + gaps;
        let used_extent = (fixed_occupancy + flexible_extent) as f32;
        let resolved_main = axis.main_extent(size);
        // As in flex layout, independently rounded flexible shares do not
        // constitute an overflow. Only fixed children and gaps can exceed
        // the bounded main-axis budget.
        let overflow =
            available_main.map_or(0., |maximum| (fixed_occupancy as f32 - maximum).max(0.));
        LayoutDetails::Flex {
            axis: if axis.is_horizontal() {
                "horizontal"
            } else {
                "vertical"
            }
            .into(),
            available_main,
            non_flex_extent: non_flex_extent as f32,
            flexible_extent: flexible_extent as f32,
            used_extent,
            remaining_extent: (resolved_main - used_extent).max(0.),
            overflow,
            children,
        }
    }

    fn devtools_stack_details(
        &self,
        element: &crate::tree::Element,
        alignment: incular_config::Alignment,
        indexed: bool,
        indexed_active: Option<usize>,
    ) -> LayoutDetails {
        let children = element
            .children
            .iter()
            .enumerate()
            .filter_map(|(index, child_id)| {
                let child = self.dev_elements().get(child_id.0)?;
                let render = self.dev_renders().get(child.render.0)?;
                let (left, right, top, bottom, width, height) = match child.widget.kind() {
                    WidgetKind::Positioned {
                        left,
                        right,
                        top,
                        bottom,
                        width,
                        height,
                        ..
                    } => (*left, *right, *top, *bottom, *width, *height),
                    _ => (None, None, None, None, None, None),
                };
                Some(StackChildInspection {
                    node: dev_id(self.tree_id(), *child_id),
                    index,
                    type_name: child.widget.kind().dev_type_name_widget(),
                    bounds: [
                        render.offset.x,
                        render.offset.y,
                        render.size.width,
                        render.size.height,
                    ],
                    painted: !indexed || indexed_active == Some(index),
                    left,
                    right,
                    top,
                    bottom,
                    width,
                    height,
                })
            })
            .collect();
        LayoutDetails::Stack {
            alignment: [alignment.x, alignment.y],
            indexed_active,
            children,
        }
    }

    /// Human-readable ancestor path for signal-subscriber rows.
    pub fn devtools_element_path(&self, id: ElementId) -> String {
        let mut parts = Vec::new();
        let mut cursor = Some(id);
        while let Some(current) = cursor {
            match self.dev_elements().get(current.0) {
                Some(element) => {
                    parts.push(element.widget.kind().dev_type_name_widget());
                    cursor = element.parent;
                }
                None => break,
            }
        }
        parts.reverse();
        parts.join(" / ")
    }

    /// Deepest application-facing element at `point` for Select Widget mode.
    pub fn devtools_deepest_at(&self, point: incular_core::Offset) -> Option<ElementId> {
        let render = self.hit_test(point)?;
        self.element_for_render(render)
    }
}

fn debug_constraints(constraints: incular_config::Constraints) -> DebugValue {
    DebugValue::Constraints {
        min_width: constraints.min_width(),
        max_width: constraints.max_width(),
        min_height: constraints.min_height(),
        max_height: constraints.max_height(),
    }
}

fn rect_array(rect: Rect) -> [f32; 4] {
    [
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    ]
}

fn transform_array(transform: incular_core::Transform) -> [f32; 6] {
    let coefficients = transform.to_kurbo().as_coeffs();
    [
        coefficients[0] as f32,
        coefficients[1] as f32,
        coefficients[2] as f32,
        coefficients[3] as f32,
        coefficients[4] as f32,
        coefficients[5] as f32,
    ]
}

#[cfg(feature = "devtools")]
fn property_changes(
    element: &crate::tree::Element,
) -> Vec<incular_devtools_protocol::PropertyChange> {
    element.dev.property_changes.clone()
}

#[cfg(not(feature = "devtools"))]
fn property_changes(
    _element: &crate::tree::Element,
) -> Vec<incular_devtools_protocol::PropertyChange> {
    Vec::new()
}

pub(crate) fn dev_id(tree: u64, id: ElementId) -> DevWidgetId {
    DevWidgetId::from_retained_tree(tree, id.0.index(), id.0.generation())
}

fn per_node_builds(element: &crate::tree::Element) -> u64 {
    #[cfg(feature = "devtools")]
    {
        element.dev.builds
    }
    #[cfg(not(feature = "devtools"))]
    {
        let _ = element;
        0
    }
}
fn per_node_layouts(element: &crate::tree::Element) -> u64 {
    #[cfg(feature = "devtools")]
    {
        element.dev.layouts
    }
    #[cfg(not(feature = "devtools"))]
    {
        let _ = element;
        0
    }
}
fn per_node_paints(element: &crate::tree::Element) -> u64 {
    #[cfg(feature = "devtools")]
    {
        element.dev.paints
    }
    #[cfg(not(feature = "devtools"))]
    {
        let _ = element;
        0
    }
}
fn per_node_composites(element: &crate::tree::Element) -> u64 {
    #[cfg(feature = "devtools")]
    {
        element.dev.composites
    }
    #[cfg(not(feature = "devtools"))]
    {
        let _ = element;
        0
    }
}
fn per_node_semantic_updates(element: &crate::tree::Element) -> u64 {
    #[cfg(feature = "devtools")]
    {
        element.dev.semantic_updates
    }
    #[cfg(not(feature = "devtools"))]
    {
        let _ = element;
        0
    }
}

#[cfg(feature = "devtools")]
fn layout_history(element: &crate::tree::Element) -> Vec<LayoutHistoryEntry> {
    element
        .dev
        .layout_history
        .iter()
        .map(|entry| LayoutHistoryEntry {
            sequence: entry.sequence,
            old_constraints: entry.old_constraints.map(debug_constraints),
            new_constraints: debug_constraints(entry.new_constraints),
            old_size: [entry.old_size.width, entry.old_size.height],
            new_size: [entry.new_size.width, entry.new_size.height],
            cause: entry.cause.clone(),
        })
        .collect()
}

#[cfg(not(feature = "devtools"))]
fn layout_history(_element: &crate::tree::Element) -> Vec<LayoutHistoryEntry> {
    Vec::new()
}

#[cfg(feature = "devtools")]
fn last_invalidation(element: &crate::tree::Element) -> Option<InvalidationReason> {
    element.dev.last_cause.as_ref().map(map_cause)
}

#[cfg(not(feature = "devtools"))]
fn last_invalidation(_element: &crate::tree::Element) -> Option<InvalidationReason> {
    None
}

#[cfg(feature = "devtools")]
fn invalidation_causes(element: &crate::tree::Element) -> Vec<InvalidationReason> {
    element
        .dev
        .invalidation_causes
        .iter()
        .map(map_cause)
        .collect()
}

#[cfg(not(feature = "devtools"))]
fn invalidation_causes(_element: &crate::tree::Element) -> Vec<InvalidationReason> {
    Vec::new()
}

#[cfg_attr(
    not(feature = "devtools"),
    expect(
        dead_code,
        reason = "only the devtools feature maps causes for snapshots"
    )
)]
pub(crate) fn map_cause(cause: &InvalidationCause) -> InvalidationReason {
    match cause {
        InvalidationCause::Signal { id, name, old, new } => InvalidationReason::SignalWrite {
            signal: incular_devtools_protocol::DevSignalId::new(*id, 1),
            name: name.clone().unwrap_or_default(),
            old: old.clone(),
            new: new.clone(),
        },
        InvalidationCause::ParentReconciliation => InvalidationReason::ParentReconciliation {
            changed: Vec::new(),
        },
        InvalidationCause::WidgetConfigurationChanged => {
            InvalidationReason::WidgetConfigurationChanged
        }
        InvalidationCause::EnvironmentChanged => InvalidationReason::EnvironmentChanged {
            field: String::new(),
            old: None,
            new: None,
        },
        InvalidationCause::LocaleChanged => InvalidationReason::LocaleChanged,
        InvalidationCause::WindowMetricsChanged => InvalidationReason::WindowMetricsChanged,
        InvalidationCause::ConstraintsChanged => InvalidationReason::ConstraintsChanged,
        InvalidationCause::Animation => InvalidationReason::Animation,
        InvalidationCause::TaskCompletion => InvalidationReason::TaskCompletion,
        InvalidationCause::Navigation => InvalidationReason::Navigation,
        InvalidationCause::Restoration => InvalidationReason::Restoration,
        InvalidationCause::Manual => InvalidationReason::ManualInvalidation,
        InvalidationCause::Mounted => InvalidationReason::Mounted,
    }
}

fn dev_revision(element: &crate::tree::Element) -> u64 {
    #[cfg(feature = "devtools")]
    {
        element.dev.revision
    }
    #[cfg(not(feature = "devtools"))]
    {
        let _ = element;
        0
    }
}

fn inspector_node(tree: u64, id: ElementId, element: &crate::tree::Element) -> InspectorNode {
    let widget = &element.widget;
    InspectorNode {
        id: dev_id(tree, id),
        type_name: inspector_type_name(element),
        key: widget.key().map(key_display),
        label: leaf_label(widget.kind()),
    }
}

fn is_element_internal(element: &crate::tree::Element) -> bool {
    matches!(
        element.widget.kind(),
        WidgetKind::RepaintBoundary { .. } | WidgetKind::LayoutBuilder { .. }
    )
}

fn inspector_scope_disabled(element: &crate::tree::Element, inherited: bool) -> bool {
    match element.widget.environment_value::<InspectorScope>() {
        Some(InspectorScope::Disabled) => true,
        Some(InspectorScope::Enabled) => false,
        None => inherited,
    }
}

fn inspector_type_name(element: &crate::tree::Element) -> String {
    match element.widget.environment_value::<InspectorScope>() {
        Some(scope) => scope.type_name().into(),
        None => element.widget.kind().dev_type_name_widget(),
    }
}

fn key_display(key: &Key) -> String {
    match key {
        Key::Value(value) => format!("<{value}>"),
        Key::Unique(key) => format!("{key:?}"),
        Key::Object(key) => format!("{key:?}"),
        Key::TypedValue(key) => format!("{key:?}"),
        Key::GridCell(index) => format!("<grid cell {index}>"),
        Key::TableDecoration(index) => format!("<table decoration {index}>"),
        Key::SwitcherEntry(index) => format!("<switcher entry {index}>"),
        Key::WidgetsAppEntry(index) => format!("<WidgetsApp route {index}>"),
        Key::VisibilityRetention(topology) => format!("<visibility retention {topology}>"),
        Key::String(text) => text.clone(),
        Key::PageStorage(key) => format!("{key:?}"),
        Key::Global(key) => format!("[GlobalKey#{}]", key.id()),
        Key::GlobalObject(key) | Key::SliverDelegateGlobalObject(key) => format!("{key:?}"),
        Key::SliverDelegateGlobal(key) => format!("[delegate GlobalKey#{}]", key.id()),
    }
}

/// Truncated leaf labels. Editable field content is privacy-sensitive and
/// never leaves the target; only neutral summaries cross the wire.
fn leaf_label(kind: &WidgetKind) -> Option<String> {
    match kind {
        WidgetKind::Text { text, .. } | WidgetKind::SelectableText { text, .. } => {
            Some(truncate(text, 48))
        }
        WidgetKind::Button(spec) => spec
            .child
            .as_ref()
            .and_then(|child| child.text_if_any().map(|text| truncate(&text, 32))),
        WidgetKind::SelectionArea { child, .. }
        | WidgetKind::SelectionContainer { child, .. }
        | WidgetKind::SelectionListener { child, .. }
        | WidgetKind::IndexedSemantics { child, .. }
        | WidgetKind::SemanticsDebugger { child, .. } => {
            child.text_if_any().map(|text| truncate(&text, 48))
        }
        WidgetKind::TextField(spec) => {
            let kind_word = if spec.multiline {
                "multiline field"
            } else {
                "field"
            };
            Some(if spec.placeholder.is_empty() {
                kind_word.to_owned()
            } else {
                format!("{} ({})", kind_word, truncate(&spec.placeholder, 24))
            })
        }
        _ => None,
    }
}
