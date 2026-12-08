//! Side-effect-free baseline measurement for shifted render boxes.

use super::*;
use crate::tree::widget::{aligned_child_offset, fractional_constraints};

type DryMetrics = (Size, Option<f32>);

fn shifted((child_size, baseline): DryMetrics, alignment: Alignment, size: Size) -> DryMetrics {
    (
        size,
        baseline.map(|baseline| baseline + aligned_child_offset(alignment, size, child_size).y),
    )
}

/// Flutter's `debugCannotComputeDryLayout(reason:)` report.
fn dry_layout_unsupported(
    name: &str,
    unavailable: &crate::DryLayoutUnavailable,
) -> incular_core::FlutterError {
    use incular_core::{DiagnosticLevel, ErrorDiagnostic, FlutterError};
    FlutterError::try_from_parts(
        std::iter::once(ErrorDiagnostic::new(
            format!("The {name} class does not support dry layout."),
            DiagnosticLevel::Summary,
        ))
        .chain(
            unavailable
                .reason()
                .filter(|reason| !reason.is_empty())
                .map(|reason| ErrorDiagnostic::new(reason, DiagnosticLevel::Info)),
        ),
    )
    .expect("dry layout diagnostics lead with a summary")
}

impl WidgetTree {
    /// Queries a built-in box's alphabetic baseline under the given bounds,
    /// without replacing the last laid-out size, offsets, or baseline.
    /// A box with no baseline, unsupported render kind, or stale ID
    /// returns `None`.
    #[must_use]
    pub fn dry_alphabetic_baseline(
        &self,
        id: RenderObjectId,
        constraints: Constraints,
    ) -> Option<f32> {
        self.dry_size_and_baseline(id, constraints, true)?.1
    }

    /// Queries a shifted box's dry baseline by policy. For an ordinary
    /// paragraph Flutter currently uses its alphabetic metric for either
    /// policy (RenderParagraph.computeDryBaseline). These supported
    /// wrappers only add their vertical placement to that metric.
    #[must_use]
    pub fn dry_baseline(
        &self,
        id: RenderObjectId,
        constraints: Constraints,
        baseline: incular_text::TextBaseline,
    ) -> Option<f32> {
        self.dry_size_and_selected_baseline(id, constraints, Some(baseline))?
            .1
    }

    /// Checked dry baseline query. An existing box that cannot be dry
    /// measured reports why rather than returning a cached wet estimate.
    /// A measurable box with no baseline, or a stale render ID, returns
    /// `Ok(None)`.
    ///
    /// # Errors
    /// Returns a diagnostic when the box's geometry is only available
    /// during a real layout, such as for an application LayoutBuilder.
    pub fn try_dry_baseline(
        &self,
        id: RenderObjectId,
        constraints: Constraints,
        baseline: incular_text::TextBaseline,
    ) -> Result<Option<f32>, incular_core::FlutterError> {
        let Some(node) = self.renders.get(id.0) else {
            return Ok(None);
        };
        if let RenderKind::CustomLayout {
            delegate: crate::custom_layout::CustomLayoutDelegate::RenderBox(cell),
        } = node.object.kind()
        {
            // Flutter's getDryBaseline asks computeDryBaseline alone.
            return match self.render_box_dry_baseline(cell, &node.children, constraints, baseline) {
                Some(Ok(value)) => Ok(value),
                Some(Err(unavailable)) => {
                    Err(dry_layout_unsupported(cell.type_name(), &unavailable))
                }
                None => Err(incular_core::FlutterError::new(format!(
                    "A child of {} cannot compute a dry baseline without a real layout",
                    cell.type_name()
                ))),
            };
        }
        self.dry_size_and_selected_baseline(id, constraints, Some(baseline))
            .map(|metrics| metrics.1)
            .ok_or_else(|| {
                let kind = self
                    .element_for_render(id)
                    .and_then(|element| self.elements.get(element.0))
                    .map_or("RenderObject", |entry| entry.widget.type_().name());
                incular_core::FlutterError::new(format!(
                    "{kind} cannot compute a dry baseline without a real layout"
                ))
            })
    }

