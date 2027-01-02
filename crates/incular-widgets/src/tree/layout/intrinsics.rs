//! Non-mutating intrinsic queries for retained render boxes.

use super::*;

#[derive(Clone, Copy)]
pub(super) enum IntrinsicKind {
    Min,
    Max,
}

pub(super) enum LayoutBuilderMeasure {
    Intrinsic,
    DryLayout,
}

impl LayoutBuilderMeasure {
    pub(super) fn diagnostic(self) -> incular_core::FlutterError {
        use incular_core::{DiagnosticLevel, ErrorDiagnostic, FlutterError};

        let (summary, measurement) = match self {
            Self::Intrinsic => (
                "LayoutBuilder does not support returning intrinsic dimensions.",
                "intrinsic dimensions",
            ),
            Self::DryLayout => (
                "The _RenderLayoutBuilder class does not support dry layout.",
                "dry layout",
            ),
        };
        FlutterError::try_from_parts([
            ErrorDiagnostic::new(summary, DiagnosticLevel::Summary),
            ErrorDiagnostic::new(
                format!(
                    "Calculating the {measurement} would require running the layout callback \
                     speculatively, which might mutate the live render object tree."
                ),
                DiagnosticLevel::Info,
            ),
        ])
        .expect("LayoutBuilder measurements have one leading diagnostic summary")
    }
}

/// Paint and hit-test proxies have no intrinsic extent of their own. Keep
/// this classification shared by the dry API and the layout-time probe.
pub(super) fn forwards_intrinsic_child(kind: &RenderKind) -> bool {
    matches!(
        kind,
        RenderKind::Colored { .. }
            | RenderKind::CustomPaint { child: Some(_), .. }
            | RenderKind::Decorated {
                desired: None,
                has_content: true,
                ..
            }
            | RenderKind::Opacity { .. }
            | RenderKind::BackdropFilter { .. }
            | RenderKind::Blur { .. }
            | RenderKind::ImageFilterChain { .. }
            | RenderKind::ColorFiltered { .. }
            | RenderKind::ShaderMask { .. }
            | RenderKind::AnnotatedRegion { .. }
            | RenderKind::Leader { .. }
            | RenderKind::Follower { .. }
            | RenderKind::Translate { .. }
            | RenderKind::Transform { .. }
            | RenderKind::Scale { .. }
            | RenderKind::Affine { .. }
            | RenderKind::Rotation { .. }
            | RenderKind::FittedBox { .. }
            | RenderKind::SizeObserver { .. }
            | RenderKind::AnimationTicker { .. }
            | RenderKind::ProxyLayout {
                mode: ChildLayoutMode::SemanticAnnotation
                    | ChildLayoutMode::SemanticBlocker
                    | ChildLayoutMode::TableCell(_)
                    | ChildLayoutMode::IgnoreBaseline,
            }
            | RenderKind::ClipRect { .. }
            | RenderKind::ClipRRect { .. }
            | RenderKind::ClipOval { .. }
            | RenderKind::ClipPath { .. }
            | RenderKind::Gesture
            | RenderKind::Flexible { .. }
            | RenderKind::RepaintBoundary
            | RenderKind::ConditionalRepaintBoundary { .. }
    )
}

pub(super) fn stack_nonpositioned_constraints(fit: StackFit, bounds: Constraints) -> Constraints {
    match fit {
        StackFit::Loose => bounds.loosen(),
        StackFit::Expand => Constraints::tight(bounds.biggest()),
        StackFit::Passthrough => bounds,
    }
}

pub(super) fn custom_intrinsic_bounds(axis: Axis, cross: f32) -> Constraints {
    if !cross.is_finite() {
        return Constraints::unbounded();
    }
    match axis {
        Axis::Horizontal => Constraints::new(0., f32::INFINITY, cross, cross),
        Axis::Vertical => Constraints::new(cross, cross, 0., f32::INFINITY),
    }
}

pub(super) fn overflow_bar_intrinsic_extent<E>(
    children: &[RenderObjectId],
    spacing: f32,
    overflow_spacing: f32,
    axis: Axis,
    kind: IntrinsicKind,
    cross: f32,
    mut measure: impl FnMut(RenderObjectId, Axis, IntrinsicKind, f32) -> Result<f32, E>,
) -> Result<f32, E> {
    let gaps = children.len().saturating_sub(1) as f64;
    let mut width = 0.0_f64;
    for &child in children {
        // The vertical threshold uses the minimum possible row width,
        // not the sum of the children's actual laid-out widths.
        let width_kind = if axis.is_horizontal() {
            kind
        } else {
            IntrinsicKind::Min
        };
        width += f64::from(measure(child, Axis::Horizontal, width_kind, f32::INFINITY)?);
    }
    width += f64::from(spacing) * gaps;
    if axis.is_horizontal() {
        return Ok(width as f32);
    }
    let overflow = width > f64::from(cross);
    let mut height = 0.0_f64;
    for &child in children {
        let value = f64::from(measure(child, Axis::Vertical, kind, cross)?);
        height = if overflow {
            height + value
        } else {
            height.max(value)
        };
    }
    if overflow {
        height += f64::from(overflow_spacing) * gaps;
    }
    Ok(height as f32)
}

impl WidgetTree {
    pub(super) fn empty_input_proxy_size(
        &self,
        id: RenderObjectId,
        constraints: Constraints,
    ) -> Size {
        let expands = self
            .element_for_render(id)
            .and_then(|element| self.elements.get(element.0))
            .is_some_and(|element| {
                matches!(
                    element.widget.kind(),
                    WidgetKind::RawInput { child: None, .. },
                )
            });
        if expands {
            constraints.biggest()
        } else {
            constraints.smallest()
        }
    }

    fn measure_unbuilt_retained_box(
        &self,
        id: RenderObjectId,
        constraints: Constraints,
    ) -> Option<Size> {
        let element = self.elements.get(self.element_for_render(id)?.0)?;
        let WidgetKind::LayoutBuilder {
            retained: Some(slot),
            ..
        } = element.widget.kind()
        else {
            return None;
        };
        slot.dry_size(constraints)
    }

