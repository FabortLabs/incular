//! The same two-pass flex allocation serves live and speculative layout.

use super::*;
use incular_layout::{ChildLayout, Flex, FlexChild};

pub(super) fn flex_axis_limits(axis: Axis, constraints: Constraints) -> (f32, f32) {
    if axis.is_horizontal() {
        (constraints.max_width(), constraints.max_height())
    } else {
        (constraints.max_height(), constraints.max_width())
    }
}

pub(super) fn invalid_unbounded_flex(
    flex: &Flex,
    main_max: f32,
    metadata: &[(u32, FlexFit)],
) -> Option<usize> {
    (cfg!(debug_assertions) && !main_max.is_finite())
        .then(|| {
            metadata.iter().position(|(factor, fit)| {
                *factor > 0 && (flex.main_axis_size == MainAxisSize::Max || *fit == FlexFit::Tight)
            })
        })
        .flatten()
}

/// The Flutter main-axis intrinsic budget: every flexible item must
/// receive at least its own intrinsic contribution at the largest
/// contribution-per-flex-unit in this run.
pub(super) struct MainIntrinsicFlex {
    fixed: f64,
    units: u64,
    largest_fraction: f64,
}

impl MainIntrinsicFlex {
    pub(super) fn new(spacing: f32, child_count: usize) -> Self {
        Self {
            fixed: f64::from(spacing) * child_count.saturating_sub(1) as f64,
            units: 0,
            largest_fraction: 0.,
        }
    }

    pub(super) fn add(&mut self, contribution: f32, factor: u32) {
        if factor == 0 {
            self.fixed += f64::from(contribution);
        } else {
            self.units += u64::from(factor);
            self.largest_fraction = self
                .largest_fraction
                .max(f64::from(contribution) / f64::from(factor));
        }
    }

    pub(super) fn extent(&self) -> f32 {
        (self.fixed + self.largest_fraction * self.units as f64) as f32
    }
}

impl WidgetTree {
    pub(super) fn flex_child_metadata(&self, mut id: RenderObjectId) -> (u32, FlexFit) {
        loop {
            let node = self.render_live(id, "flex child must remain live");
            if let RenderKind::Flexible { flex, fit, .. } = node.object.kind() {
                return (*flex, *fit);
            }
            if !self.forwards_container_parent_data(id) {
                return (0, FlexFit::Loose);
            }
            // Dry queries never execute a builder. Static scopes can expose
            // metadata before mounting their output; otherwise use the live
            // child last produced by an ordinary unconstrained builder.
            if let Some(element) = self.element_for_render(id) {
                let mut widget = &self
                    .element_live(element, "flex child element remains live")
                    .widget;
                while let WidgetKind::LayoutBuilder {
                    constraint_dependent: false,
                    static_child: Some(child),
                    ..
                } = widget.kind()
                {
                    widget = child;
                }
                match widget.kind() {
                    WidgetKind::Flexible { flex, fit, .. } => return (*flex, *fit),
                    WidgetKind::LayoutBuilder {
                        constraint_dependent: false,
                        ..
                    }
                    | WidgetKind::AnimationTicker { .. } => {}
                    _ => return (0, FlexFit::Loose),
                }
            }
            let [child] = node.children.as_slice() else {
                return (0, FlexFit::Loose);
            };
            id = *child;
        }
    }
}

/// Buffers one flex layout reuses across frames. Nested flexes each take
/// their own from [`WidgetTree`]'s pool, so steady-state layout of a flex
/// allocates only its offsets.
#[derive(Default)]
pub(in crate::tree) struct FlexScratch {
    pub(in crate::tree) metadata: Vec<(u32, FlexFit)>,
    pub(in crate::tree) measured: Vec<FlexChild>,
    pub(in crate::tree) placed: Vec<ChildLayout>,
}

pub(super) fn measure_flex_children<E>(
    constraints: Constraints,
    flex: &Flex,
    metadata: &[(u32, FlexFit)],
    measured: &mut Vec<FlexChild>,
    mut measure: impl FnMut(usize, Constraints) -> Result<(Size, Option<f32>), E>,
) -> Result<f64, E> {
    let (main_max, cross_max) = flex_axis_limits(flex.direction, constraints);
    let cross_min = if matches!(flex.cross_axis_alignment, CrossAxisAlignment::Stretch)
        && cross_max.is_finite()
    {
        cross_max
    } else {
        0.
    };
    let bounds = |main_min, main_max| match flex.direction {
        Axis::Horizontal => Constraints::new(main_min, main_max, cross_min, cross_max),
        Axis::Vertical => Constraints::new(cross_min, cross_max, main_min, main_max),
    };
    let non_flex = bounds(0., f32::INFINITY);
    let mut fixed = f64::from(flex.spacing.max(0.)) * metadata.len().saturating_sub(1) as f64;
    let mut units = 0_u64;
    measured.clear();
    measured.reserve(metadata.len());
    let child = |size, baseline| FlexChild {
        size,
        baseline,
        ..FlexChild::new(size)
    };
    for (index, (factor, _)) in metadata.iter().copied().enumerate() {
        if factor != 0 && main_max.is_finite() {
            units += u64::from(factor);
            measured.push(FlexChild::new(Size::ZERO));
        } else {
            let (size, baseline) = measure(index, non_flex)?;
            fixed += f64::from(flex.direction.main_extent(size));
            measured.push(child(size, baseline));
        }
    }
    if units != 0 {
        let share = (f64::from(main_max) - fixed).max(0.) / units as f64;
        for (index, (factor, fit)) in metadata.iter().copied().enumerate() {
            if factor != 0 {
                let allocated = (share * f64::from(factor)) as f32;
                let minimum = if fit == FlexFit::Tight { allocated } else { 0. };
                let (size, baseline) = measure(index, bounds(minimum, allocated))?;
                // Measured size already carries the flexible share chosen by
                // its child. Placement must not allocate the share again.
                measured[index] = child(size, baseline);
            }
        }
    }
    Ok(fixed)
}