    pub(super) fn dry_size_and_selected_baseline(
        &self,
        id: RenderObjectId,
        constraints: Constraints,
        baseline: Option<incular_text::TextBaseline>,
    ) -> Option<DryMetrics> {
        self.note_measured(id);
        let Some(policy) = baseline else {
            return self.compute_dry_size_and_baseline(id, constraints, None);
        };
        if self.has_pending_application_fonts() {
            return self.compute_dry_size_and_baseline(id, constraints, baseline);
        }
        let key = (constraint_measurement_key(constraints), policy);
        if let Some(metrics) = self
            .render_measurements
            .borrow()
            .get(&id)
            .and_then(|memo| memo.baseline_metrics.get(&key))
            .copied()
        {
            return Some(metrics);
        }
        let metrics = self.compute_dry_size_and_baseline(id, constraints, baseline)?;
        self.render_measurements
            .borrow_mut()
            .entry(id)
            .or_default()
            .baseline_metrics
            .insert(key, metrics);
        Some(metrics)
    }

    pub(super) fn dry_size_and_baseline(
        &self,
        id: RenderObjectId,
        constraints: Constraints,
        measure_baseline: bool,
    ) -> Option<DryMetrics> {
        self.dry_size_and_selected_baseline(
            id,
            constraints,
            measure_baseline.then_some(incular_text::TextBaseline::Alphabetic),
        )
    }