    /// Whether this retained builder executes in response to layout bounds.
    /// Reactive build-only wrappers may share the arena representation but
    /// can safely measure their already-materialized child without rebuilding.
    #[doc(hidden)]
    #[must_use]
    pub fn layout_builder_uses_constraints(&self, id: RenderObjectId) -> Option<bool> {
        let element = self.elements.get(self.element_for_render(id)?.0)?;
        if let WidgetKind::LayoutBuilder {
            constraint_dependent,
            ..
        } = element.widget.kind()
        {
            Some(*constraint_dependent)
        } else {
            None
        }
    }

    /// Returns the retained box's minimum intrinsic width at the given height.
    ///
    /// Use positive infinity for an unbounded height. Returns `None` for an
    /// invalid height, a stale render ID, or a render kind without dry
    /// intrinsic support. This does not lay out children, though a
    /// constraints transform may run to obtain the cross-axis bound.
    #[must_use]
    pub fn min_intrinsic_width(&self, id: RenderObjectId, height: f32) -> Option<f32> {
        self.dry_intrinsic_extent(id, Axis::Horizontal, IntrinsicKind::Min, height)
    }

    /// Returns the retained box's maximum intrinsic width at the given height.
    ///
    /// See [Self::min_intrinsic_width] for supported inputs and absence.
    #[must_use]
    pub fn max_intrinsic_width(&self, id: RenderObjectId, height: f32) -> Option<f32> {
        self.dry_intrinsic_extent(id, Axis::Horizontal, IntrinsicKind::Max, height)
    }

    /// Returns the retained box's minimum intrinsic height at the given width.
    ///
    /// Use positive infinity for an unbounded width. Returns `None` for an
    /// invalid width, a stale render ID, or a render kind without dry
    /// intrinsic support. This does not execute layout callbacks.
    #[must_use]
    pub fn min_intrinsic_height(&self, id: RenderObjectId, width: f32) -> Option<f32> {
        self.dry_intrinsic_extent(id, Axis::Vertical, IntrinsicKind::Min, width)
    }

    /// Returns the retained box's maximum intrinsic height at the given width.
    ///
    /// See [Self::min_intrinsic_height] for supported inputs and absence.
    #[must_use]
    pub fn max_intrinsic_height(&self, id: RenderObjectId, width: f32) -> Option<f32> {
        self.dry_intrinsic_extent(id, Axis::Vertical, IntrinsicKind::Max, width)
    }

    /// Like [Self::min_intrinsic_width], with diagnostics for invalid
    /// arguments and unsupported direct viewport or LayoutBuilder measurements.
    pub fn try_min_intrinsic_width(
        &self,
        id: RenderObjectId,
        height: f32,
    ) -> Result<Option<f32>, incular_core::FlutterError> {
        self.checked_intrinsic_extent(id, Axis::Horizontal, IntrinsicKind::Min, height)
    }

    /// Checked form of [Self::max_intrinsic_width].
    pub fn try_max_intrinsic_width(
        &self,
        id: RenderObjectId,
        height: f32,
    ) -> Result<Option<f32>, incular_core::FlutterError> {
        self.checked_intrinsic_extent(id, Axis::Horizontal, IntrinsicKind::Max, height)
    }

    /// Checked form of [Self::min_intrinsic_height].
    pub fn try_min_intrinsic_height(
        &self,
        id: RenderObjectId,
        width: f32,
    ) -> Result<Option<f32>, incular_core::FlutterError> {
        self.checked_intrinsic_extent(id, Axis::Vertical, IntrinsicKind::Min, width)
    }

    /// Checked form of [Self::max_intrinsic_height].
    pub fn try_max_intrinsic_height(
        &self,
        id: RenderObjectId,
        width: f32,
    ) -> Result<Option<f32>, incular_core::FlutterError> {
        self.checked_intrinsic_extent(id, Axis::Vertical, IntrinsicKind::Max, width)
    }

    fn checked_intrinsic_extent(
        &self,
        id: RenderObjectId,
        axis: Axis,
        kind: IntrinsicKind,
        cross: f32,
    ) -> Result<Option<f32>, incular_core::FlutterError> {
        use incular_core::{DiagnosticLevel, ErrorDiagnostic, FlutterError};
        self.note_measured(id);

        if !cross.is_nan() && cross >= 0. {
            match self.render_object_kind(id) {
                Some(RenderKind::LayoutBuilder)
                    if self.layout_builder_uses_constraints(id) == Some(true) =>
                {
                    return Err(LayoutBuilderMeasure::Intrinsic.diagnostic());
                }
                Some(
                    RenderKind::TwoDimensionalScrollView { .. }
                    | RenderKind::TwoDimensionalViewport { .. },
                ) => {
                    return Err(FlutterError::new(
                        "TwoDimensionalViewport does not support returning intrinsic dimensions.",
                    ));
                }
                Some(RenderKind::SliverViewport { config }) => {
                    let (summary, hint) = if config.shrink_wrap {
                        (
                            "RenderShrinkWrappingViewport does not support returning intrinsic dimensions.",
                            "If you are merely trying to shrink-wrap the viewport in the main axis direction, you should be able to achieve that effect by just giving the viewport loose constraints, without needing to measure its intrinsic dimensions.",
                        )
                    } else {
                        (
                            "RenderViewport does not support returning intrinsic dimensions.",
                            "If you are merely trying to shrink-wrap the viewport in the main axis direction, consider a RenderShrinkWrappingViewport render object (ShrinkWrappingViewport widget), which achieves that effect without implementing the intrinsic dimension API.",
                        )
                    };
                    return Err(FlutterError::try_from_parts([
                        ErrorDiagnostic::new(summary, DiagnosticLevel::Summary),
                        ErrorDiagnostic::new(
                            "Calculating the intrinsic dimensions would require instantiating every child of the viewport, which defeats the point of viewports being lazy.",
                            DiagnosticLevel::Info,
                        ),
                        ErrorDiagnostic::new(hint, DiagnosticLevel::Hint),
                    ])
                    .expect("viewport intrinsic error has one leading summary"));
                }
                _ => {}
            }
            return Ok(self.dry_intrinsic_extent(id, axis, kind, cross));
        }
        let (name, argument) = match (axis, kind) {
            (Axis::Horizontal, IntrinsicKind::Min) => ("getMinIntrinsicWidth", "height"),
            (Axis::Horizontal, IntrinsicKind::Max) => ("getMaxIntrinsicWidth", "height"),
            (Axis::Vertical, IntrinsicKind::Min) => ("getMinIntrinsicHeight", "width"),
            (Axis::Vertical, IntrinsicKind::Max) => ("getMaxIntrinsicHeight", "width"),
        };
        let (cause, rejected) = if cross.is_nan() {
            ("NaN", "NaN")
        } else {
            ("negative", "negative or null")
        };
        Err(FlutterError::try_from_parts([
            ErrorDiagnostic::new(
                format!("The {argument} argument to {name} was {cause}."),
                DiagnosticLevel::Summary,
            ),
            ErrorDiagnostic::new(
                format!("The argument to {name} must not be {rejected}."),
                DiagnosticLevel::Info,
            ),
            ErrorDiagnostic::new(
                format!(
                    "If you perform computations on another {argument} before passing it to {name}, consider using math.max() or double.clamp() to force the value into the valid range."
                ),
                DiagnosticLevel::Hint,
            ),
        ])
        .expect("intrinsic diagnostics have one leading summary"))
    }

