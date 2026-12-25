use super::super::{
    intrinsics::{
        IntrinsicKind, LayoutBuilderMeasure, custom_intrinsic_bounds, forwards_intrinsic_child,
        overflow_bar_intrinsic_extent,
    },
    *,
};
use crate::tree::widget::aligned_child_offset;

fn invalid_constraint_transform(error: ConstraintMappingError) -> TreeError {
    use std::fmt::Write as _;

    let mut reason = format!(
        "transformed constraints are not normalized: {:?} (incoming bounds: {:?})",
        error.cause, error.input,
    );
    if let Some(source) = error.declared_at {
        let _ = write!(reason, "\nconstraint transform declared at {source}");
    }
    TreeError::InvalidWidgetConfiguration {
        widget: "ConstraintsTransformBox",
        reason,
    }
}

impl WidgetTree {
    fn probe_intrinsic_extent(
        &mut self,
        child: RenderObjectId,
        dimension: Axis,
        probe: Constraints,
    ) -> Result<f32, TreeError> {
        self.note_measured(child);
        let node = self.render_live(child, "intrinsic child remains live");
        if matches!(node.object.kind(), RenderKind::LayoutBuilder)
            && self.layout_builder_uses_constraints(child) == Some(true)
        {
            // The callback can alter the retained tree. Only real layout
            // may run it, not a probe with artificial constraints.
            return if cfg!(debug_assertions) {
                Err(TreeError::LayoutDiagnostics(
                    LayoutBuilderMeasure::Intrinsic.diagnostic(),
                ))
            } else {
                Ok(0.)
            };
        }
        if matches!(
            node.object.kind(),
            RenderKind::LayoutBuilder | RenderKind::AnimationTicker { .. }
        ) {
            let effective = self.parent_data_render(child, probe)?;
            if effective != child {
                return with_recursive_tree_stack(|| {
                    self.probe_intrinsic_extent(effective, dimension, probe)
                });
            }
        }
        let node = self.render_live(child, "intrinsic child remains live");
        let (sum, gap, child_probe) = match node.object.kind() {
            RenderKind::Visibility {
                visible,
                maintain_size,
                ..
            } => {
                if !*visible && !*maintain_size {
                    return Ok(0.0);
                }
                let Some(&grandchild) = node.children.first() else {
                    return Ok(0.0);
                };
                return with_recursive_tree_stack(|| {
                    self.probe_intrinsic_extent(grandchild, dimension, probe)
                });
            }
            RenderKind::CustomLayout {
                delegate: crate::custom_layout::CustomLayoutDelegate::RenderBox(_),
            } => {
                let cross = if dimension.is_horizontal() {
                    probe.max_height()
                } else {
                    probe.max_width()
                };
                // Intrinsics never run performLayout; a child that cannot
                // answer leaves the box without an intrinsic contribution.
                return Ok(self
                    .dry_intrinsic_extent(child, dimension, IntrinsicKind::Max, cross)
                    .unwrap_or(0.));
            }
            RenderKind::CustomLayout {
                delegate:
                    delegate @ (crate::custom_layout::CustomLayoutDelegate::Single(_)
                    | crate::custom_layout::CustomLayoutDelegate::Multi(_)
                    | crate::custom_layout::CustomLayoutDelegate::Flow(_)),
            } => {
                use crate::custom_layout::CustomLayoutDelegate;
                let cross = if dimension.is_horizontal() {
                    probe.max_height()
                } else {
                    probe.max_width()
                };
                if let Some(extent) =
                    self.dry_intrinsic_extent(child, dimension, IntrinsicKind::Max, cross)
                {
                    return Ok(extent);
                }
                // The live intrinsic query can use the size delegate, but
                // must not run child constraints or placement speculatively.
                let bounds = custom_intrinsic_bounds(dimension, cross);
                let size = self.call_preview_layout(|| match delegate {
                    CustomLayoutDelegate::Single(delegate) => delegate.get().get_size(bounds),
                    CustomLayoutDelegate::Multi(delegate) => delegate.get().get_size(bounds),
                    CustomLayoutDelegate::Flow(delegate) => delegate.get().get_size(bounds),
                    _ => unreachable!("only parent-sized custom delegates are measured here"),
                })?;
                return Ok(dimension.main_extent(bounds.constrain(size)));
            }
            RenderKind::Flex { flex, .. } if flex.direction == dimension => {
                // Passing an infinite main-axis constraint to real layout
                // would incorrectly reject Expanded before it is measured.
                let children = node.children.clone();
                let mut budget = super::super::flex_measure::MainIntrinsicFlex::new(
                    flex.spacing,
                    children.len(),
                );
                let cross = dimension.cross_extent(probe.biggest());
                for grandchild in children {
                    let slot = self.parent_data_render(grandchild, probe)?;
                    let (factor, _) = self.flex_child_metadata(slot);
                    let measured = with_recursive_tree_stack(|| {
                        if let Some(extent) =
                            self.dry_intrinsic_extent(slot, dimension, IntrinsicKind::Max, cross)
                        {
                            return Ok(extent);
                        }
                        self.probe_intrinsic_extent(slot, dimension, probe)
                    })?;
                    budget.add(measured, factor);
                }
                return Ok(budget.extent());
            }
            RenderKind::ProxyLayout {
                mode: ChildLayoutMode::MaxIntrinsicSize { maximum, .. },
            } => return Ok(dimension.main_extent(*maximum)),
            RenderKind::OverflowBar {
                spacing,
                overflow_spacing,
                ..
            } => {
                let cross = if dimension.is_horizontal() {
                    probe.max_height()
                } else {
                    probe.max_width()
                };
                let (spacing, overflow_spacing) = (*spacing, *overflow_spacing);
                let children = node.children.clone();
                return overflow_bar_intrinsic_extent(
                    &children,
                    spacing,
                    overflow_spacing,
                    dimension,
                    IntrinsicKind::Max,
                    cross,
                    |child, axis, kind, cross| self.intrinsic_extent(child, axis, kind, cross),
                );
            }
            // Flutter RenderWrap's parallel maximum intrinsic is the
            // sum of unconstrained child maxima, without inter-item
            // spacing. The perpendicular query uses the run layout.
            RenderKind::Wrap { wrap, .. } if wrap.direction == dimension => (
                true,
                0.0,
                Constraints::at_most(f32::INFINITY, f32::INFINITY),
            ),
            RenderKind::ProxyLayout {
                mode: ChildLayoutMode::QuarterTurns(_),
            } => {
                let cross = dimension.cross_extent(probe.biggest());
                if let Some(extent) =
                    self.dry_intrinsic_extent(child, dimension, IntrinsicKind::Max, cross)
                {
                    return Ok(extent);
                }
                self.layout_render(child, probe)?;
                return Ok(dimension.main_extent(
                    self.render_live(child, "rotated intrinsic child remains live")
                        .size,
                ));
            }
            RenderKind::Stack { .. } | RenderKind::IndexedStack { .. } => {
                let cross = dimension.cross_extent(probe.biggest());
                if let Some(extent) =
                    self.dry_intrinsic_extent(child, dimension, IntrinsicKind::Max, cross)
                {
                    return Ok(extent);
                }
                // Measuring the whole stack with temporary layout constraints
                // can execute a LayoutBuilder that could not answer a dry
                // query. Probe only the children contributing to its size.
                let children = node.children.clone();
                let mut extent = 0.0_f32;
                for grandchild in children {
                    if self.participates_in_stack_intrinsics(grandchild) {
                        let natural = with_recursive_tree_stack(|| {
                            self.probe_intrinsic_extent(grandchild, dimension, probe)
                        })?;
                        extent = extent.max(natural);
                    }
                }
                return Ok(extent);
            }
            RenderKind::Text { .. } | RenderKind::InlineScale { .. } => {
                let cross = match dimension {
                    Axis::Horizontal => probe.max_height(),
                    Axis::Vertical => probe.max_width(),
                };
                if let Some(extent) =
                    self.dry_intrinsic_extent(child, dimension, IntrinsicKind::Max, cross)
                {
                    return Ok(extent);
                }
                self.layout_render(child, probe)?;
                return Ok(dimension.main_extent(
                    self.render_live(child, "intrinsic child remains live during layout fallback")
                        .size,
                ));
            }
            RenderKind::AspectRatio { ratio } => {
                let cross_extent = if dimension.is_horizontal() {
                    probe.max_height()
                } else {
                    probe.max_width()
                };
                if let Some(value) = incular_layout::AspectRatio::new(*ratio)
                    .intrinsic_extent(dimension, cross_extent)
                {
                    return Ok(value);
                }
                let Some(&grandchild) = node.children.first() else {
                    return Ok(0.);
                };
                return with_recursive_tree_stack(|| {
                    self.probe_intrinsic_extent(grandchild, dimension, probe)
                });
            }
            RenderKind::Align {
                width_factor,
                height_factor,
                ..
            } => {
                let factor = if dimension.is_horizontal() {
                    width_factor
                } else {
                    height_factor
                }
                .unwrap_or(1.);
                let Some(&grandchild) = node.children.first() else {
                    return Ok(0.);
                };
                // Lay out the Align only after sizing its slot: the actual
                // size of the child isn't necessarily its intrinsic size.
                return with_recursive_tree_stack(|| {
                    self.probe_intrinsic_extent(grandchild, dimension, probe)
                })
                .map(|extent| extent * factor);
            }
            RenderKind::Unconstrained {
                constrained_axis,
                transform,
                ..
            } => {
                let Some(&grandchild) = node.children.first() else {
                    return Ok(0.);
                };
                let cross = match dimension {
                    Axis::Horizontal => probe.max_height(),
                    Axis::Vertical => probe.max_width(),
                };
                let child_probe = transformed_unconstrained_intrinsic_probe(
                    dimension,
                    cross,
                    *constrained_axis,
                    transform.as_ref(),
                )
                .map_err(invalid_constraint_transform)?;
                return with_recursive_tree_stack(|| {
                    self.probe_intrinsic_extent(grandchild, dimension, child_probe)
                });
            }
            RenderKind::Padding { padding } => {
                let horizontal = padding.horizontal();
                let vertical = padding.vertical();
                let main = if dimension.is_horizontal() {
                    horizontal
                } else {
                    vertical
                };
                let Some(&grandchild) = node.children.first() else {
                    return Ok(main);
                };
                // The child's cross constraint is measured inside the insets,
                // but the main-axis padding contributes to the parent's extent.
                let child_probe = probe.deflate(horizontal, vertical);
                let intrinsic = with_recursive_tree_stack(|| {
                    self.probe_intrinsic_extent(grandchild, dimension, child_probe)
                })?;
                return Ok(intrinsic + main);
            }
            RenderKind::Limited { .. } => {
                let cross = dimension.cross_extent(probe.biggest());
                if let Some(extent) =
                    self.dry_intrinsic_extent(child, dimension, IntrinsicKind::Max, cross)
                {
                    return Ok(extent);
                }
                let Some(&grandchild) = node.children.first() else {
                    return Ok(0.);
                };
                return with_recursive_tree_stack(|| {
                    self.probe_intrinsic_extent(grandchild, dimension, probe)
                });
            }
            kind if forwards_intrinsic_child(kind)
                || matches!(kind, RenderKind::Positioned { .. }) =>
            {
                let Some(grandchild) = node.proxied_child() else {
                    return Ok(0.0);
                };
                return with_recursive_tree_stack(|| {
                    self.probe_intrinsic_extent(grandchild, dimension, probe)
                });
            }
            // Flutter sums child intrinsics in a horizontal ListBody and takes
            // their maximum in a vertical one, for both queries. Probing the
            // body itself would supply invalid unbounded cross-axis constraints.
            RenderKind::ListBody { direction } => (direction.axis().is_horizontal(), 0.0, probe),
            // Flutter answers a Flex's cross-axis intrinsic from its children's
            // intrinsics. Laying it out under the probe would hand an
            // unbounded width to a nested Row and reject its Expanded child.
            RenderKind::Flex { flex, .. } => {
                let cross = dimension.cross_extent(probe.biggest());
                let spacing = flex.spacing;
                if let Some(extent) =
                    self.dry_intrinsic_extent(child, dimension, IntrinsicKind::Max, cross)
                {
                    return Ok(extent);
                }
                if cross.is_finite() {
                    return self.probe_flex_cross_extent(child, dimension, cross, spacing);
                }
                // Otherwise take the widest child's own intrinsic, the cross
                // axis maximum Flutter computes.
                (false, 0.0, probe)
            }
            _ => {
                self.layout_render(child, probe)?;
                return Ok(dimension
                    .main_extent(self.render_live(child, "intrinsic child remains live").size));
            }
        };
        let children = node.children.clone();
        let mut value: f32 = 0.0;
        for &grandchild in &children {
            let extent = with_recursive_tree_stack(|| {
                self.probe_intrinsic_extent(grandchild, dimension, child_probe)
            })?;
            value = if sum {
                value + extent
            } else {
                value.max(extent)
            };
        }
        Ok(value + gap * children.len().saturating_sub(1) as f32)
    }

