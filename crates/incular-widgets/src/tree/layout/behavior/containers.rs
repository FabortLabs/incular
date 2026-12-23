use super::super::*;
use crate::custom_layout::CustomLayoutDelegate;
use std::collections::HashMap;

/// ListBody uses the shared diagnostic formatter rather than flattening
/// the error to a string. The paragraph wording follows Flutter 3.50.
enum ListBodyConstraint {
    BoundedMainAxis,
    UnboundedCrossAxis,
}

impl ListBodyConstraint {
    fn diagnostic(self) -> TreeError {
        use incular_core::{DiagnosticLevel, ErrorDiagnostic, FlutterError};

        let (summary, description, hint) = match self {
            Self::BoundedMainAxis => (
                "RenderListBody must have unlimited space along its main axis.",
                "RenderListBody does not clip or resize its children, so it must be placed \
                 in a parent that does not constrain the main axis.",
                "You probably want to put the RenderListBody inside a RenderViewport with \
                 a matching main axis.",
            ),
            Self::UnboundedCrossAxis => (
                "RenderListBody must have a bounded constraint for its cross axis.",
                "RenderListBody forces its children to expand to fit the RenderListBody's \
                 container, so it must be placed in a parent that constrains the cross axis \
                 to a finite dimension.",
                "If you are attempting to nest a RenderListBody with one direction inside one of \
                 another direction, you will want to wrap the inner one inside a box that fixes \
                 the dimension in that direction, for example, a RenderIntrinsicWidth or \
                 RenderIntrinsicHeight object. This is relatively expensive, however.",
            ),
        };
        let error = FlutterError::try_from_parts([
            ErrorDiagnostic::new(summary, DiagnosticLevel::Summary),
            ErrorDiagnostic::new(description, DiagnosticLevel::Info),
            ErrorDiagnostic::new(hint, DiagnosticLevel::Hint),
        ])
        .expect("ListBody diagnostics have exactly one leading summary");
        TreeError::LayoutDiagnostics(error)
    }
}