    pub(super) fn dry_intrinsic_extent(
        &self,
        id: RenderObjectId,
        axis: Axis,
        kind: IntrinsicKind,
        cross: f32,
    ) -> Option<f32> {
        self.note_measured(id);
        if cross.is_nan() || cross < 0. {
            return None;
        }
        // A newly registered font can change any descendant measurement.
        // Bypass old entries until the font refresh invalidates the tree.
        if self.has_pending_application_fonts() {
            return self.compute_dry_intrinsic_extent(id, axis, kind, cross);
        }
        let extent = if cross == 0. { 0 } else { cross.to_bits() };
        let key = (axis, matches!(kind, IntrinsicKind::Max), extent);
        if let Some(value) = self
            .render_measurements
            .borrow()
            .get(&id)
            .and_then(|items| items.intrinsics.get(&key))
            .copied()
        {
            return Some(value);
        }
        let value = self.compute_dry_intrinsic_extent(id, axis, kind, cross)?;
        self.render_measurements
            .borrow_mut()
            .entry(id)
            .or_default()
            .intrinsics
            .insert(key, value);
        Some(value)
    }

    /// Tests already-mounted Stack parent data without running any builder
    /// or measuring an overlay layer. Follow only the wrappers wet layout
    /// also treats as transparent to Stack positioning.
    pub(super) fn participates_in_stack_intrinsics(&self, child: RenderObjectId) -> bool {
        self.dry_stack_position(child).is_none()
    }

    pub(super) fn dry_stack_position(
        &self,
        mut child: RenderObjectId,
    ) -> Option<incular_layout::Positioned> {
        while self.forwards_container_parent_data(child) {
            let Some(node) = self.renders.get(child.0) else {
                break;
            };
            let [next] = node.children[..] else {
                break;
            };
            child = next;
        }
        self.stack_positioning_on(child)
            .filter(|position| position.is_positioned())
    }