    /// Lays out the semantic regions among the `children` of a custom paint
    /// of `size`, which cover it. `child` has been laid out.
    fn layout_painter_regions(
        &mut self,
        children: &[RenderObjectId],
        child: Option<RenderObjectId>,
        size: Size,
    ) -> Result<(Size, ChildOffsets), TreeError> {
        let mut offsets = ChildOffsets::default();
        for &region in children {
            if Some(region) != child {
                self.layout_render(region, Constraints::tight(size))?;
            }
            offsets.push(Offset::ZERO);
        }
        Ok((size, offsets))
    }

    /// The cross-axis intrinsic of a flex whose main axis is `available`
    /// long: the largest of its children, each at the length the flex gives
    /// it. An inflexible child has its own length, and the flexible ones
    /// share what is left (`RenderFlex._getIntrinsicSize`).
    fn probe_flex_cross_extent(
        &mut self,
        flex: RenderObjectId,
        dimension: Axis,
        available: f32,
        spacing: f32,
    ) -> Result<f32, TreeError> {
        let main = match dimension {
            Axis::Horizontal => Axis::Vertical,
            Axis::Vertical => Axis::Horizontal,
        };
        let children = self
            .render_live(flex, "intrinsic flex remains live")
            .children
            .clone();
        let mut free = available - spacing * children.len().saturating_sub(1) as f32;
        let mut units = 0.;
        let mut largest = 0_f32;
        for &child in &children {
            let factor = self.flex_child_metadata(child).0;
            if factor == 0 {
                let length =
                    self.intrinsic_extent(child, main, IntrinsicKind::Max, f32::INFINITY)?;
                free -= length;
                largest = largest.max(self.intrinsic_extent(
                    child,
                    dimension,
                    IntrinsicKind::Max,
                    length,
                )?);
            } else {
                units += factor as f32;
            }
        }
        for &child in &children {
            let factor = self.flex_child_metadata(child).0;
            if factor != 0 {
                let length = free.max(0.) * factor as f32 / units;
                largest = largest.max(self.intrinsic_extent(
                    child,
                    dimension,
                    IntrinsicKind::Max,
                    length,
                )?);
            }
        }
        Ok(largest)
    }