impl WidgetTree {
    pub(super) fn layout_container_kind(
        &mut self,
        id: RenderObjectId,
        kind: &RenderKind,
        children: &[RenderObjectId],
        constraints: Constraints,
    ) -> Result<(Size, ChildOffsets), TreeError> {
        Ok(match *kind {
            RenderKind::Align {
                alignment,
                width_factor,
                height_factor,
            } => {
                let config = incular_layout::Align {
                    alignment,
                    width_factor,
                    height_factor,
                };
                if let Some(&child) = children.first() {
                    self.layout_render(child, constraints.loosen())?;
                    let child = self.render_live(child, "aligned child must remain live");
                    let (size, offset) =
                        incular_layout::align_child(constraints, child.size, config);
                    let (alphabetic, ideographic) = child.shifted_baseline_metrics(offset.y);
                    self.render_live_mut(id, "align render must remain live")
                        .set_baseline_metrics(alphabetic, ideographic);
                    (size, ChildOffsets::One(offset))
                } else {
                    self.render_live_mut(id, "align render must remain live")
                        .set_baseline_metrics(None, None);
                    let (size, _) = incular_layout::align_child(constraints, Size::ZERO, config);
                    (size, ChildOffsets::default())
                }
            }
            RenderKind::Flex {
                flex,
                text_baseline,
                ..
            } => {
                use super::super::flex_measure::{
                    flex_axis_limits, invalid_unbounded_flex, measure_flex_children,
                };
                let (main_max, _) = flex_axis_limits(flex.direction, constraints);
                // Error returns drop the scratch; the pool refills on demand.
                let mut scratch = self.flex_scratch.pop().unwrap_or_default();
                let flex_meta = &mut scratch.metadata;
                flex_meta.clear();
                for &child in children.iter() {
                    // An ordinary builder does not introduce a Flutter render
                    // object. Resolve its current parent data before deciding
                    // which space is fixed and which is flexible.
                    let slot = self.parent_data_render(child, constraints)?;
                    flex_meta.push(self.flex_child_metadata(slot));
                }

                // Flutter rejects these configurations in debug, before
                // laying out any child; release uses the intrinsic fallback.
                if let Some(child_index) = invalid_unbounded_flex(&flex, main_max, flex_meta) {
                    return Err(TreeError::UnboundedFlex {
                        dimension: if flex.direction.is_horizontal() {
                            "width"
                        } else {
                            "height"
                        },
                        render: id,
                        child_index,
                    });
                }

                let occupied_non_flex = measure_flex_children(
                    constraints,
                    &flex,
                    &scratch.metadata,
                    &mut scratch.measured,
                    |index, bounds| {
                        let child = children[index];
                        self.layout_render(child, bounds)?;
                        let render = self.render_live(child, "flex child must remain live");
                        // RenderParagraph uses its alphabetic metrics for
                        // either declared policy; keep the typed selector at
                        // the measuring boundary rather than in the flex math.
                        let baseline = render.selected_baseline(
                            text_baseline.unwrap_or(incular_text::TextBaseline::Alphabetic),
                        );
                        Ok::<_, TreeError>((render.size, baseline))
                    },
                )?;
                let size = incular_layout::layout_flex_into(
                    constraints,
                    &scratch.measured,
                    flex,
                    &mut scratch.placed,
                );
                let mut actual: [Option<f32>; 2] = [None, None];
                for (&child, placed) in children.iter().zip(&scratch.placed) {
                    use incular_text::TextBaseline::{Alphabetic, Ideographic};
                    let child = self.render_live(child, "flex child must remain live");
                    for (saved, policy) in actual.iter_mut().zip([Alphabetic, Ideographic]) {
                        if let Some(baseline) = child.selected_baseline(policy) {
                            let baseline = baseline + placed.offset.y;
                            if flex.direction.is_horizontal() {
                                *saved = Some(saved.map_or(baseline, |old| old.min(baseline)));
                            } else if saved.is_none() {
                                *saved = Some(baseline);
                            }
                        }
                    }
                }
                let offsets = scratch.placed.iter().map(|child| child.offset).collect();
                self.flex_scratch.push(scratch);
                self.render_live_mut(id, "flex render must remain live")
                    .set_baseline_metrics(actual[0], actual[1]);
                // Only unbounded non-flex children and spacing can exceed the
                // budget. Re-summing independently rounded flexible shares
                // can otherwise report overflow for children that fit.
                // Compare non-flex occupancy at the layout coordinate precision
                // before applying Flutter's precisionErrorTolerance.
                let overflow = if main_max.is_finite() {
                    (f64::from(occupied_non_flex as f32) - f64::from(main_max)).max(0.)
                } else {
                    0.
                };
                self.set_layout_overflow(id, overflow > 1e-10);
                #[cfg(debug_assertions)]
                self.note_flex_overflow_layout(id, flex.direction, overflow);
                (size, offsets)
            }
            RenderKind::CustomLayout { ref delegate } => {
                self.layout_custom(id, delegate, children, constraints)?
            }
            RenderKind::Flexible { .. } | RenderKind::Positioned { .. } => {
                // Flutter's parent-data widgets do not add a render box.
                self.layout_baseline_proxy(id, children.first().copied(), constraints)?
            }
            RenderKind::LayoutId { .. } => {
                if let Some(&child) = children.first() {
                    self.layout_render(child, constraints)?;
                    let size = self.render_live(child, "layout ID child remains live").size;
                    (constraints.constrain(size), ChildOffsets::One(Offset::ZERO))
                } else {
                    (constraints.smallest(), ChildOffsets::default())
                }
            }
            RenderKind::ListBody { direction } => {
                let axis = direction.axis();
                let (main_max, cross) = match axis {
                    Axis::Horizontal => (constraints.max_width(), constraints.max_height()),
                    Axis::Vertical => (constraints.max_height(), constraints.max_width()),
                };
                if main_max.is_finite() {
                    return Err(ListBodyConstraint::BoundedMainAxis.diagnostic());
                }
                if !cross.is_finite() {
                    return Err(ListBodyConstraint::UnboundedCrossAxis.diagnostic());
                }
                let child_constraints = match axis {
                    Axis::Horizontal => Constraints::new(0., f32::INFINITY, cross, cross),
                    Axis::Vertical => Constraints::new(cross, cross, 0., f32::INFINITY),
                };
                let mut extent = 0.0;
                for &child in children {
                    self.layout_render(child, child_constraints)?;
                    extent += axis
                        .main_extent(self.render_live(child, "list body child remains live").size);
                }

                let (mut alphabetic, mut ideographic) = (None, None);
                let mut cursor = 0.0;
                let offsets = children
                    .iter()
                    .map(|child| {
                        let child = self.render_live(child, "list body child remains live");
                        let child_extent = axis.main_extent(child.size);
                        let main = if direction.is_reversed() {
                            extent - (cursor + child_extent)
                        } else {
                            cursor
                        };
                        cursor += child_extent;
                        let offset = axis.offset(main, 0.0);
                        // RenderListBody uses the first real baseline in child
                        // order even if reverse puts another child above it.
                        if alphabetic.is_none() || ideographic.is_none() {
                            let (a, i) = child.shifted_baseline_metrics(offset.y);
                            alphabetic = alphabetic.or(a);
                            ideographic = ideographic.or(i);
                        }
                        offset
                    })
                    .collect();
                self.render_live_mut(id, "list body remains live")
                    .set_baseline_metrics(alphabetic, ideographic);
                (constraints.constrain(axis.size(extent, cross)), offsets)
            }
            RenderKind::OverflowBar {
                spacing,
                overflow_spacing,
                overflow_alignment,
                alignment,
                overflow_direction,
                text_direction,
            } => {
                if children.is_empty() {
                    self.render_live_mut(id, "overflow bar remains live")
                        .set_baseline_metrics(None, None);
                    return Ok((constraints.smallest(), ChildOffsets::default()));
                }

                let child_constraints = constraints.loosen();
                let mut children_width = 0.0;
                let mut children_height = 0.0;
                let mut max_height: f32 = 0.0;
                for child in children {
                    self.layout_render(*child, child_constraints)?;
                    let child = self.render_live(child, "overflow bar child remains live");
                    children_width += child.size.width;
                    children_height += child.size.height;
                    max_height = max_height.max(child.size.height);
                }

                let count = children.len() as f32;
                let row_width = children_width + spacing * (count - 1.0);
                let max_width = constraints.max_width();
                let rtl = text_direction == TextDirection::Rtl;
                let mut alphabetic = incular_layout::BaselineOffset::NO_BASELINE;
                let mut ideographic = incular_layout::BaselineOffset::NO_BASELINE;
                let mut placement = |child: &RenderObjectId, position: Offset| {
                    let (a, i) = self
                        .render_live(child, "overflow bar child remains live")
                        .shifted_baseline_metrics(position.y);
                    alphabetic = alphabetic.min_of(incular_layout::BaselineOffset::new(a));
                    ideographic = ideographic.min_of(incular_layout::BaselineOffset::new(i));
                    position
                };
                let (size, offsets) = if row_width > max_width {
                    let mut y = 0.0;
                    let mut position = |child| {
                        let size = self
                            .render_live(child, "overflow bar child remains live")
                            .size;
                        let remaining = max_width - size.width;
                        let x = match overflow_alignment {
                            WrapCrossAlignment::Center => remaining / 2.0,
                            WrapCrossAlignment::Start => {
                                if rtl {
                                    remaining
                                } else {
                                    0.0
                                }
                            }
                            WrapCrossAlignment::End => {
                                if rtl {
                                    0.0
                                } else {
                                    remaining
                                }
                            }
                        };
                        let offset = placement(child, Offset::new(x, y));
                        y += size.height + overflow_spacing;
                        offset
                    };
                    let offsets = if overflow_direction == VerticalDirection::Up {
                        // Reverse placement without changing the retained child, paint or hit order.
                        let mut offsets = children.iter().rev().map(position).collect::<Vec<_>>();
                        offsets.reverse();
                        offsets.into()
                    } else {
                        children.iter().map(&mut position).collect()
                    };
                    (
                        constraints.constrain(Size::new(
                            max_width,
                            children_height + overflow_spacing * (count - 1.0),
                        )),
                        offsets,
                    )
                } else {
                    if alignment.is_some() && !max_width.is_finite() {
                        return Err(TreeError::InvalidWidgetConfiguration {
                            widget: "OverflowBar",
                            reason: "explicit row alignment requires a bounded width".into(),
                        });
                    }
                    let desired_width = alignment.map_or(row_width, |_| max_width);
                    let size = constraints.constrain(Size::new(desired_width, max_height));
                    let remaining = size.width - row_width;
                    let distributed = size.width - children_width;
                    let (mut x, gap) = match alignment {
                        None | Some(MainAxisAlignment::Start) => (0.0, spacing),
                        Some(MainAxisAlignment::End) => (remaining, spacing),
                        Some(MainAxisAlignment::Center) => (remaining / 2.0, spacing),
                        Some(MainAxisAlignment::SpaceBetween) => (
                            0.0,
                            if children.len() == 1 {
                                0.0
                            } else {
                                distributed / (count - 1.0)
                            },
                        ),
                        Some(MainAxisAlignment::SpaceAround) => {
                            let gap = distributed / count;
                            (gap / 2.0, gap)
                        }
                        Some(MainAxisAlignment::SpaceEvenly) => {
                            let gap = distributed / (count + 1.0);
                            (gap, gap)
                        }
                    };
                    let offsets = children
                        .iter()
                        .map(|child| {
                            let child_size = self
                                .render_live(child, "overflow bar child remains live")
                                .size;
                            let left = if rtl {
                                size.width - x - child_size.width
                            } else {
                                x
                            };
                            x += child_size.width + gap;
                            placement(
                                child,
                                Offset::new(left, (max_height - child_size.height) / 2.0),
                            )
                        })
                        .collect();
                    (size, offsets)
                };
                self.render_live_mut(id, "overflow bar remains live")
                    .set_baseline_metrics(alphabetic.offset(), ideographic.offset());
                (size, offsets)
            }
            RenderKind::Wrap { wrap, .. } => {
                // Flutter wrap.dart: children get only the main-axis maximum
                // (BoxConstraints(maxWidth:) or BoxConstraints(maxHeight:)), so
                // the cross axis stays unbounded.
                let child_constraints = match wrap.direction {
                    Axis::Horizontal => {
                        Constraints::new(0., constraints.max_width(), 0., f32::INFINITY)
                    }
                    Axis::Vertical => {
                        Constraints::new(0., f32::INFINITY, 0., constraints.max_height())
                    }
                };
                for child in children {
                    self.layout_render(*child, child_constraints)?;
                }
                let wrap_children = children
                    .iter()
                    .map(|child| {
                        incular_layout::WrapChild::new(
                            self.render_live(child, "retained render must remain live")
                                .size,
                        )
                    })
                    .collect::<Vec<_>>();

                let (result, overflows) =
                    incular_layout::layout_wrap_with_overflow(constraints, &wrap_children, wrap);
                self.set_layout_overflow(id, overflows);
                let mut alphabetic = incular_layout::BaselineOffset::NO_BASELINE;
                let mut ideographic = incular_layout::BaselineOffset::NO_BASELINE;
                for (&child, placement) in children.iter().zip(&result.children) {
                    let (a, i) = self
                        .render_live(child, "wrapped child remains live")
                        .shifted_baseline_metrics(placement.offset.y);
                    alphabetic = alphabetic.min_of(incular_layout::BaselineOffset::new(a));
                    ideographic = ideographic.min_of(incular_layout::BaselineOffset::new(i));
                }
                self.render_live_mut(id, "wrap remains live")
                    .set_baseline_metrics(alphabetic.offset(), ideographic.offset());
                (
                    result.size,
                    result.children.into_iter().map(|c| c.offset).collect(),
                )
            }
            RenderKind::Table {
                columns,
                column_spacing,
                row_spacing,
                ref column_widths,
                ref default_column_width,
                default_vertical_alignment,
                text_direction,
                text_baseline,
                ref row_decoration_slots,
                ref sparse_grid,
                ..
            } => {
                let slots = row_decoration_slots
                    .as_deref()
                    .map_or(&[][..], Vec::as_slice);
                let (decorations, children) = children.split_at(slots.len());
                let config = incular_layout::Table {
                    columns,
                    column_spacing,
                    row_spacing,
                    column_widths: column_widths.clone(),
                    default_column_width: default_column_width.clone(),
                    default_vertical_alignment,
                    text_direction,
                };
                let columns_count = config.columns.max(1);
                let grid = crate::layout::table::TableSlots::new(
                    columns_count,
                    children.len(),
                    sparse_grid.as_deref(),
                );
                let column_needs_content =
                    |column| config.column_width(column).requires_intrinsic_measurement();
                let measured = if (0..columns_count).any(column_needs_content) {
                    let mut measured = vec![[0.0_f32; 2]; columns_count];
                    for (index, &child) in children.iter().enumerate() {
                        let column = grid.column(index);
                        if !column_needs_content(column) {
                            continue;
                        }
                        let [min, max] = match self.measure_table_cell_widths(child) {
                            Some(widths) => widths,
                            None => {
                                // A layout-time builder cannot be asked for
                                // dry geometry. Preserve its live fallback.
                                self.layout_render(child, constraints.loosen())?;
                                let width = self
                                    .render_live(child, "table child must remain live")
                                    .size
                                    .width;
                                [width, width]
                            }
                        };
                        measured[column][0] = measured[column][0].max(min);
                        measured[column][1] = measured[column][1].max(max);
                    }
                    measured
                } else {
                    Vec::new()
                };
                let widths = incular_layout::table_column_widths_from_intrinsics(
                    constraints,
                    &measured,
                    &config,
                );
                use incular_layout::TableCellVerticalAlignment as CellAlignment;
                let alignment = |tree: &Self, child: RenderObjectId| match tree
                    .render_live(child, "table child remains live")
                    .object
                    .kind()
                {
                    RenderKind::ProxyLayout {
                        mode: ChildLayoutMode::TableCell(Some(alignment)),
                    } => *alignment,
                    _ => default_vertical_alignment,
                };
                if text_baseline.is_none()
                    && children
                        .iter()
                        .any(|&child| alignment(self, child) == CellAlignment::Baseline)
                {
                    return Err(TreeError::InvalidWidgetConfiguration {
                        widget: "Table",
                        reason: "baseline-aligned cells require a text baseline".into(),
                    });
                }
                let stretch = children
                    .iter()
                    .any(|&child| alignment(self, child).stretches());
                for (index, &child) in children.iter().enumerate() {
                    if alignment(self, child) == CellAlignment::Fill {
                        continue;
                    }
                    let width = widths[grid.column(index)];
                    self.layout_render(child, Constraints::new(width, width, 0., f32::INFINITY))?;
                }
                let measured_cell = |tree: &Self, child| {
                    let node = tree.render_live(child, "table child remains live");
                    let mut cell = incular_layout::TableChild::new(node.size)
                        .with_vertical_alignment(alignment(tree, child));
                    cell.baseline = text_baseline.and_then(|policy| node.selected_baseline(policy));
                    cell
                };
                if stretch {
                    for row in grid.rows() {
                        let (height, _) = incular_layout::table_row_metrics(
                            children[row.clone()]
                                .iter()
                                .map(|&child| measured_cell(self, child)),
                            default_vertical_alignment,
                        );
                        for index in row {
                            let child = children[index];
                            let column = grid.column(index);
                            if alignment(self, child).stretches() {
                                self.layout_render(
                                    child,
                                    Constraints::tight(Size::new(widths[column], height)),
                                )?;
                            }
                        }
                    }
                }
                let cells = children
                    .iter()
                    .map(|&child| measured_cell(self, child))
                    .collect::<Vec<_>>();
                self.render_live_mut(id, "table remains live").baseline =
                    grid.rows().next().and_then(|row| {
                        incular_layout::table_row_metrics(
                            cells[row].iter().copied(),
                            default_vertical_alignment,
                        )
                        .1
                    });
                let result = if sparse_grid.is_some() {
                    incular_layout::place_table_slots(
                        constraints,
                        &cells,
                        &config,
                        &widths,
                        grid.rows(),
                        Some(|index| grid.column(index)),
                    )
                } else {
                    incular_layout::place_table_columns(constraints, &cells, &config, &widths)
                };
                if let crate::render_object::RenderFeatureState::TableBorder(geometry) = &mut self
                    .render_live_mut(id, "bordered table remains live")
                    .object
                    .feature
                {
                    geometry.rows.clear();
                    geometry.columns.clear();
                    if grid.row_count() == 0 {
                        geometry.size = Size::ZERO;
                    } else {
                        let horizontal_spacing = column_spacing.max(0.);
                        let vertical_spacing = row_spacing.max(0.);
                        let mut x = 0.;
                        for visual in 0..widths.len() {
                            let column = if text_direction == TextDirection::Rtl {
                                widths.len() - 1 - visual
                            } else {
                                visual
                            };
                            if visual != 0 {
                                geometry.columns.push(x + horizontal_spacing / 2.);
                                x += horizontal_spacing;
                            }
                            x += widths[column];
                        }
                        let mut y = 0.;
                        for (row, range) in grid.rows().enumerate() {
                            if row != 0 {
                                geometry.rows.push(y + vertical_spacing / 2.);
                                y += vertical_spacing;
                            }
                            y += incular_layout::table_row_metrics(
                                cells[range].iter().copied(),
                                default_vertical_alignment,
                            )
                            .0;
                        }
                        geometry.size = Size::new(x, y);
                    }
                    // Even with an unchanged outer box, a child resize can
                    // move a row divider.
                    self.mark_render_dirty(id, DirtyFlags::PAINT, false);
                }
                let mut decoration_offsets = Vec::with_capacity(decorations.len());
                if !decorations.is_empty() {
                    let mut next = slots
                        .iter()
                        .copied()
                        .zip(decorations.iter().copied())
                        .peekable();
                    let mut y = 0.;
                    for (row, range) in grid.rows().enumerate() {
                        let height = incular_layout::table_row_metrics(
                            cells[range].iter().copied(),
                            default_vertical_alignment,
                        )
                        .0;
                        if next.peek().is_some_and(|(slot, _)| *slot == row) {
                            let (_, decoration) = next.next().expect("row decoration slot");
                            // Unlike the table border, each row background
                            // is constrained to the actual table box width.
                            self.layout_render(
                                decoration,
                                Constraints::tight(Size::new(result.size.width, height)),
                            )?;
                            decoration_offsets.push(Offset::new(0., y));
                        }
                        y += height + row_spacing.max(0.);
                    }
                }
                let offsets = decoration_offsets
                    .into_iter()
                    .chain(result.children.into_iter().map(|cell| cell.offset))
                    .collect();
                (result.size, offsets)
            }
            RenderKind::Stack { .. } | RenderKind::IndexedStack { .. } => {
                // Both stacks lay out every child. Plain Stack reports the
                // highest actual baseline; IndexedStack reads only its selection.
                let (stack, indexed, active_child) = match *kind {
                    RenderKind::Stack { stack } => (stack, false, None),
                    RenderKind::IndexedStack {
                        alignment,
                        fit,
                        clip_behavior,
                        index,
                    } => (
                        incular_layout::Stack {
                            alignment,
                            fit,
                            clip_behavior,
                        },
                        true,
                        index.and_then(|slot| children.get(slot)).copied(),
                    ),
                    _ => unreachable!("handled only stack kinds"),
                };
                let non_positioned_constraints = match stack.fit {
                    StackFit::Loose => constraints.loosen(),
                    StackFit::Expand => Constraints::tight(constraints.biggest()),
                    StackFit::Passthrough => constraints,
                };
                if let Some(incoming) = self
                    .element_for_render(id)
                    .and_then(|element| self.elements.get(element.0))
                    .and_then(|element| {
                        element
                            .widget
                            .semantic_properties()
                            .navigation_prebuild_slot
                    })
                    .and_then(|slot| children.get(slot).copied())
                {
                    self.prebuild_incoming_route(incoming, non_positioned_constraints)?;
                }
                let mut max_non_pos_w: f32 = 0.0;
                let mut max_non_pos_h: f32 = 0.0;
                let mut has_non_positioned = false;
                // Positions are read again in the second pass instead of
                // being collected: stack layout allocates only its offsets.
                for child in children {
                    if self.stack_positioned(*child, constraints)?.is_none() {
                        has_non_positioned = true;
                        self.layout_render(*child, non_positioned_constraints)?;
                        let size = self
                            .render_live(child, "retained render must remain live")
                            .size;
                        max_non_pos_w = max_non_pos_w.max(size.width);
                        max_non_pos_h = max_non_pos_h.max(size.height);
                    }
                }
                let final_size = incular_layout::stack_size(
                    constraints,
                    &stack,
                    Size::new(max_non_pos_w, max_non_pos_h),
                    has_non_positioned,
                    children.len(),
                );

                let mut offsets = ChildOffsets::default();
                let mut has_visual_overflow = false;
                let mut alphabetic = incular_layout::BaselineOffset::NO_BASELINE;
                let mut ideographic = incular_layout::BaselineOffset::NO_BASELINE;
                for child in children {
                    let position = self.stack_positioned(*child, constraints)?;
                    if let Some(pos) = position {
                        let mut child_constraints = pos.positioned_child_constraints(final_size);
                        if let Some((scope, marker)) = self.transient_popup_marker(*child) {
                            if self.popup_uses_deferred_layout(scope, marker) {
                                // The overlay supplies these constraints only
                                // after the anchor's final offset is known.
                                offsets.push(
                                    self.render_live(child, "portal popup must remain live")
                                        .offset,
                                );
                                continue;
                            }
                            // An anchored popup stays within the stack on
                            // unspecified axes until transient placement.
                            child_constraints = Constraints::new(
                                child_constraints.min_width(),
                                if child_constraints.is_width_bounded() {
                                    child_constraints.max_width()
                                } else {
                                    final_size.width
                                },
                                child_constraints.min_height(),
                                if child_constraints.is_height_bounded() {
                                    child_constraints.max_height()
                                } else {
                                    final_size.height
                                },
                            );
                        }
                        self.layout_render(*child, child_constraints)?;
                    }
                    let child_node = self.render_live(child, "retained render must remain live");
                    let size = child_node.size;
                    let position = position.map_or(
                        incular_layout::StackPosition::NonPositioned,
                        incular_layout::StackPosition::Positioned,
                    );
                    let (_, offset) =
                        incular_layout::stack_child_geometry(final_size, &stack, size, position);
                    if !indexed || active_child == Some(*child) {
                        let (a, i) = child_node.shifted_baseline_metrics(offset.y);
                        alphabetic = alphabetic.min_of(incular_layout::BaselineOffset::new(a));
                        ideographic = ideographic.min_of(incular_layout::BaselineOffset::new(i));
                    }
                    if matches!(position, incular_layout::StackPosition::Positioned(_)) {
                        has_visual_overflow |= offset.x < 0.0
                            || offset.y < 0.0
                            || offset.x + size.width > final_size.width
                            || offset.y + size.height > final_size.height;
                    }
                    offsets.push(offset);
                }
                self.render_live_mut(id, "retained render must remain live")
                    .set_baseline_metrics(alphabetic.offset(), ideographic.offset());
                self.set_layout_overflow(id, has_visual_overflow);
                (final_size, offsets)
            }
            RenderKind::ClipRect { .. }
            | RenderKind::ClipRRect { .. }
            | RenderKind::ClipOval { .. }
            | RenderKind::ClipPath { .. } => {
                self.layout_baseline_proxy(id, children.first().copied(), constraints)?
            }
            RenderKind::LayoutBuilder => {
                if let Some(&child) = children.first() {
                    self.layout_baseline_proxy(id, Some(child), constraints)?
                } else {
                    // layout_builder.dart performLayout: no child sizes to biggest.
                    self.render_live_mut(id, "retained render must remain live")
                        .set_baseline_metrics(None, None);
                    (constraints.biggest(), ChildOffsets::default())
                }
            }
            RenderKind::Visibility {
                visible,
                maintain_size,
                skip_hidden_measure,
                ..
            } => {
                if let Some(&child) = children.first() {
                    if !visible && skip_hidden_measure {
                        self.prepare_retained_hidden_subtree(child)?;
                        self.render_live_mut(id, "visibility render remains live")
                            .set_baseline_metrics(None, None);
                        return Ok((constraints.smallest(), ChildOffsets::One(Offset::ZERO)));
                    }
                    // A proxy, like Flutter's `RenderOffstage` and `Visibility`.
                    self.layout_render(child, constraints)?;
                    let child = self.render_live(child, "retained render must remain live");
                    let (size, (alphabetic, ideographic)) = if visible || maintain_size {
                        (
                            constraints.constrain(child.size),
                            child.shifted_baseline_metrics(0.0),
                        )
                    } else {
                        (constraints.smallest(), (None, None))
                    };
                    self.render_live_mut(id, "visibility render remains live")
                        .set_baseline_metrics(alphabetic, ideographic);
                    (size, ChildOffsets::One(Offset::ZERO))
                } else {
                    self.render_live_mut(id, "visibility render remains live")
                        .set_baseline_metrics(None, None);
                    (constraints.smallest(), ChildOffsets::default())
                }
            }
            RenderKind::AspectRatio { ratio } => {
                let size = incular_layout::aspect_ratio_size(
                    constraints,
                    incular_layout::AspectRatio::new(ratio),
                )
                .ok_or_else(|| TreeError::InvalidWidgetConfiguration {
                    widget: "AspectRatio",
                    reason: format!(
                        "aspect ratio {ratio} has unbounded width and height; at least one axis needs a finite maximum"
                    ),
                })?;
                self.layout_baseline_proxy(id, children.first().copied(), Constraints::tight(size))?
            }
            RenderKind::SizeObserver { ref observer } => {
                let (size, offsets) =
                    self.layout_baseline_proxy(id, children.first().copied(), constraints)?;
                (observer.0)(size);
                (size, offsets)
            }
            _ => unreachable!("container layout received a non-container render kind"),
        })
    }
}