    fn compute_dry_intrinsic_extent(
        &self,
        id: RenderObjectId,
        axis: Axis,
        kind: IntrinsicKind,
        cross: f32,
    ) -> Option<f32> {
        self.note_measured(id);
        let node = self.renders.get(id.0)?;
        let query_child = |axis, kind, cross| match node.proxied_child() {
            Some(child) => {
                with_recursive_tree_stack(|| self.dry_intrinsic_extent(child, axis, kind, cross))
            }
            None => Some(0.),
        };
        let child_extent = |cross| query_child(axis, kind, cross);
        match node.object.kind() {
            RenderKind::Box { desired, .. } | RenderKind::Shape { desired, .. } => {
                Some(axis.main_extent(*desired))
            }
            RenderKind::SizedOverflow { size, .. } => Some(axis.main_extent(*size)),
            // Overflow limits apply when laying out the child, not when
            // asking it for a natural extent.
            RenderKind::Overflow { .. } => child_extent(cross),
            RenderKind::Fractional {
                width_factor,
                height_factor,
                ..
            } => {
                let (main_factor, cross_factor) = match axis {
                    Axis::Horizontal => (width_factor, height_factor),
                    Axis::Vertical => (height_factor, width_factor),
                };
                let main_factor = main_factor.unwrap_or(1.);
                if main_factor == 0. {
                    return None;
                }
                let extent = child_extent(cross * cross_factor.unwrap_or(1.))? / main_factor;
                extent.is_finite().then_some(extent)
            }
            RenderKind::Decorated {
                desired: None,
                has_content: false,
                ..
            } => Some(0.),
            RenderKind::CustomLayout {
                delegate: crate::custom_layout::CustomLayoutDelegate::RenderBox(cell),
            } => self.render_box_intrinsic(cell, &node.children, axis, kind, cross),
            RenderKind::CustomLayout {
                delegate:
                    crate::custom_layout::CustomLayoutDelegate::Single(_)
                    | crate::custom_layout::CustomLayoutDelegate::Multi(_)
                    | crate::custom_layout::CustomLayoutDelegate::Flow(_),
            } => self
                .dry_layout_size(id, custom_intrinsic_bounds(axis, cross))
                .map(|size| axis.main_extent(size)),
            RenderKind::Stack { .. } | RenderKind::IndexedStack { .. } => {
                let mut extent = 0.0_f32;
                for &child in &node.children {
                    if self.participates_in_stack_intrinsics(child) {
                        let natural = with_recursive_tree_stack(|| {
                            self.dry_intrinsic_extent(child, axis, kind, cross)
                        })?;
                        extent = extent.max(natural);
                    }
                }
                Some(extent)
            }
            // An all-null Positioned is an ordinary Stack child.
            RenderKind::Positioned { .. } => child_extent(cross),
            RenderKind::Visibility {
                visible,
                maintain_size,
                ..
            } => {
                if *visible || *maintain_size {
                    child_extent(cross)
                } else {
                    Some(0.0)
                }
            }
            RenderKind::Flex {
                flex,
                text_baseline,
                ..
            } => self.dry_flex_intrinsic_extent(
                &node.children,
                flex,
                *text_baseline,
                axis,
                kind,
                cross,
            ),
            RenderKind::ListBody { direction } => {
                // Flutter applies the same aggregation to width and height:
                // a horizontal ListBody sums, while a vertical one takes
                // the maximum. Forward the other-axis argument unchanged.
                let mut result = 0.0_f64;
                for &child in &node.children {
                    let extent = f64::from(with_recursive_tree_stack(|| {
                        self.dry_intrinsic_extent(child, axis, kind, cross)
                    })?);
                    if direction.axis().is_horizontal() {
                        result += extent;
                    } else {
                        result = result.max(extent);
                    }
                }
                Some(result as f32)
            }
            RenderKind::Table {
                columns,
                column_spacing,
                row_spacing,
                column_widths,
                default_column_width,
                default_vertical_alignment,
                text_direction,
                row_decoration_slots,
                sparse_grid,
                ..
            } => {
                let config = incular_layout::Table {
                    columns: *columns,
                    column_spacing: *column_spacing,
                    row_spacing: *row_spacing,
                    column_widths: column_widths.clone(),
                    default_column_width: default_column_width.clone(),
                    default_vertical_alignment: *default_vertical_alignment,
                    text_direction: *text_direction,
                };
                let count = row_decoration_slots.as_ref().map_or(0, |slots| slots.len());
                let cells = &node.children[count..];
                let grid = crate::layout::table::TableSlots::new(
                    *columns,
                    cells.len(),
                    sparse_grid.as_deref(),
                );
                self.dry_table_intrinsic_extent(cells, &config, grid, axis, kind, cross)
            }
            RenderKind::Text { .. } => match axis {
                Axis::Horizontal => self.dry_paragraph_intrinsic_width(node, kind),
                Axis::Vertical => self
                    .dry_paragraph_metrics(id, Constraints::at_most(cross, f32::INFINITY))
                    .map(|(size, _)| size.height),
            },
            RenderKind::CustomPaint {
                desired,
                child: None,
                ..
            } => {
                // Fill-to-constraints is an unbounded preferred size, not
                // an intrinsic width or height.
                Some(desired.map_or(0., |size| {
                    let extent = axis.main_extent(size);
                    if extent.is_finite() { extent } else { 0. }
                }))
            }
            RenderKind::Align {
                width_factor,
                height_factor,
                ..
            } => {
                let factor = if axis.is_horizontal() {
                    width_factor
                } else {
                    height_factor
                };
                // The other axis is unchanged; only the child's reported
                // intrinsic result is scaled.
                Some(child_extent(cross)? * factor.unwrap_or(1.))
            }
            // LimitedBox applies its fallback only to layout constraints.
            // Intrinsic queries are forwarded to the child unchanged.
            RenderKind::Limited { .. } => child_extent(cross),
            RenderKind::Padding { padding } => {
                let (main_insets, cross_insets) = if axis.is_horizontal() {
                    (padding.horizontal(), padding.vertical())
                } else {
                    (padding.vertical(), padding.horizontal())
                };
                Some(child_extent((cross - cross_insets).max(0.))? + main_insets)
            }
            RenderKind::Constrained { constraints, .. } => {
                let (min, max) = if axis.is_horizontal() {
                    (constraints.min_width(), constraints.max_width())
                } else {
                    (constraints.min_height(), constraints.max_height())
                };
                if min == max && max.is_finite() {
                    return Some(min);
                }
                let natural = child_extent(cross)?;
                Some(if min.is_finite() {
                    natural.clamp(min, max)
                } else {
                    natural
                })
            }
            RenderKind::Unconstrained {
                constrained_axis,
                transform,
                ..
            } => {
                let probe = transformed_unconstrained_intrinsic_probe(
                    axis,
                    cross,
                    *constrained_axis,
                    transform.as_ref(),
                )
                .ok()?;
                child_extent(match axis {
                    Axis::Horizontal => probe.max_height(),
                    Axis::Vertical => probe.max_width(),
                })
            }
            RenderKind::Wrap { wrap, .. } if wrap.direction == axis => {
                let mut extent = 0.0f32;
                for &child in &node.children {
                    let value = with_recursive_tree_stack(|| {
                        self.dry_intrinsic_extent(child, axis, kind, f32::INFINITY)
                    })?;
                    extent = match kind {
                        IntrinsicKind::Min => extent.max(value),
                        IntrinsicKind::Max => extent + value,
                    };
                }
                Some(extent)
            }
            RenderKind::OverflowBar {
                spacing,
                overflow_spacing,
                ..
            } => overflow_bar_intrinsic_extent(
                &node.children,
                *spacing,
                *overflow_spacing,
                axis,
                kind,
                cross,
                |child, axis, kind, cross| {
                    with_recursive_tree_stack(|| {
                        self.dry_intrinsic_extent(child, axis, kind, cross)
                    })
                    .ok_or(())
                },
            )
            .ok(),
            RenderKind::Wrap { wrap, .. } => {
                let constraints = match wrap.direction {
                    Axis::Horizontal => Constraints::at_most(cross, f32::INFINITY),
                    Axis::Vertical => Constraints::at_most(f32::INFINITY, cross),
                };
                self.dry_wrap_size(&node.children, wrap, constraints)
                    .map(|size| axis.main_extent(size))
            }
            RenderKind::AspectRatio { ratio } => incular_layout::AspectRatio::new(*ratio)
                .intrinsic_extent(axis, cross)
                .or_else(|| child_extent(cross)),
            RenderKind::ProxyLayout {
                mode: ChildLayoutMode::QuarterTurns(turns),
            } => {
                let child_axis = match (turns.rem_euclid(2), axis) {
                    (0, axis) => axis,
                    (_, Axis::Horizontal) => Axis::Vertical,
                    (_, Axis::Vertical) => Axis::Horizontal,
                };
                query_child(child_axis, kind, cross)
            }
            RenderKind::ProxyLayout {
                mode: ChildLayoutMode::MaxIntrinsicSize { maximum, minimum },
            } => match kind {
                IntrinsicKind::Min => minimum
                    .map(|size| axis.main_extent(size))
                    .or_else(|| child_extent(cross).map(|min| min.min(axis.main_extent(*maximum)))),
                IntrinsicKind::Max => Some(axis.main_extent(*maximum)),
            },
            RenderKind::ProxyLayout {
                mode:
                    ChildLayoutMode::IntrinsicWidth {
                        step_width,
                        step_height,
                    },
            } => {
                use incular_layout::round_intrinsic_step;
                if axis.is_horizontal() {
                    let width = query_child(axis, IntrinsicKind::Max, cross)?;
                    return Some(round_intrinsic_step(width, *step_width));
                }

                let width = if cross.is_finite() {
                    cross
                } else {
                    let width = query_child(Axis::Horizontal, IntrinsicKind::Max, cross)?;
                    round_intrinsic_step(width, *step_width)
                };
                if !width.is_finite() {
                    return None;
                }
                child_extent(width).map(|height| round_intrinsic_step(height, *step_height))
            }
            RenderKind::ProxyLayout {
                mode: ChildLayoutMode::IntrinsicHeight,
            } => {
                if !axis.is_horizontal() {
                    return query_child(axis, IntrinsicKind::Max, cross);
                }

                let height = if cross.is_finite() {
                    cross
                } else {
                    query_child(Axis::Vertical, IntrinsicKind::Max, cross)?
                };
                if !height.is_finite() {
                    return None;
                }
                child_extent(height)
            }
            RenderKind::LayoutBuilder
                if self.layout_builder_uses_constraints(id) == Some(false) =>
            {
                if node.children.is_empty() {
                    return self
                        .measure_unbuilt_retained_box(id, custom_intrinsic_bounds(axis, cross))
                        .map(|size| axis.main_extent(size));
                }
                child_extent(cross)
            }
            RenderKind::InlineScale { scale } => {
                if *scale == 0. {
                    Some(0.)
                } else {
                    child_extent(cross / scale).map(|extent| extent * scale)
                }
            }
            kind if forwards_intrinsic_child(kind) => child_extent(cross),
            _ => None,
        }
    }