    /// The `kind` of intrinsic extent of `child` along `dimension` when it is
    /// `cross` long the other way, from a dry query if it answers one.
    fn intrinsic_extent(
        &mut self,
        child: RenderObjectId,
        dimension: Axis,
        kind: IntrinsicKind,
        cross: f32,
    ) -> Result<f32, TreeError> {
        with_recursive_tree_stack(|| {
            if let Some(extent) = self.dry_intrinsic_extent(child, dimension, kind, cross) {
                return Ok(extent);
            }
            let bounds = if dimension.is_horizontal() {
                Constraints::at_most(f32::INFINITY, cross)
            } else {
                Constraints::at_most(cross, f32::INFINITY)
            };
            self.probe_intrinsic_extent(child, dimension, bounds)
        })
    }

    pub(super) fn layout_core_kind(
        &mut self,
        id: RenderObjectId,
        kind: &RenderKind,
        children: &[RenderObjectId],
        constraints: Constraints,
    ) -> Result<(Size, ChildOffsets), TreeError> {
        Ok(match *kind {
            RenderKind::Box { desired, .. } | RenderKind::Shape { desired, .. } => {
                (constraints.constrain(desired), ChildOffsets::default())
            }
            // Flutter `RenderCustomPaint`: no preferred size fills the constraints.
            // With a child it is a proxy box.
            RenderKind::CustomPaint {
                child: Some(slot), ..
            } => {
                let child = children.get(usize::from(slot)).copied();
                let (size, offsets) = self.layout_baseline_proxy(id, child, constraints)?;
                if children.len() == 1 {
                    return Ok((size, offsets));
                }
                self.layout_painter_regions(children, child, size)?
            }
            RenderKind::CustomPaint { desired, .. } => {
                if self.preview_layout_active
                    && desired.is_none()
                    && let Some(dimension) =
                        super::super::preview_unbounded_axis(constraints, true, true)
                {
                    return Err(TreeError::UnboundedPreviewLayout {
                        widget: "RenderCustomPaint",
                        dimension,
                    });
                }
                let size = desired.map_or_else(
                    || constraints.biggest(),
                    |desired| constraints.constrain(desired),
                );
                self.layout_painter_regions(children, None, size)?
            }
            RenderKind::Colored { .. } => {
                self.layout_baseline_proxy(id, children.first().copied(), constraints)?
            }
            RenderKind::Decorated {
                desired,
                has_content,
                has_paint_child,
                ..
            } => {
                let mut offsets = ChildOffsets::default();
                let mut children = children.iter().copied();
                // The content alone determines the geometry of the proxy box.
                let (child_size, (alphabetic, ideographic)) =
                    if has_content && let Some(child) = children.next() {
                        let bounds = match desired {
                            Some(size) if has_paint_child => {
                                Constraints::tight(constraints.constrain(size))
                            }
                            Some(_) => constraints.loosen(),
                            None => constraints,
                        };
                        self.layout_render(child, bounds)?;
                        offsets.push(Offset::ZERO);
                        let content = self.render_live(child, "decorated content must remain live");
                        (content.size, content.shifted_baseline_metrics(0.0))
                    } else {
                        (Size::ZERO, (None, None))
                    };
                // RenderDecoratedBox is a proxy for the content baseline,
                // not the painter's geometry or a stale removed child.
                self.render_live_mut(id, "decorated render must remain live")
                    .set_baseline_metrics(alphabetic, ideographic);
                let wanted = desired.unwrap_or(child_size);
                let size = constraints.constrain(Size::new(
                    wanted.width.max(child_size.width),
                    wanted.height.max(child_size.height),
                ));
                // The painter can extend its paint bounds, but does not
                // contribute to layout or change the content slot.
                if has_paint_child && let Some(painter) = children.next() {
                    self.layout_render(painter, Constraints::tight(size))?;
                    offsets.push(Offset::ZERO);
                }
                (size, offsets)
            }
            RenderKind::Banner {
                ref message,
                ref text_style,
                ..
            } => {
                let (size, offsets) = if let Some(&child) = children.first() {
                    self.layout_render(child, constraints)?;
                    let child_size = self
                        .render_live(child, "retained render must remain live")
                        .size;
                    (
                        constraints.constrain(child_size),
                        ChildOffsets::One(Offset::ZERO),
                    )
                } else {
                    (constraints.constrain(Size::ZERO), ChildOffsets::default())
                };
                let _external_call = self
                    .recursion_diagnostics
                    .external_text_call("TextEngine::layout_with_options", message);
                let text_layout = self.text_engine.get_mut().layout_with_options(
                    message,
                    text_style,
                    TextLayoutOptions::new(Some(80.0), TextAlign::Center),
                );
                let node = self.render_live_mut(id, "retained render must remain live");
                node.set_text_layout(text_layout.clone());
                node.baseline = Some(text_layout.metrics.baseline);
                (size, offsets)
            }
            RenderKind::Button { desired, .. } => {
                if let Some(&child) = children.first() {
                    self.layout_render(child, constraints.loosen())?;
                    let child_size = self
                        .render_live(child, "retained render must remain live")
                        .size;
                    let size = constraints.constrain(Size::new(
                        desired.width.max(child_size.width),
                        desired.height.max(child_size.height),
                    ));
                    (
                        size,
                        ChildOffsets::One(Offset::new(
                            (size.width - child_size.width) / 2.0,
                            (size.height - child_size.height) / 2.0,
                        )),
                    )
                } else {
                    (constraints.constrain(desired), ChildOffsets::default())
                }
            }
            RenderKind::Padding { padding } => {
                let child_constraints =
                    constraints.deflate(padding.horizontal(), padding.vertical());
                if let Some(&child) = children.first() {
                    self.layout_render(child, child_constraints)?;
                    let child = self.render_live(child, "padding child must remain live");
                    let s = child.size;
                    let (alphabetic, ideographic) = child.shifted_baseline_metrics(padding.top);
                    self.render_live_mut(id, "padding render must remain live")
                        .set_baseline_metrics(alphabetic, ideographic);
                    (
                        constraints.constrain(Size::new(
                            s.width + padding.horizontal(),
                            s.height + padding.vertical(),
                        )),
                        ChildOffsets::One(Offset::new(padding.left, padding.top)),
                    )
                } else {
                    self.render_live_mut(id, "padding render must remain live")
                        .set_baseline_metrics(None, None);
                    (
                        constraints.constrain(Size::new(padding.horizontal(), padding.vertical())),
                        ChildOffsets::default(),
                    )
                }
            }
            RenderKind::Constrained {
                constraints: additional,
                fill_axes,
            } => {
                if self.preview_layout_active
                    && let Some(dimension) =
                        preview_unbounded_axis(constraints, fill_axes.0, fill_axes.1)
                {
                    return Err(TreeError::UnboundedPreviewLayout {
                        widget: "SizedBox",
                        dimension,
                    });
                }
                let child_constraints =
                    fitted_additional_constraints(constraints, additional, fill_axes);
                if let Some(&child) = children.first() {
                    self.layout_render(child, child_constraints)?;
                    let child = self.render_live(child, "retained render must remain live");
                    let size = child.size;
                    let (alphabetic, ideographic) = child.shifted_baseline_metrics(0.);
                    // RenderConstrainedBox proxies its child without a placement offset.
                    self.render_live_mut(id, "constrained render must remain live")
                        .set_baseline_metrics(alphabetic, ideographic);
                    (constraints.constrain(size), ChildOffsets::One(Offset::ZERO))
                } else {
                    self.render_live_mut(id, "constrained render must remain live")
                        .set_baseline_metrics(None, None);
                    (
                        child_constraints.constrain(Size::ZERO),
                        ChildOffsets::default(),
                    )
                }
            }
            RenderKind::Limited {
                max_width,
                max_height,
            } => {
                let child_constraints =
                    limited_child_constraints(constraints, max_width, max_height);
                if let Some(&child) = children.first() {
                    self.layout_render(child, child_constraints)?;
                    let child = self.render_live(child, "limited child must remain live");
                    let size = child.size;
                    let (alphabetic, ideographic) = child.shifted_baseline_metrics(0.);
                    self.render_live_mut(id, "limited render must remain live")
                        .set_baseline_metrics(alphabetic, ideographic);
                    (constraints.constrain(size), ChildOffsets::One(Offset::ZERO))
                } else {
                    self.render_live_mut(id, "limited render must remain live")
                        .set_baseline_metrics(None, None);
                    (
                        child_constraints.constrain(Size::ZERO),
                        ChildOffsets::default(),
                    )
                }
            }
            RenderKind::Overflow {
                min_width,
                max_width,
                min_height,
                max_height,
                alignment,
                fit,
            } => {
                let child_constraints = Constraints::new(
                    min_width.unwrap_or(constraints.min_width()),
                    max_width
                        .unwrap_or(constraints.max_width())
                        .max(min_width.unwrap_or(constraints.min_width())),
                    min_height.unwrap_or(constraints.min_height()),
                    max_height
                        .unwrap_or(constraints.max_height())
                        .max(min_height.unwrap_or(constraints.min_height())),
                );
                let fit_size = |child_size| {
                    let child_size = constraints.constrain(child_size);
                    match fit {
                        OverflowBoxFit::Max => Size::new(
                            if constraints.is_width_bounded() {
                                constraints.max_width()
                            } else {
                                child_size.width
                            },
                            if constraints.is_height_bounded() {
                                constraints.max_height()
                            } else {
                                child_size.height
                            },
                        ),
                        OverflowBoxFit::DeferToChild => child_size,
                    }
                };
                if let Some(&child) = children.first() {
                    self.layout_render(child, child_constraints)?;
                    let child = self.render_live(child, "overflow child must remain live");
                    let child_size = child.size;
                    let size = fit_size(child_size);
                    let offset = aligned_child_offset(alignment, size, child_size);
                    let (alphabetic, ideographic) = child.shifted_baseline_metrics(offset.y);
                    self.render_live_mut(id, "overflow render must remain live")
                        .set_baseline_metrics(alphabetic, ideographic);
                    (size, ChildOffsets::One(offset))
                } else {
                    self.render_live_mut(id, "overflow render must remain live")
                        .set_baseline_metrics(None, None);
                    (fit_size(Size::ZERO), ChildOffsets::default())
                }
            }
            RenderKind::SizedOverflow { size, alignment } => {
                let size = constraints.constrain(size);
                if let Some(&child) = children.first() {
                    // Flutter lays out the child with the unchanged incoming
                    // bounds rather than the wrapper's requested size.
                    self.layout_render(child, constraints)?;
                    let child = self.render_live(child, "sized overflow child must remain live");
                    let offset = aligned_child_offset(alignment, size, child.size);
                    let (alphabetic, ideographic) = child.shifted_baseline_metrics(offset.y);
                    self.render_live_mut(id, "sized overflow render must remain live")
                        .set_baseline_metrics(alphabetic, ideographic);
                    (size, ChildOffsets::One(offset))
                } else {
                    self.render_live_mut(id, "sized overflow render must remain live")
                        .set_baseline_metrics(None, None);
                    (size, ChildOffsets::default())
                }
            }
            RenderKind::Unconstrained {
                constrained_axis,
                alignment,
                ref transform,
                clip_behavior,
            } => {
                let measured = if let Some(&child) = children.first() {
                    let child_constraints = self
                        .memoized_unconstrained_bounds(
                            id,
                            constraints,
                            constrained_axis,
                            transform.as_ref(),
                            ConstraintMeasurement::Layout,
                        )
                        .map_err(invalid_constraint_transform)?;
                    self.layout_render(child, child_constraints)?;
                    let child = self.render_live(child, "retained render must remain live");
                    let size = constraints.constrain(child.size);
                    let offset = aligned_child_offset(alignment, size, child.size);
                    Some((
                        size,
                        child.size,
                        offset,
                        child.shifted_baseline_metrics(offset.y),
                    ))
                } else {
                    None
                };
                let node = self.render_live_mut(id, "overflow proxy must remain live");
                if let Some((size, child_size, offset, (alphabetic, ideographic))) = measured {
                    let overflows = offset.x < 0.
                        || offset.y < 0.
                        || offset.x + child_size.width > size.width
                        || offset.y + child_size.height > size.height;
                    node.set_baseline_metrics(alphabetic, ideographic);
                    node.object.layers.set_layout_overflow(overflows);
                    if overflows
                        && clip_behavior == Clip::None
                        && transform.is_some()
                        && cfg!(debug_assertions)
                    {
                        self.diagnostics.unclipped_constraint_overflows += 1;
                    }
                    (size, ChildOffsets::One(offset))
                } else {
                    node.set_baseline_metrics(None, None);
                    node.object.layers.set_layout_overflow(false);
                    (constraints.constrain(Size::ZERO), ChildOffsets::default())
                }
            }
            RenderKind::Fractional {
                width_factor,
                height_factor,
                alignment,
            } => {
                let child_constraints =
                    fractional_constraints(constraints, width_factor, height_factor);
                if let Some(&child) = children.first() {
                    self.layout_render(child, child_constraints)?;
                    let child = self.render_live(child, "fractional child must remain live");
                    let child_size = child.size;
                    // `RenderFractionallySizedOverflowBox`: the box takes the
                    // constrained child size and `alignChild` places the child.
                    let size = constraints.constrain(child_size);
                    let offset = aligned_child_offset(alignment, size, child_size);
                    let (alphabetic, ideographic) = child.shifted_baseline_metrics(offset.y);
                    self.render_live_mut(id, "fractional render must remain live")
                        .set_baseline_metrics(alphabetic, ideographic);
                    (size, ChildOffsets::One(offset))
                } else {
                    self.render_live_mut(id, "fractional render must remain live")
                        .set_baseline_metrics(None, None);
                    (
                        constraints.constrain(child_constraints.smallest()),
                        ChildOffsets::default(),
                    )
                }
            }
            RenderKind::Baseline {
                baseline,
                baseline_type,
            } => {
                if let Some(&child) = children.first() {
                    self.layout_render(child, constraints.loosen())?;
                    let child = self.render_live(child, "retained render must remain live");
                    let selected = child.selected_baseline(baseline_type);
                    let result = incular_layout::layout_baseline(
                        constraints,
                        incular_layout::BaselineChild {
                            size: child.size,
                            baseline: selected,
                        },
                        baseline,
                    );
                    let offset = result.children[0].offset;
                    // The bottom-edge fallback positions a child without
                    // inventing a baseline. Both real child metrics move
                    // by the same offset, even if one was not used to place it.
                    let alphabetic = child
                        .selected_baseline(incular_text::TextBaseline::Alphabetic)
                        .map(|value| value + offset.y);
                    let ideographic = child
                        .selected_baseline(incular_text::TextBaseline::Ideographic)
                        .map(|value| value + offset.y);
                    self.render_live_mut(id, "baseline render must remain live")
                        .set_baseline_metrics(alphabetic, ideographic);
                    (result.size, ChildOffsets::One(offset))
                } else {
                    self.render_live_mut(id, "baseline render must remain live")
                        .set_baseline_metrics(None, None);
                    (constraints.constrain(Size::ZERO), ChildOffsets::default())
                }
            }
            // A ticker is a frame source, not a render object in Flutter: its
            // child lays out exactly as if the ticker were absent.
            RenderKind::AnimationTicker { .. } => {
                self.layout_baseline_proxy(id, children.first().copied(), constraints)?
            }
            RenderKind::ProxyLayout { mode } => {
                let Some(&child) = children.first() else {
                    self.render_live_mut(id, "childless layout proxy remains live")
                        .set_baseline_metrics(None, None);
                    return Ok((constraints.smallest(), ChildOffsets::default()));
                };
                match mode {
                    ChildLayoutMode::IntrinsicWidth {
                        step_width,
                        step_height,
                    } => {
                        // Derive each stepped extent from its own probe: the
                        // orthogonal axis keeps the incoming upper bound. Then
                        // issue the final constraints to the child itself.
                        let width = if constraints.min_width() == constraints.max_width() {
                            None
                        } else {
                            let natural = self.probe_intrinsic_extent(
                                child,
                                Axis::Horizontal,
                                Constraints::at_most(f32::INFINITY, constraints.max_height()),
                            )?;
                            Some(incular_layout::round_intrinsic_step(natural, step_width))
                        };
                        let height = if step_height.is_some()
                            && constraints.min_height() != constraints.max_height()
                        {
                            let natural = self.probe_intrinsic_extent(
                                child,
                                Axis::Vertical,
                                Constraints::at_most(constraints.max_width(), f32::INFINITY),
                            )?;
                            Some(incular_layout::round_intrinsic_step(natural, step_height))
                        } else {
                            None
                        };
                        self.layout_baseline_proxy(
                            id,
                            Some(child),
                            constraints.tighten(width, height),
                        )?
                    }
                    ChildLayoutMode::IntrinsicHeight => {
                        // `RenderIntrinsicHeight`: the child keeps the incoming
                        // width constraints and is tightened to its intrinsic
                        // height. A tight incoming height is used unchanged.
                        let child_constraints =
                            if constraints.min_height() == constraints.max_height() {
                                constraints
                            } else {
                                let natural = self.probe_intrinsic_extent(
                                    child,
                                    Axis::Vertical,
                                    Constraints::new(
                                        constraints.min_width(),
                                        constraints.max_width(),
                                        0.,
                                        f32::INFINITY,
                                    ),
                                )?;
                                constraints.tighten(None, Some(natural))
                            };
                        self.layout_baseline_proxy(id, Some(child), child_constraints)?
                    }
                    ChildLayoutMode::MaxIntrinsicSize { .. }
                    | ChildLayoutMode::SemanticAnnotation
                    | ChildLayoutMode::SemanticBlocker
                    | ChildLayoutMode::TableCell(_) => {
                        self.layout_baseline_proxy(id, Some(child), constraints)?
                    }
                    ChildLayoutMode::IgnoreBaseline => {
                        self.layout_render(child, constraints)?;
                        let size = self
                            .render_live(child, "baseline-ignored child must remain live")
                            .size;
                        self.render_live_mut(id, "IgnoreBaseline must remain live")
                            .set_baseline_metrics(None, None);
                        (size, ChildOffsets::One(Offset::ZERO))
                    }
                    ChildLayoutMode::QuarterTurns(turns) if turns.rem_euclid(2) == 0 => {
                        self.render_live_mut(id, "rotated box remains live")
                            .set_baseline_metrics(None, None);
                        self.layout_render(child, constraints)?;
                        let size = self
                            .render_live(child, "retained render must remain live")
                            .size;
                        (size, ChildOffsets::One(Offset::ZERO))
                    }
                    ChildLayoutMode::QuarterTurns(_) => {
                        self.render_live_mut(id, "rotated box remains live")
                            .set_baseline_metrics(None, None);
                        // `RenderRotatedBox`: odd turns lay the child out with
                        // flipped constraints and report swapped dimensions. The
                        // child is centered so its rotation pivot is the box center.
                        let flipped = Constraints::new(
                            constraints.min_height(),
                            constraints.max_height(),
                            constraints.min_width(),
                            constraints.max_width(),
                        );
                        self.layout_render(child, flipped)?;
                        let child_size = self
                            .render_live(child, "retained render must remain live")
                            .size;
                        let size =
                            constraints.constrain(Size::new(child_size.height, child_size.width));
                        (
                            size,
                            ChildOffsets::One(aligned_child_offset(
                                Alignment::CENTER,
                                size,
                                child_size,
                            )),
                        )
                    }
                }
            }
            RenderKind::RepaintBoundary
            | RenderKind::ConditionalRepaintBoundary { .. }
            | RenderKind::Gesture
            | RenderKind::SelectionArea
            | RenderKind::SelectionContainer
            | RenderKind::SelectionListener
            | RenderKind::IndexedSemantics
            | RenderKind::SemanticsDebugger { .. } => {
                let preserves_baseline = matches!(
                    kind,
                    RenderKind::Gesture
                        | RenderKind::RepaintBoundary
                        | RenderKind::ConditionalRepaintBoundary { .. },
                );
                if let Some(&child) = children.first() {
                    // Proxies pass their constraints through, as Flutter's
                    // `RenderProxyBox` does.
                    self.layout_render(child, constraints)?;
                    let child = self.render_live(child, "retained render must remain live");
                    let size = constraints.constrain(child.size);
                    if preserves_baseline {
                        let (alphabetic, ideographic) = child.shifted_baseline_metrics(0.0);
                        self.render_live_mut(id, "baseline proxy remains live")
                            .set_baseline_metrics(alphabetic, ideographic);
                    }
                    (size, ChildOffsets::One(Offset::ZERO))
                } else {
                    if preserves_baseline {
                        self.render_live_mut(id, "baseline proxy remains live")
                            .set_baseline_metrics(None, None);
                    }
                    let size = if matches!(kind, RenderKind::Gesture) {
                        self.empty_input_proxy_size(id, constraints)
                    } else {
                        constraints.smallest()
                    };
                    (size, ChildOffsets::default())
                }
            }
            RenderKind::PersistentHeader { .. } => {
                if let Some(&child) = children.first() {
                    self.layout_render(child, constraints.loosen())?;
                    let size = constraints.constrain(
                        self.render_live(child, "retained render must remain live")
                            .size,
                    );
                    (size, ChildOffsets::One(Offset::ZERO))
                } else {
                    (constraints.constrain(Size::ZERO), ChildOffsets::default())
                }
            }
            _ => unreachable!("core layout received a non-core render kind"),
        })
    }
}