impl WidgetTree {
    /// The render object a parent-data widget (`Positioned`, `LayoutId`)
    /// under `child` applies to.
    ///
    /// Flutter applies parent data to the nearest render object below the
    /// widget, so stateful wrappers such as `AnimatedPositioned` keep it.
    /// Here the parent looks through constraint-independent builders,
    /// materializing them first, and animation tickers: both lay their only
    /// child out unchanged.
    fn prebuild_incoming_route(
        &mut self,
        root: RenderObjectId,
        constraints: Constraints,
    ) -> Result<(), TreeError> {
        let mut pending = vec![root];
        while let Some(render) = pending.pop() {
            let Some(node) = self.renders.get(render.0) else {
                continue;
            };
            match node.object.kind() {
                RenderKind::Visibility { visible: false, .. } => continue,
                RenderKind::LayoutBuilder => {
                    // Only ordinary builders can run without the
                    // constraints of their actual place in route layout.
                    if !self.forwards_container_parent_data(render) {
                        continue;
                    }
                    self.materialize_layout_builder(render, constraints)?;
                }
                _ => {}
            }
            if let Some(node) = self.renders.get(render.0) {
                pending.extend(node.children.iter().rev().copied());
            }
        }
        Ok(())
    }

    pub(super) fn parent_data_render(
        &mut self,
        child: RenderObjectId,
        constraints: Constraints,
    ) -> Result<RenderObjectId, TreeError> {
        let mut current = child;
        loop {
            if !self.forwards_container_parent_data(current) {
                return Ok(current);
            }
            if matches!(
                self.render_live(current, "retained render must remain live")
                    .object
                    .kind(),
                RenderKind::LayoutBuilder
            ) {
                self.materialize_layout_builder(current, constraints)?;
            }
            let [next] = self
                .render_live(current, "retained render must remain live")
                .children[..]
            else {
                return Ok(current);
            };
            current = next;
        }
    }