    fn compute_dry_size_and_baseline(
        &self,
        id: RenderObjectId,
        constraints: Constraints,
        requested_baseline: Option<incular_text::TextBaseline>,
    ) -> Option<DryMetrics> {
        self.note_measured(id);
        let measure_baseline = requested_baseline.is_some();
        let node = self.renders.get(id.0)?;
        let child = |bounds: Constraints| {
            node.children
                .first()
                .map_or(Some((bounds.smallest(), None)), |&child| {
                    with_recursive_tree_stack(|| {
                        self.dry_size_and_selected_baseline(child, bounds, requested_baseline)
                    })
                })
        };
        match node.object.kind() {
            RenderKind::InlineScale { scale } => {
                let (size, baseline) = child(inline_scaler_child_bounds(constraints, *scale))?;
                Some((
                    scaled_inline_size(size, constraints, *scale),
                    baseline.map(|value| value * scale),
                ))
            }
            RenderKind::Text { .. } => self.dry_paragraph_metrics(id, constraints),
            RenderKind::CustomLayout {
                delegate: crate::custom_layout::CustomLayoutDelegate::Single(delegate),
            } => {
                let delegate = delegate.get();
                let size = constraints.constrain(delegate.get_dry_size(constraints)?);
                Some((
                    size,
                    requested_baseline.and_then(|policy| delegate.baseline_for_size(size, policy)),
                ))
            }
            RenderKind::CustomLayout {
                delegate: crate::custom_layout::CustomLayoutDelegate::RenderBox(cell),
            } => {
                let size = self.render_box_dry_layout(cell, &node.children, constraints)?;
                let baseline = match requested_baseline {
                    Some(policy) => self
                        .render_box_dry_baseline(cell, &node.children, constraints, policy)?
                        .ok()?,
                    None => None,
                };
                Some((size, baseline))
            }
            RenderKind::Constrained {
                constraints: bounds,
                fill_axes,
            } => child(fitted_additional_constraints(
                constraints,
                *bounds,
                *fill_axes,
            )),
            RenderKind::Limited {
                max_width,
                max_height,
            } => child(limited_child_constraints(
                constraints,
                *max_width,
                *max_height,
            )),
            RenderKind::Flex {
                flex,
                text_baseline,
                ..
            } => self.dry_flex_metrics(
                &node.children,
                flex,
                *text_baseline,
                constraints,
                requested_baseline,
            ),
            RenderKind::ListBody { direction } if measure_baseline => {
                let axis = direction.axis();
                let (_, inner) = list_body_dry_constraints(axis, constraints)?;
                let size = self.dry_layout_size(id, constraints)?;
                let measure = |child| {
                    with_recursive_tree_stack(|| {
                        self.dry_size_and_selected_baseline(child, inner, requested_baseline)
                    })
                };
                let mut baseline = None;
                if axis.is_horizontal() {
                    for &child in &node.children {
                        if let Some(candidate) = measure(child)?.1 {
                            baseline =
                                Some(baseline.map_or(candidate, |old: f32| old.min(candidate)));
                        }
                    }
                } else {
                    // Dry vertical queries start from the topmost child,
                    // unlike live queries, which use descriptor order.
                    let mut y = 0.;
                    for index in 0..node.children.len() {
                        let index = if direction.is_reversed() {
                            node.children.len() - 1 - index
                        } else {
                            index
                        };
                        let (child_size, value) = measure(node.children[index])?;
                        if let Some(value) = value {
                            baseline = Some(y + value);
                            break;
                        }
                        y += child_size.height;
                    }
                }
                Some((size, baseline))
            }
            RenderKind::Wrap { wrap, .. } if measure_baseline => {
                use super::intrinsics::{strict_wrap_size, wrap_child_constraints};

                let child_bounds = wrap_child_constraints(wrap.direction, constraints);
                let measured = node
                    .children
                    .iter()
                    .map(|&child| {
                        with_recursive_tree_stack(|| {
                            let (size, baseline) = self.dry_size_and_selected_baseline(
                                child,
                                child_bounds,
                                requested_baseline,
                            )?;
                            Some(incular_layout::WrapChild { size, baseline })
                        })
                    })
                    .collect::<Option<Vec<_>>>()?;
                // Flutter uses strict run fitting for getDryLayout, but
                // uses the real run positions for getDryBaseline.
                let size = strict_wrap_size(
                    wrap,
                    constraints,
                    measured.iter().map(|child| Some(child.size)),
                )?;
                let placed = incular_layout::layout_wrap(constraints, &measured, wrap);
                let baseline = placed
                    .children
                    .iter()
                    .filter_map(|child| child.baseline.map(|baseline| baseline + child.offset.y))
                    .reduce(f32::min);
                Some((size, baseline))
            }
            RenderKind::OverflowBar {
                spacing,
                overflow_spacing,
                overflow_direction,
                ..
            } if measure_baseline => {
                let child_bounds = constraints.loosen();
                let mut width = 0.0_f64;
                let mut column_y = 0.0_f64;
                let mut tallest = 0.0_f64;
                let mut row_baseline: Option<f64> = None;
                let mut column_baseline: Option<f64> = None;

                for index in 0..node.children.len() {
                    let index = if *overflow_direction == VerticalDirection::Up {
                        node.children.len() - index - 1
                    } else {
                        index
                    };
                    let (size, local) = with_recursive_tree_stack(|| {
                        self.dry_size_and_selected_baseline(
                            node.children[index],
                            child_bounds,
                            requested_baseline,
                        )
                    })?;
                    let height = f64::from(size.height);
                    let increase = height - tallest;
                    if increase > 0.0 {
                        row_baseline = row_baseline.map(|baseline| baseline + increase * 0.5);
                        tallest = height;
                    }
                    if let Some(local) = local.map(f64::from) {
                        column_baseline.get_or_insert(local + column_y);
                        // Flutter's dry baseline uses the running tallest
                        // child, unlike the final centered paint placement.
                        let candidate = local + (tallest - height);
                        row_baseline = Some(
                            row_baseline.map_or(candidate, |baseline| baseline.min(candidate)),
                        );
                    }
                    column_y += height + f64::from(*overflow_spacing);
                    width += f64::from(size.width);
                }
                width += f64::from(*spacing) * node.children.len().saturating_sub(1) as f64;
                let baseline = if width > f64::from(constraints.max_width()) {
                    column_baseline
                } else {
                    row_baseline
                };
                Some((
                    self.dry_layout_size(id, constraints)?,
                    baseline.map(|value| value as f32),
                ))
            }
            RenderKind::Stack { stack } if measure_baseline => {
                let size = self.dry_layout_size(id, constraints)?;
                let baseline = self.dry_stack_baseline(
                    &node.children,
                    *stack,
                    size,
                    constraints,
                    requested_baseline,
                )?;
                Some((size, baseline))
            }
            RenderKind::IndexedStack {
                alignment,
                fit,
                clip_behavior,
                index,
            } if measure_baseline => {
                let size = self.dry_layout_size(id, constraints)?;
                let active = index
                    .and_then(|index| node.children.get(index))
                    .map_or(&[][..], core::slice::from_ref);
                let stack = incular_layout::Stack {
                    alignment: *alignment,
                    fit: *fit,
                    clip_behavior: *clip_behavior,
                };
                let baseline =
                    self.dry_stack_baseline(active, stack, size, constraints, requested_baseline)?;
                Some((size, baseline))
            }
            RenderKind::Positioned { .. } => child(constraints),
            RenderKind::Gesture if node.children.is_empty() => {
                Some((self.empty_input_proxy_size(id, constraints), None))
            }
            RenderKind::Visibility {
                visible,
                maintain_size,
                ..
            } => {
                if *visible || *maintain_size {
                    child(constraints)
                        .map(|(size, baseline)| (constraints.constrain(size), baseline))
                } else {
                    Some((constraints.smallest(), None))
                }
            }
            RenderKind::AspectRatio { ratio } => {
                let size = incular_layout::aspect_ratio_size(
                    constraints,
                    incular_layout::AspectRatio::new(*ratio),
                )?;
                if measure_baseline {
                    let (_, baseline) = child(Constraints::tight(size))?;
                    Some((size, baseline))
                } else {
                    Some((size, None))
                }
            }
            RenderKind::FittedBox { fit, .. } => {
                if node.children.is_empty() {
                    return Some((constraints.smallest(), None));
                }
                let (natural, baseline) = child(Constraints::unbounded())?;
                // Paint scaling never participates in either baseline query.
                Some((fitted_box_layout_size(*fit, constraints, natural), baseline))
            }

            RenderKind::Align {
                alignment,
                width_factor,
                height_factor,
            } => {
                let (child_size, baseline) = child(constraints.loosen())?;
                let (size, offset) = incular_layout::align_child(
                    constraints,
                    child_size,
                    incular_layout::Align {
                        alignment: *alignment,
                        width_factor: *width_factor,
                        height_factor: *height_factor,
                    },
                );
                Some((size, baseline.map(|baseline| baseline + offset.y)))
            }
            RenderKind::Padding { padding } => {
                let (size, baseline) =
                    child(constraints.deflate(padding.horizontal(), padding.vertical()))?;
                Some((
                    constraints.constrain(Size::new(
                        size.width + padding.horizontal(),
                        size.height + padding.vertical(),
                    )),
                    baseline.map(|baseline| baseline + padding.top),
                ))
            }
            RenderKind::Baseline {
                baseline,
                baseline_type,
            } => {
                let (size, child_baseline) = node.children.first().map_or(
                    Some((constraints.loosen().smallest(), None)),
                    |&child| {
                        with_recursive_tree_stack(|| {
                            self.dry_size_and_selected_baseline(
                                child,
                                constraints.loosen(),
                                Some(*baseline_type),
                            )
                        })
                    },
                )?;
                let layout = incular_layout::layout_baseline(
                    constraints,
                    incular_layout::BaselineChild {
                        size,
                        baseline: child_baseline,
                    },
                    *baseline,
                );
                let result = match (node.children.first(), requested_baseline, child_baseline) {
                    (Some(&child), Some(policy), Some(selected)) => {
                        let requested = if policy == *baseline_type {
                            Some(selected)
                        } else {
                            with_recursive_tree_stack(|| {
                                self.dry_size_and_selected_baseline(
                                    child,
                                    constraints.loosen(),
                                    Some(policy),
                                )
                            })?
                            .1
                        };
                        requested.map(|value| *baseline + value - selected)
                    }
                    _ => None,
                };
                Some((layout.size, result))
            }
            RenderKind::Unconstrained {
                constrained_axis,
                alignment,
                transform,
                ..
            } => {
                if node.children.is_empty() {
                    return Some((constraints.smallest(), None));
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
                let measured = child(bounds)?;
                Some(shifted(
                    measured,
                    *alignment,
                    constraints.constrain(measured.0),
                ))
            }
            RenderKind::Overflow {
                min_width,
                max_width,
                min_height,
                max_height,
                alignment,
                fit,
            } => {
                if !measure_baseline {
                    return Some((self.dry_layout_size(id, constraints)?, None));
                }
                let min_width = min_width.unwrap_or(constraints.min_width());
                let min_height = min_height.unwrap_or(constraints.min_height());
                let inner = Constraints::new(
                    min_width,
                    max_width.unwrap_or(constraints.max_width()).max(min_width),
                    min_height,
                    max_height
                        .unwrap_or(constraints.max_height())
                        .max(min_height),
                );
                let result = child(inner)?;
                let size = if *fit == OverflowBoxFit::DeferToChild && inner == constraints {
                    result.0
                } else {
                    self.dry_layout_size(id, constraints)?
                };
                Some(shifted(result, *alignment, size))
            }
            RenderKind::SizedOverflow { size, alignment } => {
                let size = constraints.constrain(*size);
                if measure_baseline {
                    Some(shifted(child(constraints)?, *alignment, size))
                } else {
                    Some((size, None))
                }
            }
            RenderKind::Fractional {
                width_factor,
                height_factor,
                alignment,
            } => {
                let result = child(fractional_constraints(
                    constraints,
                    *width_factor,
                    *height_factor,
                ))?;
                Some(shifted(result, *alignment, constraints.constrain(result.0)))
            }
            RenderKind::LayoutBuilder
                if self.layout_builder_uses_constraints(id) == Some(false) =>
            {
                if node.children.is_empty() {
                    Some((self.dry_layout_size(id, constraints)?, None))
                } else {
                    child(constraints)
                }
            }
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
                mode: ChildLayoutMode::IgnoreBaseline,
            } => Some((self.dry_layout_size(id, constraints)?, None)),
            kind if super::intrinsics::forwards_intrinsic_child(kind) => child(constraints),
            _ => Some((self.dry_layout_size(id, constraints)?, None)),
        }
    }

    fn dry_stack_baseline(
        &self,
        children: &[RenderObjectId],
        stack: incular_layout::Stack,
        size: Size,
        constraints: Constraints,
        requested_baseline: Option<incular_text::TextBaseline>,
    ) -> Option<Option<f32>> {
        use incular_layout::{BaselineOffset, StackPosition, stack_child_geometry};

        let normal = super::intrinsics::stack_nonpositioned_constraints(stack.fit, constraints);
        let mut result = BaselineOffset::NO_BASELINE;
        for &child in children {
            let (position, bounds) = match self.dry_stack_position(child) {
                Some(position) => (
                    StackPosition::Positioned(position),
                    position.positioned_child_constraints(size),
                ),
                None => (StackPosition::NonPositioned, normal),
            };
            let (child_size, baseline) = with_recursive_tree_stack(|| {
                self.dry_size_and_selected_baseline(child, bounds, requested_baseline)
            })?;
            if let Some(value) = baseline {
                let (_, offset) = stack_child_geometry(size, &stack, child_size, position);
                result = result.min_of(BaselineOffset::new(Some(value)) + offset.y);
            }
        }
        Some(result.offset())
    }
}