    /// Checked dry layout. Reports a constraint-dependent LayoutBuilder as
    /// unsupported and identifies an unbounded axis on a two-dimensional
    /// viewport instead of guessing a size.
    pub fn try_dry_layout_size(
        &self,
        id: RenderObjectId,
        constraints: Constraints,
    ) -> Result<Option<Size>, incular_core::FlutterError> {
        if self.layout_builder_uses_constraints(id) == Some(true) {
            return Err(LayoutBuilderMeasure::DryLayout.diagnostic());
        }
        if matches!(
            self.render_object_kind(id),
            Some(
                RenderKind::TwoDimensionalScrollView { .. }
                    | RenderKind::TwoDimensionalViewport { .. }
            )
        ) {
            return bounded_grid_size(constraints).map(Some).ok_or_else(|| {
                incular_core::FlutterError::new(grid_unbounded_message(constraints))
            });
        }
        Ok(self.dry_layout_size(id, constraints))
    }

    pub(super) fn dry_intrinsic_proxy_child_constraints(
        &self,
        child: Option<RenderObjectId>,
        mode: &ChildLayoutMode,
        constraints: Constraints,
    ) -> Option<Constraints> {
        use incular_layout::round_intrinsic_step;

        let Some(child) = child else {
            return Some(constraints);
        };
        match *mode {
            ChildLayoutMode::IntrinsicWidth {
                step_width,
                step_height,
            } => {
                let width = if constraints.min_width() == constraints.max_width() {
                    None
                } else {
                    let extent = self.max_intrinsic_width(child, constraints.max_height())?;
                    Some(round_intrinsic_step(extent, step_width))
                };
                let height = if let Some(step) = step_height {
                    let extent = self.max_intrinsic_height(child, constraints.max_width())?;
                    Some(round_intrinsic_step(extent, Some(step)))
                } else {
                    None
                };
                Some(constraints.tighten(width, height))
            }
            ChildLayoutMode::IntrinsicHeight => {
                if constraints.min_height() == constraints.max_height() {
                    return Some(constraints);
                }
                let height = self.max_intrinsic_height(child, constraints.max_width())?;
                Some(constraints.tighten(None, Some(height)))
            }
            ChildLayoutMode::MaxIntrinsicSize { .. } => Some(constraints),
            _ => None,
        }
    }