    pub(in crate::tree) fn forwards_container_parent_data(&self, render: RenderObjectId) -> bool {
        let Some(node) = self.renders.get(render.0) else {
            return false;
        };
        match node.object.kind() {
            RenderKind::AnimationTicker { .. } => true,
            RenderKind::LayoutBuilder => self.element_for_render(render).is_some_and(|element| {
                matches!(
                    self.element_live(element, "builder element remains live")
                        .widget
                        .kind(),
                    WidgetKind::LayoutBuilder {
                        constraint_dependent: false,
                        ..
                    }
                )
            }),
            _ => false,
        }
    }

    pub(in crate::tree) fn stack_positioning_on(
        &self,
        id: RenderObjectId,
    ) -> Option<incular_layout::Positioned> {
        match *self.renders.get(id.0)?.object.kind() {
            RenderKind::Positioned {
                left,
                top,
                right,
                bottom,
                width,
                height,
            } => Some(incular_layout::Positioned {
                left,
                top,
                right,
                bottom,
                width,
                height,
            }),
            _ => None,
        }
    }

    fn set_layout_overflow(&self, id: RenderObjectId, enabled: bool) {
        self.render_live(id, "overflow render must remain live")
            .object
            .layers
            .set_layout_overflow(enabled);
    }

    /// The [`Positioned`](crate::Positioned) data a stack child carries.
    fn stack_positioned(
        &mut self,
        child: RenderObjectId,
        constraints: Constraints,
    ) -> Result<Option<incular_layout::Positioned>, TreeError> {
        let render = self.parent_data_render(child, constraints)?;
        Ok(self
            .stack_positioning_on(render)
            .filter(|position| position.is_positioned()))
    }