pub(super) fn positioned_flex_baseline(direction: Axis, children: &[ChildLayout]) -> Option<f32> {
    let mut baselines = children
        .iter()
        .filter_map(|child| child.baseline.map(|baseline| child.offset.y + baseline));
    match direction {
        Axis::Horizontal => baselines.reduce(f32::min),
        Axis::Vertical => baselines.next(),
    }
}

impl WidgetTree {
    pub(super) fn dry_flex_intrinsic_extent(
        &self,
        children: &[RenderObjectId],
        flex: &Flex,
        text_baseline: Option<incular_text::TextBaseline>,
        axis: Axis,
        kind: super::intrinsics::IntrinsicKind,
        extent: f32,
    ) -> Option<f32> {
        use super::intrinsics::IntrinsicKind;
        if flex.direction == axis {
            let mut budget = MainIntrinsicFlex::new(flex.spacing, children.len());
            for &child in children {
                let (factor, _) = self.flex_child_metadata(child);
                let contribution = with_recursive_tree_stack(|| {
                    self.dry_intrinsic_extent(child, axis, kind, extent)
                })?;
                budget.add(contribution, factor);
            }
            return Some(budget.extent());
        }

        let constraints = if flex.direction.is_horizontal() {
            Constraints::at_most(extent, f32::INFINITY)
        } else {
            Constraints::at_most(f32::INFINITY, extent)
        };
        let metadata = children
            .iter()
            .map(|&id| self.flex_child_metadata(id))
            .collect::<Vec<_>>();
        let baseline_aligned = flex.direction.is_horizontal()
            && flex.cross_axis_alignment == CrossAxisAlignment::Baseline;
        let mut measured = Vec::new();
        measure_flex_children(
            constraints,
            flex,
            &metadata,
            &mut measured,
            |index, bounds| {
                let child = children[index];
                with_recursive_tree_stack(|| {
                    let (allocated, _) = flex_axis_limits(flex.direction, bounds);
                    let main = if allocated.is_finite() {
                        allocated
                    } else {
                        self.dry_intrinsic_extent(
                            child,
                            flex.direction,
                            IntrinsicKind::Max,
                            f32::INFINITY,
                        )
                        .ok_or(())?
                    };
                    let cross = self
                        .dry_intrinsic_extent(child, axis, kind, main)
                        .ok_or(())?;
                    let size = if flex.direction.is_horizontal() {
                        Size::maybe_new(main, cross)
                    } else {
                        Size::maybe_new(cross, main)
                    }
                    .ok_or(())?;
                    let baseline = if baseline_aligned {
                        self.dry_size_and_selected_baseline(
                            child,
                            bounds,
                            Some(text_baseline.unwrap_or_default()),
                        )
                        .ok_or(())?
                        .1
                    } else {
                        None
                    };
                    Ok::<_, ()>((size, baseline))
                })
            },
        )
        .ok()?;
        Some(
            flex.direction
                .cross_extent(incular_layout::layout_flex(constraints, &measured, flex).size),
        )
    }

    pub(super) fn dry_flex_metrics(
        &self,
        children: &[RenderObjectId],
        flex: &Flex,
        text_baseline: Option<incular_text::TextBaseline>,
        constraints: Constraints,
        requested_baseline: Option<incular_text::TextBaseline>,
    ) -> Option<(Size, Option<f32>)> {
        let metadata = children
            .iter()
            .map(|&id| self.flex_child_metadata(id))
            .collect::<Vec<_>>();
        let (main_max, _) = flex_axis_limits(flex.direction, constraints);
        if invalid_unbounded_flex(flex, main_max, &metadata).is_some() {
            return None;
        }
        // Flutter reports the configured alignment offset for a
        // baseline-aligned row, regardless of the dry query's policy.
        let policy = if flex.direction.is_horizontal()
            && flex.cross_axis_alignment == CrossAxisAlignment::Baseline
        {
            Some(text_baseline.unwrap_or_default())
        } else {
            requested_baseline
        };
        let mut measured = Vec::new();
        measure_flex_children(
            constraints,
            flex,
            &metadata,
            &mut measured,
            |index, bounds| {
                let child = children[index];
                with_recursive_tree_stack(|| {
                    self.dry_size_and_selected_baseline(child, bounds, policy)
                })
                .ok_or(())
            },
        )
        .ok()?;
        let positioned = incular_layout::layout_flex(constraints, &measured, flex);
        let baseline = if requested_baseline.is_some() {
            positioned_flex_baseline(flex.direction, &positioned.children)
        } else {
            None
        };
        Some((positioned.size, baseline))
    }
}