    /// Computes a built-in box's dry size without laying out the mounted
    /// tree, changing existing geometry, or invoking a painter. Unsupported
    /// render kinds and stale IDs return no result rather than a wet estimate.
    #[must_use]
    pub fn dry_layout_size(&self, id: RenderObjectId, constraints: Constraints) -> Option<Size> {
        self.note_measured(id);
        let node = self.renders.get(id.0)?;
        let child = |constraints: Constraints| match node.proxied_child() {
            Some(id) => with_recursive_tree_stack(|| self.dry_layout_size(id, constraints)),
            None => Some(constraints.smallest()),
        };
        match node.object.kind() {
            RenderKind::TwoDimensionalScrollView { .. }
            | RenderKind::TwoDimensionalViewport { .. } => bounded_grid_size(constraints),
            RenderKind::Box { desired, .. } | RenderKind::Shape { desired, .. } => {
                Some(constraints.constrain(*desired))
            }
            RenderKind::CustomPaint {
                desired: Some(desired),
                child: None,
                ..
            } => Some(constraints.constrain(*desired)),
            RenderKind::Constrained {
                constraints: additional,
                fill_axes,
            } => child(fitted_additional_constraints(
                constraints,
                *additional,
                *fill_axes,
            )),
            RenderKind::Decorated {
                desired: None,
                has_content: false,
                ..
            } => Some(constraints.smallest()),
            RenderKind::Limited {
                max_width,
                max_height,
            } => child(limited_child_constraints(
                constraints,
                *max_width,
                *max_height,
            ))
            .map(|size| constraints.constrain(size)),
            RenderKind::Unconstrained {
                constrained_axis,
                transform,
                ..
            } => {
                if node.children.is_empty() {
                    return Some(constraints.smallest());
                }
                let bounds = self
                    .memoized_unconstrained_bounds(
                        id,
                        constraints,
                        *constrained_axis,
                        transform.as_ref(),
                        ConstraintMeasurement::Dry,
                    )
                    .ok()?;
                child(bounds).map(|size| constraints.constrain(size))
            }
            RenderKind::ListBody { direction } => {
                let axis = direction.axis();
                let (cross, inner) = list_body_dry_constraints(axis, constraints)?;
                let mut main = 0.;
                for &child in &node.children {
                    main += axis.main_extent(with_recursive_tree_stack(|| {
                        self.dry_layout_size(child, inner)
                    })?);
                }
                main.is_finite()
                    .then(|| constraints.constrain(axis.size(main, cross)))
            }
            RenderKind::Overflow { fit, .. } => match fit {
                OverflowBoxFit::Max => (constraints.is_width_bounded()
                    && constraints.is_height_bounded())
                .then(|| constraints.biggest()),
                // Flutter intentionally dry-measures the child with the
                // original bounds, not the inner bounds used by real layout.
                OverflowBoxFit::DeferToChild => child(constraints),
            },
            RenderKind::SizedOverflow { size, .. } => Some(constraints.constrain(*size)),
            RenderKind::Fractional {
                width_factor,
                height_factor,
                ..
            } => child(fractional_constraints(
                constraints,
                *width_factor,
                *height_factor,
            ))
            .map(|size| constraints.constrain(size)),
            RenderKind::Flex {
                flex,
                text_baseline,
                ..
            } => self
                .dry_flex_metrics(&node.children, flex, *text_baseline, constraints, None)
                .map(|(size, _)| size),
            RenderKind::AspectRatio { ratio } => incular_layout::aspect_ratio_size(
                constraints,
                incular_layout::AspectRatio::new(*ratio),
            ),
            RenderKind::FittedBox { fit, .. } => {
                if node.children.is_empty() {
                    return Some(constraints.smallest());
                }
                let natural = child(Constraints::unbounded())?;
                Some(fitted_box_layout_size(*fit, constraints, natural))
            }
            RenderKind::Wrap { wrap, .. } => self.dry_wrap_size(&node.children, wrap, constraints),
            RenderKind::OverflowBar {
                spacing,
                overflow_spacing,
                alignment,
                ..
            } => {
                if node.children.is_empty() {
                    return Some(constraints.smallest());
                }
                let bounds = constraints.loosen();
                let mut width = 0.0_f64;
                let mut column_height = 0.0_f64;
                let mut row_height = 0.0_f32;
                for &child in &node.children {
                    let size = with_recursive_tree_stack(|| self.dry_layout_size(child, bounds))?;
                    width += f64::from(size.width);
                    column_height += f64::from(size.height) + f64::from(*overflow_spacing);
                    row_height = row_height.max(size.height);
                }
                width += f64::from(*spacing) * node.children.len().saturating_sub(1) as f64;
                let max_width = constraints.max_width();
                let desired = if width > f64::from(max_width) {
                    Size::maybe_new(
                        max_width,
                        (column_height - f64::from(*overflow_spacing)) as f32,
                    )?
                } else {
                    let row_width = if alignment.is_some() {
                        max_width
                    } else {
                        width as f32
                    };
                    Size::maybe_new(row_width, row_height)?
                };
                Some(constraints.constrain(desired))
            }
            RenderKind::Stack { stack } => self.dry_stack_size(&node.children, *stack, constraints),
            RenderKind::IndexedStack {
                alignment,
                fit,
                clip_behavior,
                ..
            } => self.dry_stack_size(
                &node.children,
                incular_layout::Stack {
                    alignment: *alignment,
                    fit: *fit,
                    clip_behavior: *clip_behavior,
                },
                constraints,
            ),
            // An all-unset Positioned participates like an ordinary child.
            RenderKind::Positioned { .. } => child(constraints),
            RenderKind::Gesture if node.children.is_empty() => {
                Some(self.empty_input_proxy_size(id, constraints))
            }
            RenderKind::Visibility {
                visible,
                maintain_size,
                ..
            } => {
                if *visible || *maintain_size {
                    child(constraints).map(|size| constraints.constrain(size))
                } else {
                    Some(constraints.smallest())
                }
            }
            RenderKind::Text { .. } => self
                .dry_paragraph_metrics(id, constraints)
                .map(|(size, _)| size),
            RenderKind::TextField(field) => self.dry_editable_layout_size(node, field, constraints),
            RenderKind::Align { .. }
            | RenderKind::Padding { .. }
            | RenderKind::Baseline { .. }
            | RenderKind::CustomLayout {
                delegate: crate::custom_layout::CustomLayoutDelegate::Single(_),
            } => self
                .dry_size_and_baseline(id, constraints, false)
                .map(|(size, _)| size),
            RenderKind::CustomLayout {
                delegate: crate::custom_layout::CustomLayoutDelegate::Multi(delegate),
            } => delegate
                .get()
                .get_dry_size(constraints)
                .map(|size| constraints.constrain(size)),
            RenderKind::CustomLayout {
                delegate: crate::custom_layout::CustomLayoutDelegate::Flow(delegate),
            } => delegate
                .get()
                .get_dry_size(constraints)
                .map(|size| constraints.constrain(size)),
            RenderKind::CustomLayout {
                delegate: crate::custom_layout::CustomLayoutDelegate::RenderBox(cell),
            } => self.render_box_dry_layout(cell, &node.children, constraints),
            RenderKind::ProxyLayout {
                mode:
                    mode @ (ChildLayoutMode::IntrinsicWidth { .. }
                    | ChildLayoutMode::IntrinsicHeight
                    | ChildLayoutMode::MaxIntrinsicSize { .. }),
            } => child(self.dry_intrinsic_proxy_child_constraints(
                node.children.first().copied(),
                mode,
                constraints,
            )?),
            RenderKind::ProxyLayout {
                mode: ChildLayoutMode::QuarterTurns(turns),
            } => {
                if turns.rem_euclid(2) == 0 {
                    return child(constraints);
                }
                let flipped = Constraints::new(
                    constraints.min_height(),
                    constraints.max_height(),
                    constraints.min_width(),
                    constraints.max_width(),
                );
                let size = child(flipped)?;
                Some(constraints.constrain(Size::new(size.height, size.width)))
            }
            RenderKind::LayoutBuilder
                if self.layout_builder_uses_constraints(id) == Some(false) =>
            {
                if node.children.is_empty() {
                    return self.measure_unbuilt_retained_box(id, constraints);
                }
                child(constraints)
            }

            RenderKind::InlineScale { scale } => {
                child(inline_scaler_child_bounds(constraints, *scale))
                    .map(|size| scaled_inline_size(size, constraints, *scale))
            }
            kind if forwards_intrinsic_child(kind) => child(constraints),
            _ => None,
        }
    }