    /// Keeps layout-time callbacks inside the active preview error boundary.
    pub(in crate::tree) fn call_preview_layout<T>(
        &self,
        callback: impl FnOnce() -> T,
    ) -> Result<T, TreeError> {
        Self::run_preview_layout_callback(self.preview_layout_active, callback)
    }

    pub(in crate::tree) fn run_preview_layout_callback<T>(
        preview_layout_active: bool,
        callback: impl FnOnce() -> T,
    ) -> Result<T, TreeError> {
        if !preview_layout_active {
            return Ok(callback());
        }
        // Contain preview code, never the tree's own mutation or assertions.
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(callback)).map_err(|payload| {
            let message = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&'static str>().copied())
                .unwrap_or("custom layout callback panicked");
            TreeError::PreviewLayoutCallback(message.to_owned())
        })
    }

    fn layout_custom(
        &mut self,
        id: RenderObjectId,
        delegate: &CustomLayoutDelegate,
        children: &[RenderObjectId],
        constraints: Constraints,
    ) -> Result<(Size, ChildOffsets), TreeError> {
        match delegate {
            CustomLayoutDelegate::Single(delegate) => {
                let delegate = delegate.get();
                let size = constraints
                    .constrain(self.call_preview_layout(|| delegate.get_size(constraints))?);
                let (alphabetic, ideographic) = self.call_preview_layout(|| {
                    use incular_text::TextBaseline::{Alphabetic, Ideographic};
                    (
                        delegate.baseline_for_size(size, Alphabetic),
                        delegate.baseline_for_size(size, Ideographic),
                    )
                })?;
                let offsets = if let Some(&child) = children.first() {
                    let child_constraints = self
                        .call_preview_layout(|| delegate.get_constraints_for_child(constraints))?;
                    self.layout_render(child, child_constraints)?;
                    let child_size = self
                        .render_live(child, "retained render must remain live")
                        .size;
                    let offset = self.call_preview_layout(|| {
                        delegate.get_position_for_child(size, child_size)
                    })?;
                    ChildOffsets::One(offset)
                } else {
                    ChildOffsets::default()
                };
                self.render_live_mut(id, "custom layout remains live")
                    .set_baseline_metrics(alphabetic, ideographic);
                Ok((size, offsets))
            }
            CustomLayoutDelegate::ChildSized(layout) => {
                let Some(&child) = children.first() else {
                    self.set_layout_overflow(id, false);
                    self.render_live_mut(id, "child-sized layout remains live")
                        .baseline = None;
                    let (size, _) =
                        self.call_preview_layout(|| layout.layout(constraints, Size::ZERO))?;
                    return Ok((constraints.constrain(size), ChildOffsets::default()));
                };
                self.layout_render(child, constraints)?;
                let child_size = self
                    .render_live(child, "retained render must remain live")
                    .size;
                let (size, offset) =
                    self.call_preview_layout(|| layout.layout(constraints, child_size))?;
                let size = constraints.constrain(size);
                if layout.reflows() && size != child_size {
                    // The parent's input was the natural first pass, not
                    // the final forced size retained on this child.
                    self.note_measured(child);
                    self.layout_render(child, Constraints::tight(size))?;
                    self.set_layout_overflow(id, false);
                } else {
                    self.set_layout_overflow(
                        id,
                        layout.overflow_clip().is_some()
                            && (child_size.width > size.width || child_size.height > size.height),
                    );
                }
                let baseline = self
                    .render_live(child, "laid-out child remains live")
                    .baseline
                    .map(|local| local + offset.y);
                self.render_live_mut(id, "child-sized layout remains live")
                    .baseline = baseline;
                Ok((size, ChildOffsets::One(offset)))
            }
            CustomLayoutDelegate::Multi(delegate) => {
                let delegate = delegate.get();
                let size = constraints
                    .constrain(self.call_preview_layout(|| delegate.get_size(constraints))?);
                let mut ids = HashMap::with_capacity(children.len());
                for (index, &child) in children.iter().enumerate() {
                    let render = self.parent_data_render(child, constraints)?;
                    let RenderKind::LayoutId { id } = self
                        .render_live(render, "retained render must remain live")
                        .object
                        .kind()
                    else {
                        return Err(TreeError::InvalidWidgetConfiguration {
                            widget: "CustomMultiChildLayout",
                            reason: format!("child at position {index} has no LayoutId"),
                        });
                    };
                    if ids.insert(id.clone(), index).is_some() {
                        return Err(TreeError::InvalidWidgetConfiguration {
                            widget: "CustomMultiChildLayout",
                            reason: format!("LayoutId {id:?} is assigned to multiple children"),
                        });
                    }
                }
                let mut error = None;
                let offsets = crate::custom_layout::perform_multi_child_layout(
                    delegate,
                    size,
                    &ids,
                    children.len(),
                    &mut |index, child_constraints| {
                        let child = children[index];
                        match self.layout_render(child, child_constraints) {
                            Ok(()) => {
                                self.render_live(child, "retained render must remain live")
                                    .size
                            }
                            Err(failure) => {
                                error.get_or_insert(failure);
                                Size::ZERO
                            }
                        }
                    },
                );
                if let Some(error) = error {
                    return Err(error);
                }
                let offsets = offsets.map_err(|missing| TreeError::InvalidWidgetConfiguration {
                    widget: "CustomMultiChildLayout",
                    reason: format!(
                        "delegate did not lay out {} child slot(s): {missing:?}",
                        missing.len()
                    ),
                })?;
                Ok((size, offsets.into_iter().collect()))
            }
            CustomLayoutDelegate::Slotted(layout) => {
                let mut child_error = None;
                let result = Self::run_preview_layout_callback(self.preview_layout_active, || {
                    layout.perform(constraints, children.len(), &mut |index, limits| {
                        let child = children[index];
                        if let Err(error) = self.layout_render(child, limits) {
                            child_error.get_or_insert(error);
                            return Size::ZERO;
                        }
                        self.render_live(child, "slotted child remains live").size
                    })
                })?;
                if let Some(error) = child_error {
                    return Err(error);
                }
                let (size, offsets) =
                    result.map_err(|index| TreeError::InvalidWidgetConfiguration {
                        widget: "SlottedRenderObjectWidget",
                        reason: format!(
                            "layout did not measure its mounted child at index {index}"
                        ),
                    })?;
                Ok((size, offsets.into_iter().collect()))
            }
            CustomLayoutDelegate::RenderBox(cell) => {
                self.layout_render_box(id, cell, children, constraints)
            }
            CustomLayoutDelegate::Flow(delegate) => {
                let delegate = delegate.get();
                let size = constraints
                    .constrain(self.call_preview_layout(|| delegate.get_size(constraints))?);
                for (index, &child) in children.iter().enumerate() {
                    self.layout_render(
                        child,
                        self.call_preview_layout(|| {
                            delegate.get_constraints_for_child(index, constraints)
                        })?,
                    )?;
                }
                // Child constraints are resolved here, but the paint
                // delegate (and hit order) is committed only at paint time.
                self.mark_render_paint(id);
                Ok((size, children.iter().map(|_| Offset::ZERO).collect()))
            }
        }
    }

    pub(in crate::tree) fn paint_flow(&mut self, id: RenderObjectId) {
        let node = self.render_live(id, "flow render must remain live");
        let RenderKind::CustomLayout {
            delegate: CustomLayoutDelegate::Flow(delegate),
        } = node.object.kind()
        else {
            return;
        };
        let children = node.children.clone();
        let sizes = children
            .iter()
            .map(|&child| self.render_live(child, "flow child must remain live").size)
            .collect::<Vec<_>>();
        let mut context = crate::custom_layout::FlowPaintingContext::new(node.size, &sizes);
        delegate.get().paint_children(&mut context);
        let painted = context.into_painted();
        let (painted, ordered) = match painted {
            Ok(operations) => operations,
            Err(error) => {
                use crate::FlowPaintError;
                use incular_core::{ErrorDescription, FlutterError, FlutterErrorDetails};
                let delegate_name = delegate.type_name();
                let message = match error {
                    FlowPaintError::AlreadyPainted(index) => format!(
                        "Cannot call paintChild twice for the same child.\nThe flow delegate {delegate_name} attempted to paint child {index} multiple times."
                    ),
                    FlowPaintError::IndexOutOfRange(index) => format!(
                        "Cannot paint a child outside the Flow child list.\nThe flow delegate {delegate_name} attempted to paint child {index}."
                    ),
                };
                let details = FlutterErrorDetails::from_flutter_error(FlutterError::new(message))
                    .library("rendering library")
                    .context(ErrorDescription::new("while painting a Flow"));
                FlutterError::report_error(&details);
                // No paint calls from the failing pass have been committed.
                return;
            }
        };
        for (&child, painted) in children.iter().zip(painted) {
            self.apply_flow_slot(child, painted);
        }
        self.sync_flow_paint_order(
            id,
            ordered.into_iter().map(|index| children[index]).collect(),
        );
    }

    fn sync_flow_paint_order(&mut self, id: RenderObjectId, next: Vec<RenderObjectId>) {
        let node = self.render_live(id, "flow render must remain live");
        if node.flow_paint_order() == Some(next.as_slice()) {
            return;
        }
        let mut layers = next
            .iter()
            .map(|child| {
                self.render_live(*child, "flow child must remain live")
                    .object
                    .layers
                    .root
            })
            .collect();
        let kind = node.object.shared_kind();
        let surface = node.object.layers.clone();
        if let crate::render_object::RenderFeatureState::Flow(order) = &mut self
            .render_live_mut(id, "flow render must remain live")
            .object
            .feature
        {
            order.children = next;
        }
        surface.set_render_children(&mut self.compositor, &kind, &mut layers, None);
        self.mark_render_semantics(id, SemanticsDirty::Subtree);
    }

    /// Writes a flow child's paint call into its slot and pushes the new
    /// transform and opacity to the compositor.
    fn apply_flow_slot(&mut self, child: RenderObjectId, painted: Option<(CoreTransform, f32)>) {
        let RenderKind::Transform {
            slot: Some(slot), ..
        } = self
            .render_live(child, "retained render must remain live")
            .object
            .kind()
        else {
            return;
        };
        let slot = slot.clone();
        let was_painted = slot.painted();
        slot.set(painted);
        let (content, opacity_child) = {
            let node = self.render_live(child, "retained render must remain live");
            (node.object.layers.content(), node.children.first().copied())
        };
        if let (Some(content), Some(transform)) = (content, self.content_transform(child))
            && self.compositor.update_transform(content, transform)
        {
            let kind = self
                .render_live(child, "flow slot remains live")
                .object
                .shared_kind();
            self.resume_geometry_paint(child, &kind);
        }
        if let Some(opacity_child) = opacity_child {
            // The delegate provides its alpha during paint. A visible
            // layer must be restored in this pass, not the next tick.
            self.update_render_opacity(opacity_child, slot.opacity().opacity());
        }
        self.mark_render_semantics(child, SemanticsDirty::Bounds);
        if was_painted != slot.painted() {
            self.mark_render_paint(child);
        }
    }
}