    fn dry_stack_size(
        &self,
        children: &[RenderObjectId],
        stack: incular_layout::Stack,
        constraints: Constraints,
    ) -> Option<Size> {
        let bounded = constraints.is_width_bounded() && constraints.is_height_bounded();
        let bounds = stack_nonpositioned_constraints(stack.fit, constraints);
        let mut intrinsic = Size::ZERO;
        let mut has_non_positioned = false;
        for &child in children {
            if !self.participates_in_stack_intrinsics(child) {
                continue;
            }
            if !bounded && stack.fit == StackFit::Expand {
                return None;
            }
            has_non_positioned = true;
            let size = with_recursive_tree_stack(|| self.dry_layout_size(child, bounds))?;
            intrinsic.width = intrinsic.width.max(size.width);
            intrinsic.height = intrinsic.height.max(size.height);
        }
        if !bounded && !has_non_positioned && !children.is_empty() {
            return None;
        }
        Some(incular_layout::stack_size(
            constraints,
            &stack,
            intrinsic,
            has_non_positioned,
            children.len(),
        ))
    }

    pub(super) fn measure_table_cell_widths(&self, child: RenderObjectId) -> Option<[f32; 2]> {
        self.note_measured(child);
        let retained = !self.has_pending_application_fonts();
        if retained
            && let Some(widths) = self
                .render_measurements
                .borrow()
                .get(&child)
                .and_then(|memo| memo.cell_widths)
        {
            return Some(widths);
        }
        let widths = with_recursive_tree_stack(|| {
            Some([
                self.min_intrinsic_width(child, f32::INFINITY)?,
                self.max_intrinsic_width(child, f32::INFINITY)?,
            ])
        })?;
        if retained && let Some(memo) = self.render_measurements.borrow_mut().get_mut(&child) {
            memo.cell_widths = Some(widths);
        }
        Some(widths)
    }

    fn dry_table_intrinsic_extent(
        &self,
        children: &[RenderObjectId],
        table: &incular_layout::Table,
        grid: crate::layout::table::TableSlots<'_>,
        axis: Axis,
        kind: IntrinsicKind,
        cross: f32,
    ) -> Option<f32> {
        if grid.row_count() == 0 {
            return Some(0.);
        }
        let columns = table.columns.max(1);
        let mut intrinsic = vec![[0.0_f32; 2]; columns];
        for (index, &child) in children.iter().enumerate() {
            let column = grid.column(index);
            if table.column_width(column).requires_intrinsic_measurement() {
                let [min, max] = self.measure_table_cell_widths(child)?;
                intrinsic[column][0] = intrinsic[column][0].max(min);
                intrinsic[column][1] = intrinsic[column][1].max(max);
            }
        }
        if axis.is_horizontal() {
            let index = usize::from(matches!(kind, IntrinsicKind::Max));
            let width = intrinsic
                .into_iter()
                .enumerate()
                .map(|(column, natural)| {
                    incular_layout::table_policy_intrinsic_widths(
                        &table.column_width(column),
                        natural,
                        f32::INFINITY,
                    )[index]
                })
                .sum::<f32>();
            return Some(width + table.column_spacing.max(0.) * (columns - 1) as f32);
        }
        let constraints = Constraints::new(
            if cross.is_finite() { cross } else { 0. },
            cross,
            0.,
            f32::INFINITY,
        );
        let widths =
            incular_layout::table_column_widths_from_intrinsics(constraints, &intrinsic, table);
        let mut height = 0.;
        for row in grid.rows() {
            let mut row_height = 0.0_f32;
            for index in row {
                let child = children[index];
                let column = grid.column(index);
                let child_height =
                    with_recursive_tree_stack(|| self.max_intrinsic_height(child, widths[column]))?;
                row_height = row_height.max(child_height);
            }
            height += row_height;
        }
        Some(height + table.row_spacing.max(0.) * (grid.row_count() - 1) as f32)
    }

    fn dry_paragraph_intrinsic_width(&self, node: &RenderNode, kind: IntrinsicKind) -> Option<f32> {
        let RenderKind::Text {
            text,
            style,
            text_direction,
            spans,
            inline,
            max_lines,
            overflow,
            ..
        } = node.object.kind()
        else {
            return None;
        };
        let placeholders =
            self.measured_dry_placeholders(node, inline.as_deref(), |child, _| {
                // Flutter ignores the paragraph's supplied height when querying
                // an inline child's intrinsic width. Its vertical size is unused.
                let width =
                    self.dry_intrinsic_extent(child, Axis::Horizontal, kind, f32::INFINITY)?;
                Some((Size::new(width, 0.), None))
            })?;
        let mut engine = self.text_engine.borrow_mut();
        if engine.has_pending_application_fonts() {
            self.dry_shape_refreshed_fonts.set(true);
        }
        let widths = engine.intrinsic_widths_rich(
            text,
            style,
            *text_direction,
            spans.as_deref().unwrap_or_default(),
            &placeholders,
        );
        let cannot_break =
            *max_lines == Some(1) || (max_lines.is_none() && *overflow == TextOverflow::Ellipsis);
        Some(match kind {
            IntrinsicKind::Min if !cannot_break => widths.min,
            _ => widths.max,
        })
    }

    fn measured_dry_placeholders(
        &self,
        node: &RenderNode,
        inline: Option<&InlinePlaceholders>,
        probe: impl Fn(RenderObjectId, &incular_text::TextPlaceholder) -> Option<(Size, Option<f32>)>,
    ) -> Option<Vec<incular_text::TextPlaceholder>> {
        let Some(inline) = inline else {
            return Some(Vec::new());
        };
        let mut placeholders = inline.placeholders.to_vec();
        for (&child, &slot) in node.children.iter().zip(inline.slots.iter()) {
            let placeholder = placeholders.get_mut(slot)?;
            let (size, baseline) = with_recursive_tree_stack(|| probe(child, placeholder))?;
            placeholder.size = size;
            placeholder.baseline = baseline;
        }
        Some(placeholders)
    }

    pub(super) fn dry_paragraph_metrics(
        &self,
        id: RenderObjectId,
        constraints: Constraints,
    ) -> Option<(Size, Option<f32>)> {
        let node = self.renders.get(id.0)?;
        let RenderKind::Text { inline, .. } = node.object.kind() else {
            return None;
        };
        let children = Constraints::at_most(constraints.max_width(), f32::INFINITY);
        let placeholders =
            self.measured_dry_placeholders(node, inline.as_deref(), |child, box_| {
                let baseline = box_.alignment == incular_text::WidgetSpanAlignment::Baseline;
                self.dry_size_and_baseline(child, children, baseline)
            })?;
        // Measure all children before taking the text engine borrow. They can
        // contain another paragraph with the same engine.
        let mut engine = self.text_engine.borrow_mut();
        if engine.has_pending_application_fonts() {
            // Shaping syncs the collection. The next frame must still
            // invalidate previously measured text geometry.
            self.dry_shape_refreshed_fonts.set(true);
        }
        let (layout, paragraph_width) = super::behavior::shape_render_paragraph(
            &mut engine,
            node.object.kind(),
            &placeholders,
            constraints,
        )?;
        Some((
            constraints.constrain(Size::new(paragraph_width, layout.metrics.size.height)),
            Some(layout.metrics.baseline),
        ))
    }

    fn dry_editable_layout_size(
        &self,
        node: &RenderNode,
        field: &TextFieldRender,
        constraints: Constraints,
    ) -> Option<Size> {
        let width_plan = EditableWidthPlan::new(field, constraints);
        let rich = field
            .literal_spans
            .as_ref()
            .filter(|spans| !field.obscure_text && spans.is_current(&field.controller));
        let inline = rich.and(field.inline.as_ref());
        let child_bounds = Constraints::at_most(constraints.max_width(), f32::INFINITY);
        let placeholders = self.measured_dry_placeholders(node, inline, |child, box_| {
            let needs_baseline = box_.alignment == incular_text::WidgetSpanAlignment::Baseline;
            self.dry_size_and_baseline(child, child_bounds, needs_baseline)
        })?;
        let runs = rich.map(|spans| spans.hits.root.flatten(&field.style));
        let mut engine = self.text_engine.borrow_mut();
        if engine.has_pending_application_fonts() {
            self.dry_shape_refreshed_fonts.set(true);
        }
        let mut shape = |box_width: f32| {
            let options =
                editable_paragraph_options(&mut engine, field, width_plan.text_width(box_width));
            if field.paragraph_layout
                && field.multiline
                && field.max_lines.is_none()
                && runs.is_none()
                && !field.obscure_text
                && field.controller.text_len() > 0
                && field.controller.preedit().is_none()
            {
                return engine
                    .layout_editor(&field.controller, &field.style, options)
                    .metrics;
            }
            with_text_field_display(
                &field.controller,
                &field.placeholder,
                field.obscure_text.then_some(field.obscuring_character),
                |display| {
                    if let Some(runs) = runs.as_deref()
                        && rich.is_some_and(|spans| spans.plain == display)
                    {
                        engine
                            .layout_rich_with_options(display, runs, &placeholders, options)
                            .metrics
                    } else if field.paragraph_layout && field.multiline && field.max_lines.is_none()
                    {
                        engine
                            .layout_paragraphs(display, &field.style, options)
                            .metrics
                    } else {
                        engine
                            .layout_with_options(display, &field.style, options)
                            .metrics
                    }
                },
            )
        };
        let mut metrics = shape(width_plan.probe);
        let width = width_plan.finish_width(metrics, constraints);
        if width_plan.shrink && width != width_plan.probe {
            metrics = shape(width);
        }
        Some(editable_size_for_metrics(
            field,
            constraints,
            width,
            metrics,
        ))
    }

    fn dry_wrap_size(
        &self,
        children: &[RenderObjectId],
        wrap: &incular_layout::Wrap,
        constraints: Constraints,
    ) -> Option<Size> {
        let bounds = wrap_child_constraints(wrap.direction, constraints);
        strict_wrap_size(
            wrap,
            constraints,
            children
                .iter()
                .map(|&child| with_recursive_tree_stack(|| self.dry_layout_size(child, bounds))),
        )
    }
}

pub(super) fn wrap_child_constraints(axis: Axis, constraints: Constraints) -> Constraints {
    match axis {
        Axis::Horizontal => Constraints::at_most(constraints.max_width(), f32::INFINITY),
        Axis::Vertical => Constraints::at_most(f32::INFINITY, constraints.max_height()),
    }
}

pub(super) fn strict_wrap_size(
    wrap: &incular_layout::Wrap,
    constraints: Constraints,
    sizes: impl IntoIterator<Item = Option<Size>>,
) -> Option<Size> {
    let axis = wrap.direction;
    let limit = f64::from(match axis {
        Axis::Horizontal => constraints.max_width(),
        Axis::Vertical => constraints.max_height(),
    });
    let spacing = f64::from(wrap.spacing);
    let run_spacing = f64::from(wrap.run_spacing);
    let (mut main, mut cross) = (0.0f64, 0.0f64);
    let (mut run_main, mut run_cross) = (0.0f64, 0.0f64);
    let mut run_has_child = false;
    for size in sizes {
        let size = size?;
        let item_main = f64::from(axis.main_extent(size));
        let item_cross = f64::from(axis.cross_extent(size));
        // Flutter's dry measurement uses a strict limit; live layout's
        // placement tolerance intentionally does not apply here.
        if run_has_child && run_main + spacing + item_main > limit {
            main = main.max(run_main);
            cross += run_cross + run_spacing;
            run_main = 0.;
            run_cross = 0.;
            run_has_child = false;
        }
        run_main += if run_has_child {
            spacing + item_main
        } else {
            item_main
        };
        run_cross = run_cross.max(item_cross);
        run_has_child = true;
    }
    let (main, cross) = (main.max(run_main), cross + run_cross);
    let (width, height) = match axis {
        Axis::Horizontal => (main, cross),
        Axis::Vertical => (cross, main),
    };
    let clamp =
        |value: f64, minimum, maximum| value.clamp(f64::from(minimum), f64::from(maximum)) as f32;
    Size::maybe_new(
        clamp(width, constraints.min_width(), constraints.max_width()),
        clamp(height, constraints.min_height(), constraints.max_height()),
    )
}
