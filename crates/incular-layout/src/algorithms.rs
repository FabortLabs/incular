//! Deterministic layout algorithms over measured child sizes.
//!
//! The functions in this module do not know what a child widget is. A caller
//! supplies a `Size` (and, where relevant, flex/position metadata), receives a
//! [`LayoutResult`], and applies the returned offsets to its own tree.

use crate::{
    Align, Alignment, AspectRatio, Axis, Constraints, CrossAxisAlignment, EdgeInsets, Flex,
    FlexFit, MainAxisAlignment, MainAxisSize, Positioned, Stack, StackFit, Table,
    TableCellVerticalAlignment, TableColumnWidth, TextDirection, VerticalDirection, Wrap,
    WrapAlignment, WrapCrossAlignment,
};
use crate::{ChildLayout, LayoutResult, Offset, Size};
use incular_core::{finite_non_negative, finite_or_zero};
use std::borrow::Borrow;

/// Measured child input for [`layout_flex`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlexChild {
    pub size: Size,
    pub flex: u32,
    pub fit: FlexFit,
    pub baseline: Option<f32>,
}

impl FlexChild {
    #[must_use]
    pub const fn new(size: Size) -> Self {
        Self {
            size,
            flex: 0,
            fit: FlexFit::Loose,
            baseline: None,
        }
    }

    #[must_use]
    pub const fn flexible(size: Size, flex: u32, fit: FlexFit) -> Self {
        Self {
            size,
            flex,
            fit,
            baseline: None,
        }
    }

    #[must_use]
    pub const fn expanded(size: Size, flex: u32) -> Self {
        Self::flexible(size, flex, FlexFit::Tight)
    }

    #[must_use]
    pub const fn with_baseline(mut self, baseline: f32) -> Self {
        self.baseline = Some(baseline);
        self
    }
}

impl From<Size> for FlexChild {
    fn from(size: Size) -> Self {
        Self::new(size)
    }
}

/// Optional baseline metadata for a child accepted by alignment algorithms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlignmentChild {
    pub size: Size,
    pub baseline: Option<f32>,
}

impl AlignmentChild {
    #[must_use]
    pub const fn new(size: Size) -> Self {
        Self {
            size,
            baseline: None,
        }
    }

    #[must_use]
    pub const fn with_baseline(mut self, baseline: f32) -> Self {
        self.baseline = Some(baseline);
        self
    }
}

impl From<Size> for AlignmentChild {
    fn from(size: Size) -> Self {
        Self::new(size)
    }
}

/// Child metadata used by [`layout_baseline`].
pub type BaselineChild = AlignmentChild;

/// A positioned or non-positioned stack child.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StackChild {
    pub size: Size,
    pub position: StackPosition,
    pub baseline: Option<f32>,
}

impl StackChild {
    #[must_use]
    pub const fn new(size: Size) -> Self {
        Self {
            size,
            position: StackPosition::NonPositioned,
            baseline: None,
        }
    }

    #[must_use]
    pub const fn positioned(size: Size, position: Positioned) -> Self {
        Self {
            size,
            position: StackPosition::Positioned(position),
            baseline: None,
        }
    }

    #[must_use]
    pub const fn with_baseline(mut self, baseline: f32) -> Self {
        self.baseline = Some(baseline);
        self
    }
}

impl From<Size> for StackChild {
    fn from(size: Size) -> Self {
        Self::new(size)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StackPosition {
    NonPositioned,
    Positioned(Positioned),
}

impl StackPosition {
    #[must_use]
    pub const fn is_positioned(self) -> bool {
        match self {
            Self::NonPositioned => false,
            Self::Positioned(position) => position.is_positioned(),
        }
    }
}

/// Measured child input for [`layout_wrap`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WrapChild {
    pub size: Size,
    pub baseline: Option<f32>,
}

impl WrapChild {
    #[must_use]
    pub const fn new(size: Size) -> Self {
        Self {
            size,
            baseline: None,
        }
    }
}

impl From<Size> for WrapChild {
    fn from(size: Size) -> Self {
        Self::new(size)
    }
}

/// Measured child input for [`layout_table`]. Children are consumed in
/// row-major order; a table descriptor determines the number of columns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableChild {
    pub size: Size,
    pub baseline: Option<f32>,
    pub vertical_alignment: Option<TableCellVerticalAlignment>,
}

impl TableChild {
    #[must_use]
    pub const fn new(size: Size) -> Self {
        Self {
            size,
            baseline: None,
            vertical_alignment: None,
        }
    }
    /// Overrides that cell's table-wide default.
    #[must_use]
    pub const fn with_vertical_alignment(mut self, alignment: TableCellVerticalAlignment) -> Self {
        self.vertical_alignment = Some(alignment);
        self
    }
}

impl From<Size> for TableChild {
    fn from(size: Size) -> Self {
        Self::new(size)
    }
}

/// Layouts a flex line using Flutter-style flex, alignment, and spacing
/// semantics. The child order is preserved in the result, including when the
/// main axis is reversed by text/vertical direction.
#[must_use]
pub fn layout_flex<C>(constraints: Constraints, children: &[FlexChild], config: C) -> LayoutResult
where
    C: Borrow<Flex>,
{
    let mut placed = Vec::new();
    let size = layout_flex_into(constraints, children, config, &mut placed);
    LayoutResult::new(size, placed)
}

/// [`layout_flex`] into `placed`, which it clears first: the children's
/// layouts in child order. Returns the line's size. Retained layout calls
/// this on every flex with a reused buffer, so it does not allocate.
pub fn layout_flex_into<C>(
    constraints: Constraints,
    children: &[FlexChild],
    config: C,
    placed: &mut Vec<ChildLayout>,
) -> Size
where
    C: Borrow<Flex>,
{
    let config = config.borrow();
    let direction = config.direction;
    let spacing = finite_non_negative(config.spacing);
    let child_count = children.len();
    let fixed_main: f32 = children
        .iter()
        .filter(|child| child.flex == 0)
        .map(|child| direction.main_extent(child.size))
        .sum();
    let fixed_with_spacing = fixed_main + spacing * child_count.saturating_sub(1) as f32;
    let max_main = main_max(constraints, direction);
    let min_main = main_min(constraints, direction);
    // Flutter allocates bounded free space before it decides whether
    // the line itself shrink-wraps. MainAxisSize::Min uses the same
    // share ceiling as Max, then sizes to the children actually laid out.
    let target_main = if max_main.is_finite() {
        max_main
    } else {
        fixed_with_spacing.max(min_main)
    };
    let flex_units: u32 = children
        .iter()
        .filter(|child| child.flex > 0)
        .map(|child| child.flex)
        .sum();
    let free_for_flex = (target_main - fixed_with_spacing).max(0.0);

    // Recomputed per use instead of materialized: it is a few flops per child.
    let child_size = |child: &FlexChild| {
        let main = if child.flex == 0 || flex_units == 0 {
            direction.main_extent(child.size)
        } else {
            let share = free_for_flex * child.flex as f32 / flex_units as f32;
            match child.fit {
                FlexFit::Tight => share,
                FlexFit::Loose => direction.main_extent(child.size).min(share),
            }
        };
        let cross = direction.cross_extent(child.size);
        (main.max(0.0), cross.max(0.0))
    };
    let child_sizes = || children.iter().map(child_size);

    // A loose flex line is content-sized; a max-sized line is constrained by
    // the incoming maximum. In both cases the final value remains valid.
    let used_main: f32 = child_sizes().map(|(main, _)| main).sum::<f32>()
        + spacing * child_count.saturating_sub(1) as f32;
    let line_main = if matches!(config.main_axis_size, MainAxisSize::Max) && max_main.is_finite() {
        max_main
    } else {
        used_main.max(min_main).min(max_main)
    };
    // Baseline alignment applies only to a horizontal axis; a vertical baseline
    // has no baseline offset and places children at 0.0 (flex.dart
    // `RenderFlex._isBaselineAligned`).
    let baseline_aligned = matches!(config.cross_axis_alignment, CrossAxisAlignment::Baseline)
        && matches!(direction, Axis::Horizontal);
    // Baseline-aligned children share the highest ascent; the line's cross
    // extent is at least the highest ascent plus the deepest descent
    // (flex.dart `_AscentDescent`).
    let ascent_descent = if baseline_aligned {
        children
            .iter()
            .zip(child_sizes())
            .filter_map(|(child, (_, cross))| {
                child.baseline.map(|baseline| (baseline, cross - baseline))
            })
            .reduce(|(ascent, descent), (other_ascent, other_descent)| {
                (ascent.max(other_ascent), descent.max(other_descent))
            })
    } else {
        None
    };
    let mut natural_cross = child_sizes().map(|(_, cross)| cross).fold(0.0, f32::max);
    if let Some((ascent, descent)) = ascent_descent {
        natural_cross = natural_cross.max(ascent + descent);
    }
    let line_cross = cross_constrain(
        constraints,
        direction,
        if matches!(config.cross_axis_alignment, CrossAxisAlignment::Stretch)
            && cross_max(constraints, direction).is_finite()
        {
            cross_max(constraints, direction)
        } else {
            natural_cross
        },
    );

    let reverse = match direction {
        Axis::Horizontal => matches!(config.text_direction, TextDirection::Rtl),
        Axis::Vertical => matches!(config.vertical_direction, VerticalDirection::Up),
    };
    let flip_cross = match direction {
        Axis::Horizontal => matches!(config.vertical_direction, VerticalDirection::Up),
        Axis::Vertical => matches!(config.text_direction, TextDirection::Rtl),
    };
    let remaining = (line_main - used_main).max(0.0);
    let (leading, extra_gap) =
        main_distribution(config.main_axis_alignment, remaining, child_count, reverse);
    placed.clear();
    placed.resize(child_count, ChildLayout::default());
    let offsets = placed;
    let mut cursor = leading;

    for visual_index in 0..child_count {
        let index = if reverse {
            child_count - 1 - visual_index
        } else {
            visual_index
        };
        let (main, natural_cross) = child_size(&children[index]);
        let mut child_cross = natural_cross;
        let free_cross = line_cross - child_cross;
        // Mirrors flex.dart `CrossAxisAlignment._getChildCrossAxisOffset`: a
        // flipped cross axis swaps start and end, and baseline offsets are
        // measured from the shared ascent.
        let cross_offset = match config.cross_axis_alignment {
            CrossAxisAlignment::Start => {
                if flip_cross {
                    free_cross
                } else {
                    0.0
                }
            }
            CrossAxisAlignment::End => {
                if flip_cross {
                    0.0
                } else {
                    free_cross
                }
            }
            CrossAxisAlignment::Center => free_cross * 0.5,
            CrossAxisAlignment::Stretch => {
                child_cross = line_cross;
                0.0
            }
            CrossAxisAlignment::Baseline => match (ascent_descent, children[index].baseline) {
                // Children without a baseline stay at the top edge.
                (Some((ascent, _)), Some(baseline)) if baseline_aligned => ascent - baseline,
                _ => 0.0,
            },
        };
        let child_size = direction.size(main, child_cross);
        offsets[index] = ChildLayout::new(direction.offset(cursor, cross_offset), child_size)
            .with_optional_baseline(children[index].baseline);
        cursor += main + spacing + extra_gap;
    }

    direction.size(line_main, line_cross)
}

/// Positions a measured child according to an [`Align`] descriptor.
#[must_use]
pub fn layout_align<C>(constraints: Constraints, child: AlignmentChild, config: C) -> LayoutResult
where
    C: Borrow<Align>,
{
    let (size, offset) = align_child(constraints, child.size, config);
    LayoutResult::new(
        size,
        vec![ChildLayout::new(offset, child.size).with_optional_baseline(child.baseline)],
    )
}

/// Returns the size [`layout_align`] chooses and the child's offset in it,
/// without building a [`LayoutResult`]. Retained layout calls this on every
/// aligned node, so it avoids the result's child vector.
#[must_use]
pub fn align_child<C>(constraints: Constraints, child: Size, config: C) -> (Size, Offset)
where
    C: Borrow<Align>,
{
    let config = config.borrow();
    let width = config
        .width_factor
        .and_then(|factor| finite_factor(factor).and_then(|factor| safe_mul(child.width, factor)))
        .unwrap_or_else(|| {
            if constraints.is_width_bounded() {
                constraints.max_width()
            } else {
                child.width
            }
        });
    let height = config
        .height_factor
        .and_then(|factor| finite_factor(factor).and_then(|factor| safe_mul(child.height, factor)))
        .unwrap_or_else(|| {
            if constraints.is_height_bounded() {
                constraints.max_height()
            } else {
                child.height
            }
        });
    let size = constraints.constrain(Size::new(width.max(0.0), height.max(0.0)));
    (size, config.alignment.within(size, child))
}

/// Centers a measured child in the incoming constraints.
#[must_use]
pub fn layout_center(constraints: Constraints, child: AlignmentChild) -> LayoutResult {
    layout_align(constraints, child, Align::new(Alignment::CENTER))
}

/// Adds physical padding around a measured child.
#[must_use]
pub fn layout_padding<I>(constraints: Constraints, child: Size, insets: I) -> LayoutResult
where
    I: Borrow<EdgeInsets>,
{
    let insets = insets.borrow().normalized();
    let desired = Size::new(
        safe_add(child.width, insets.horizontal()),
        safe_add(child.height, insets.vertical()),
    );
    let size = constraints.constrain(desired);
    let offset = Offset::new(
        insets.left.min((size.width - child.width).max(0.0)),
        insets.top.min((size.height - child.height).max(0.0)),
    );
    LayoutResult::new(size, vec![ChildLayout::new(offset, child)])
}

/// Applies optional width/height sizing while preserving the measured child.
#[must_use]
pub fn layout_sized_box<S>(constraints: Constraints, child: Size, config: S) -> LayoutResult
where
    S: Borrow<crate::SizedBox>,
{
    let config = config.borrow();
    let width = config
        .width
        .filter(|value| value.is_finite())
        .unwrap_or(child.width)
        .max(0.0);
    let height = config
        .height
        .filter(|value| value.is_finite())
        .unwrap_or(child.height)
        .max(0.0);
    let size = constraints.constrain(Size::new(width, height));
    LayoutResult::new(size, vec![ChildLayout::new(Offset::ZERO, child)])
}

/// Intersects a parent constraint with an additional `ConstrainedBox` range.
#[must_use]
pub fn layout_constrained_box<C>(constraints: Constraints, child: Size, config: C) -> LayoutResult
where
    C: Borrow<crate::ConstrainedBox>,
{
    let effective = enforce_constraints(constraints, config.borrow().constraints);
    let size = effective.constrain(child);
    LayoutResult::new(size, vec![ChildLayout::new(Offset::ZERO, child)])
}

/// Lays out a child with unconstrained axes, then places it within the parent.
#[must_use]
pub fn layout_unconstrained_box<C>(constraints: Constraints, child: Size, config: C) -> LayoutResult
where
    C: Borrow<crate::UnconstrainedBox>,
{
    let config = config.borrow();
    let loosened = match config.constrained_axis {
        None => Constraints::unbounded(),
        Some(Axis::Horizontal) => Constraints::new(
            constraints.min_width(),
            constraints.max_width(),
            0.0,
            constraints.max_height(),
        ),
        Some(Axis::Vertical) => Constraints::new(
            0.0,
            constraints.max_width(),
            constraints.min_height(),
            constraints.max_height(),
        ),
    };
    let child = loosened.constrain(child);
    let size = constraints.constrain(child);
    LayoutResult::new(
        size,
        vec![ChildLayout::new(
            config.alignment.within(size, child),
            child,
        )],
    )
}

/// Rounds one intrinsic extent up to a multiple of `step`.
///
/// A step is usable only when it is finite and strictly positive; anything
/// else (zero, negative, non-finite) leaves the extent unchanged, as does a
/// non-finite extent. The quotient runs in `f64` so very small steps and
/// large extents divide exactly; a result outside representable layout
/// bounds saturates to `f32::MAX`, following the same policy as the
/// crate's saturating addition. Rounding uses `ceil` and the result is
/// floored at zero, so an intrinsic size never shrinks below what the
/// child measured and never goes negative.
#[must_use]
pub fn round_intrinsic_step(extent: f32, step: Option<f32>) -> f32 {
    let Some(step) = step else {
        return extent;
    };
    if !step.is_finite() || step <= 0.0 || !extent.is_finite() {
        return extent;
    }
    let rounded = (f64::from(extent) / f64::from(step)).ceil() * f64::from(step);
    if rounded.is_nan() {
        return extent;
    }
    (rounded.min(f64::from(f32::MAX)) as f32).max(0.0)
}

/// Sizes a render aspect-ratio box in the same width-first order as Flutter.
/// Returns no size if neither axis has a finite maximum.
#[must_use]
pub fn aspect_ratio_size(constraints: Constraints, config: AspectRatio) -> Option<Size> {
    if !constraints.is_width_bounded() && !constraints.is_height_bounded() {
        return None;
    }
    if constraints.min_width() == constraints.max_width()
        && constraints.min_height() == constraints.max_height()
    {
        return Some(constraints.smallest());
    }
    let [min_width, max_width, min_height, max_height] = [
        constraints.min_width(),
        constraints.max_width(),
        constraints.min_height(),
        constraints.max_height(),
    ]
    .map(f64::from);
    let ratio = f64::from(config.effective_ratio());
    let (mut width, mut height) = if max_width.is_finite() {
        (max_width, max_width / ratio)
    } else {
        (max_height * ratio, max_height)
    };
    if width > max_width {
        width = max_width;
        height = width / ratio;
    }
    if height > max_height {
        height = max_height;
        width = height * ratio;
    }
    if width < min_width {
        width = min_width;
        height = width / ratio;
    }
    if height < min_height {
        height = min_height;
        width = height * ratio;
    }
    let extent = |value: f64| value.min(f64::from(f32::MAX)) as f32;
    Some(constraints.constrain(Size::new(extent(width), extent(height))))
}

/// Fits a premeasured child to an aspect ratio. Without any finite parent
/// bound this lower-level helper uses the given child as an explicit scale;
/// the render widget instead diagnoses the ambiguous constraints.
#[must_use]
pub fn layout_aspect_ratio<A>(constraints: Constraints, child: Size, config: A) -> LayoutResult
where
    A: Borrow<AspectRatio>,
{
    let config = *config.borrow();
    let size = aspect_ratio_size(constraints, config).unwrap_or_else(|| {
        let ratio = config.effective_ratio();
        let wanted = if child.height > 0. {
            Size::new(
                safe_mul(child.height, ratio).unwrap_or(child.width),
                child.height,
            )
        } else {
            let width = child.width.max(0.);
            Size::new(width, width / ratio)
        };
        constraints.constrain(if wanted.width.is_finite() && wanted.height.is_finite() {
            wanted
        } else {
            child
        })
    });
    LayoutResult::new(size, vec![ChildLayout::new(Offset::ZERO, child)])
}

/// Sizes a box as a fraction of its parent's available bounded dimensions.
#[must_use]
pub fn layout_fractionally_sized<F>(
    constraints: Constraints,
    child: Size,
    config: F,
) -> LayoutResult
where
    F: Borrow<crate::FractionallySizedBox>,
{
    let config = config.borrow();
    let width = config
        .width_factor
        .and_then(finite_factor)
        .map(|factor| constraints.max_width() * factor)
        .filter(|value| value.is_finite())
        .unwrap_or(child.width);
    let height = config
        .height_factor
        .and_then(finite_factor)
        .map(|factor| constraints.max_height() * factor)
        .filter(|value| value.is_finite())
        .unwrap_or(child.height);
    let size = constraints.constrain(Size::new(width.max(0.0), height.max(0.0)));
    LayoutResult::new(
        size,
        vec![ChildLayout::new(
            config.alignment.within(size, child),
            child,
        )],
    )
}

/// Places a measured child at a requested baseline.
#[must_use]
pub fn layout_baseline(
    constraints: Constraints,
    child: BaselineChild,
    baseline: f32,
) -> LayoutResult {
    let target = finite_or_zero(baseline);
    let child_baseline = child.baseline.unwrap_or(child.size.height);
    // Baseline may place a child above the box. Only the resulting box
    // extent is constrained; clamping the offset changes the baseline.
    let offset_y = (target - child_baseline).clamp(-f32::MAX, f32::MAX);
    let desired = Size::new(
        child.size.width,
        safe_add(child.size.height, offset_y).max(0.0),
    );
    let size = constraints.constrain(desired);
    LayoutResult::new(
        size,
        vec![
            ChildLayout::new(Offset::new(0.0, offset_y), child.size)
                .with_optional_baseline(child.baseline),
        ],
    )
}

/// Lays out a stack with non-positioned children defining its intrinsic size
/// and positioned children resolved against the resulting box.
#[must_use]
pub fn layout_stack<S>(constraints: Constraints, children: &[StackChild], config: S) -> LayoutResult
where
    S: Borrow<Stack>,
{
    let config = config.borrow();
    let mut intrinsic = Size::ZERO;
    let mut has_non_positioned = false;
    for child in children {
        if !child.position.is_positioned() {
            has_non_positioned = true;
            intrinsic = Size::new(
                intrinsic.width.max(child.size.width),
                intrinsic.height.max(child.size.height),
            );
        }
    }
    let stack_size = stack_size(
        constraints,
        config,
        intrinsic,
        has_non_positioned,
        children.len(),
    );
    let mut result = Vec::with_capacity(children.len());
    for child in children {
        let (size, offset) = stack_child_geometry(stack_size, config, child.size, child.position);
        result.push(ChildLayout::new(offset, size).with_optional_baseline(child.baseline));
    }
    LayoutResult::new(stack_size, result)
}

/// The size [`layout_stack`] gives a stack: `intrinsic` is the largest
/// non-positioned child. Exposed so retained trees can place children
/// without building intermediate child lists.
#[must_use]
pub fn stack_size(
    constraints: Constraints,
    config: &Stack,
    intrinsic: Size,
    has_non_positioned: bool,
    child_count: usize,
) -> Size {
    // An empty stack expands only when both axes have finite maxima.
    if child_count == 0 {
        return if constraints.is_width_bounded() && constraints.is_height_bounded() {
            constraints.biggest()
        } else {
            constraints.smallest()
        };
    }
    // Flutter `RenderStack._computeSize`: with only positioned children the
    // stack takes the biggest size its constraints allow.
    let desired = if !has_non_positioned {
        constraints.biggest()
    } else if matches!(config.fit, StackFit::Expand) {
        Size::new(
            if constraints.max_width().is_finite() {
                constraints.max_width()
            } else {
                intrinsic.width
            },
            if constraints.max_height().is_finite() {
                constraints.max_height()
            } else {
                intrinsic.height
            },
        )
    } else {
        intrinsic
    };
    constraints.constrain(desired)
}

/// The size and offset [`layout_stack`] gives one child of a stack of
/// `stack_size`.
#[must_use]
pub fn stack_child_geometry(
    stack_size: Size,
    config: &Stack,
    child_size: Size,
    position: StackPosition,
) -> (Size, Offset) {
    match position {
        StackPosition::NonPositioned => {
            (child_size, config.alignment.within(stack_size, child_size))
        }
        StackPosition::Positioned(position) => {
            positioned_geometry(stack_size, child_size, position, config.alignment)
        }
    }
}

/// A line-breaking wrap layout. Children remain in input order; line and item
/// alignment are applied inside the constrained main/cross extents.
#[must_use]
pub fn layout_wrap<W>(constraints: Constraints, children: &[WrapChild], config: W) -> LayoutResult
where
    W: Borrow<Wrap>,
{
    layout_wrap_with_overflow(constraints, children, config).0
}

/// Resolves the wrap and whether its laid-out runs extend beyond its box.
#[doc(hidden)]
#[must_use]
pub fn layout_wrap_with_overflow<W>(
    constraints: Constraints,
    children: &[WrapChild],
    config: W,
) -> (LayoutResult, bool)
where
    W: Borrow<Wrap>,
{
    let config = config.borrow();
    let direction = config.direction;
    let spacing = finite_non_negative(config.spacing);
    let run_spacing = finite_non_negative(config.run_spacing);
    let fit_limit = fractional_layout_limit(main_max(constraints, direction));
    let mut runs: Vec<WrapRun> = Vec::new();
    let mut current = WrapRun::default();
    for (index, child) in children.iter().enumerate() {
        let extent = f64::from(direction.main_extent(child.size));
        let next_extent = current.main + extent + f64::from(spacing);
        if !current.children.is_empty() && next_extent > fit_limit {
            runs.push(std::mem::take(&mut current));
            current.children = index..index;
        }
        current.main = if current.children.is_empty() {
            extent
        } else {
            next_extent
        };
        current.cross = current.cross.max(direction.cross_extent(child.size));
        current.children.end = index + 1;
    }
    if !current.children.is_empty() {
        runs.push(current);
    }

    let natural_main = runs.iter().map(|run| run.main).fold(0.0, f64::max);
    let natural_cross = runs.iter().map(|run| f64::from(run.cross)).sum::<f64>()
        + f64::from(run_spacing) * runs.len().saturating_sub(1) as f64;
    let line_main = if main_min(constraints, direction) == main_max(constraints, direction) {
        main_max(constraints, direction)
    } else {
        main_min(constraints, direction)
            .max((natural_main as f32).min(main_max(constraints, direction)))
    };
    let cross_maximum = cross_max(constraints, direction);
    let line_cross = if cross_min(constraints, direction) == cross_maximum {
        cross_maximum
    } else {
        cross_min(constraints, direction).max((natural_cross as f32).min(cross_maximum))
    };
    let mut output = vec![ChildLayout::default(); children.len()];
    let cross_remaining = (f64::from(line_cross) - natural_cross).max(0.) as f32;
    let reverse_main = match direction {
        Axis::Horizontal => matches!(config.text_direction, TextDirection::Rtl),
        Axis::Vertical => matches!(config.vertical_direction, VerticalDirection::Up),
    };
    let flip_cross = match direction {
        Axis::Horizontal => matches!(config.vertical_direction, VerticalDirection::Up),
        Axis::Vertical => matches!(config.text_direction, TextDirection::Rtl),
    };
    let (run_leading, run_extra) = wrap_distribution(
        config.run_alignment,
        cross_remaining,
        runs.len(),
        flip_cross,
    );
    let mut cross_cursor = run_leading;
    for run_index in 0..runs.len() {
        let visual_run = if flip_cross {
            runs.len() - 1 - run_index
        } else {
            run_index
        };
        let run = &runs[visual_run];
        let remaining = (f64::from(line_main) - run.main).max(0.) as f32;
        let (leading, extra) = wrap_distribution(
            config.alignment,
            remaining,
            run.children.len(),
            reverse_main,
        );
        let mut main_cursor = leading;
        for visual_item in 0..run.children.len() {
            let item_position = if reverse_main {
                run.children.len() - 1 - visual_item
            } else {
                visual_item
            };
            let index = run.children.start + item_position;
            let child = children[index];
            let child_cross = direction.cross_extent(child.size);
            // A flipped cross axis swaps the meaning of start and end
            // (wrap.dart `WrapCrossAlignment._flipped`).
            let cross_offset = match (config.cross_axis_alignment, flip_cross) {
                (WrapCrossAlignment::Center, _) => (run.cross - child_cross) * 0.5,
                (WrapCrossAlignment::End, false) | (WrapCrossAlignment::Start, true) => {
                    run.cross - child_cross
                }
                (WrapCrossAlignment::Start, false) | (WrapCrossAlignment::End, true) => 0.0,
            };
            output[index] = ChildLayout::new(
                direction.offset(main_cursor, cross_cursor + cross_offset),
                child.size,
            )
            .with_optional_baseline(child.baseline);
            main_cursor += direction.main_extent(child.size) + spacing + extra;
        }
        cross_cursor += run.cross + run_spacing + run_extra;
    }
    let overflows = natural_main > fractional_layout_limit(line_main)
        || natural_cross > fractional_layout_limit(line_cross);
    (
        LayoutResult::new(direction.size(line_main, line_cross), output),
        overflows,
    )
}

/// Account for input coordinate rounding without treating a representable
/// step of real overflow as a fit. Flutter uses double precision plus
/// precisionErrorTolerance; our widget sizes are f32.
fn fractional_layout_limit(limit: f32) -> f64 {
    let value = f64::from(limit);
    let half_step = if limit < f32::MAX {
        (f64::from(limit.next_up()) - value) * 0.5
    } else if limit.is_finite() {
        (value - f64::from(limit.next_down())) * 0.5
    } else {
        0.
    };
    value + half_step.max(1.0e-10)
}

/// Lays out row-major table cells using max-content column widths and row
/// heights. If `columns` is zero, it is treated as one to keep the result
/// deterministic and avoid an invalid division.
#[must_use]
pub fn layout_table<T>(constraints: Constraints, children: &[TableChild], config: T) -> LayoutResult
where
    T: Borrow<Table>,
{
    let config = config.borrow();
    if children.is_empty() {
        return LayoutResult::empty(constraints.constrain(Size::ZERO));
    }
    let widths = table_column_widths(constraints, children, config);
    place_table_columns(constraints, children, config, &widths)
}

/// Returns a table row's height and its common baseline, when any of
/// its baseline-aligned cells supply a real baseline.
#[doc(hidden)]
#[must_use]
pub fn table_row_metrics(
    cells: impl IntoIterator<Item = TableChild>,
    default: TableCellVerticalAlignment,
) -> (f32, Option<f32>) {
    let (mut tallest, mut above, mut below) = (0.0_f32, 0.0_f32, 0.0_f32);
    let mut aligned = false;
    for cell in cells {
        match (cell.vertical_alignment.unwrap_or(default), cell.baseline) {
            (TableCellVerticalAlignment::Fill, _) => {}
            (TableCellVerticalAlignment::Baseline, Some(baseline)) if baseline.is_finite() => {
                above = above.max(baseline);
                below = below.max(cell.size.height - baseline);
                aligned = true;
            }
            _ => tallest = tallest.max(cell.size.height),
        }
    }
    (tallest.max(above + below), aligned.then_some(above))
}

/// Places cells already measured at their resolved column widths.
#[doc(hidden)]
#[must_use]
pub fn place_table_columns(
    constraints: Constraints,
    children: &[TableChild],
    config: &Table,
    widths: &[f32],
) -> LayoutResult {
    let columns = config.columns.max(1);
    let rows = (0..children.len().div_ceil(columns)).map(|row| {
        let start = row * columns;
        start..start.saturating_add(columns).min(children.len())
    });
    place_table_slots(
        constraints,
        children,
        config,
        widths,
        rows,
        None::<fn(usize) -> usize>,
    )
}

/// Places compact measured cells at explicit logical columns without creating
/// placeholder cells. The row ranges also describe empty rows.
#[doc(hidden)]
#[must_use]
pub fn place_table_slots(
    constraints: Constraints,
    children: &[TableChild],
    config: &Table,
    widths: &[f32],
    rows: impl ExactSizeIterator<Item = std::ops::Range<usize>>,
    sparse_column: Option<impl Fn(usize) -> usize>,
) -> LayoutResult {
    let row_count = rows.len();
    if row_count == 0 {
        return LayoutResult::empty(constraints.constrain(Size::ZERO));
    }
    let columns = config.columns.max(1);
    debug_assert_eq!(widths.len(), columns);
    let column_spacing = finite_non_negative(config.column_spacing);
    let row_spacing = finite_non_negative(config.row_spacing);
    let natural_width =
        widths.iter().sum::<f32>() + column_spacing * columns.saturating_sub(1) as f32;
    // Position all columns for RTL (suffix offsets), and for sparse LTR so
    // omitted cells still contribute their configured column widths.
    let rtl = config.text_direction == TextDirection::Rtl;
    let positions = (rtl || sparse_column.is_some()).then(|| {
        let mut positions = vec![0.; columns];
        if rtl {
            for column in (0..columns - 1).rev() {
                positions[column] = positions[column + 1] + widths[column + 1] + column_spacing;
            }
        } else {
            for column in 1..columns {
                positions[column] = positions[column - 1] + widths[column - 1] + column_spacing;
            }
        }
        positions
    });
    let mut output = Vec::with_capacity(children.len());
    let mut y = 0.0;
    let mut heights = 0.0;
    for row in rows {
        let (row_height, baseline) = table_row_metrics(
            children[row.clone()].iter().copied(),
            config.default_vertical_alignment,
        );
        let mut x = 0.0;
        for (dense_column, index) in row.enumerate() {
            let column = sparse_column
                .as_ref()
                .map_or(dense_column, |column_of| column_of(index));
            let child = children[index];
            let slack = (row_height - child.size.height).max(0.0);
            let alignment = child
                .vertical_alignment
                .unwrap_or(config.default_vertical_alignment);
            let dy =
                if let (TableCellVerticalAlignment::Baseline, Some(row)) = (alignment, baseline) {
                    // RenderTable treats a missing real baseline as zero
                    // while placing cells in a row that has a baseline.
                    row - child
                        .baseline
                        .filter(|baseline| baseline.is_finite())
                        .unwrap_or(0.)
                } else {
                    slack * alignment.factor()
                };
            let size = if alignment.stretches() {
                Size::new(child.size.width, row_height)
            } else {
                child.size
            };
            let left = positions.as_ref().map_or(x, |positions| positions[column]);
            output.push(
                ChildLayout::new(Offset::new(left, y + dy), size)
                    .with_optional_baseline(child.baseline),
            );
            x += widths[column] + column_spacing;
        }
        y += row_height + row_spacing;
        heights += row_height;
    }
    let natural_height = heights + row_spacing * (row_count - 1) as f32;
    LayoutResult::new(
        constraints.constrain(Size::new(natural_width, natural_height)),
        output,
    )
}

/// Resolves the width of every table column from its intrinsic policy and
/// the available width. Flex columns start at zero: the natural sizes of
/// their cell contents never take precedence over the available budget.
#[must_use]
pub fn table_column_widths(
    constraints: Constraints,
    children: &[TableChild],
    config: &Table,
) -> Vec<f32> {
    let columns = config.columns.max(1);
    let mut intrinsic = if children.is_empty() {
        Vec::new()
    } else {
        vec![[0.0_f32; 2]; columns]
    };
    for (index, child) in children.iter().enumerate() {
        let column = index % columns;
        let width = intrinsic[column][1].max(child.size.width);
        // The older pure API accepts one measured size, not two intrinsic
        // probes. Treat that width as both bounds for its callers.
        intrinsic[column] = [width, width];
    }
    table_column_widths_from_intrinsics(constraints, &intrinsic, config)
}

/// Resolves columns from each column's measured `[minimum, maximum]`
/// content widths. The caller need not measure fixed, fractional or
/// positive flex columns. Omitted columns have zero content width.
#[doc(hidden)]
#[must_use]
pub fn table_column_widths_from_intrinsics(
    constraints: Constraints,
    intrinsic: &[[f32; 2]],
    config: &Table,
) -> Vec<f32> {
    let columns = config.columns.max(1);
    let max_width = constraints.max_width();
    let spacing = finite_non_negative(config.column_spacing) * (columns - 1) as f32;
    let minimum = f64::from((constraints.min_width() - spacing).max(0.));
    let maximum = f64::from((max_width - spacing).max(0.));
    let target = if maximum.is_finite() {
        maximum
    } else {
        minimum
    };
    let mut resolved = (0..columns)
        .map(|column| {
            let policy = config.column_width_ref(column);
            let [floor, width] = table_policy_intrinsic_widths(
                policy,
                intrinsic.get(column).copied().unwrap_or_default(),
                max_width,
            );
            let flex = policy.flex_factor().map(f64::from).unwrap_or(0.);
            (f64::from(width), f64::from(floor), flex)
        })
        .collect::<Vec<_>>();
    let widths_sum = resolved.iter().map(|&(width, _, _)| width).sum::<f64>();
    let unflexed_width = resolved
        .iter()
        .filter(|&&(_, _, flex)| flex == 0.)
        .map(|&(width, _, _)| width)
        .sum::<f64>();
    let mut total_flex = resolved.iter().map(|&(_, _, flex)| flex).sum::<f64>();
    if total_flex > 0. {
        if widths_sum < target {
            let remaining = (target - unflexed_width).max(0.);
            for (width, _, flex) in &mut resolved {
                if *flex > 0. {
                    *width = width.max(remaining * (*flex / total_flex));
                }
            }
        }
    } else if widths_sum < minimum {
        let extra = (minimum - widths_sum) / columns as f64;
        for (width, _, _) in &mut resolved {
            *width += extra;
        }
    }

    const PRECISION_TOLERANCE: f64 = 1e-10;
    let mut deficit = resolved.iter().map(|&(width, _, _)| width).sum::<f64>() - maximum;
    // Columns at their intrinsic floors cannot absorb their initial share
    // of the deficit. Redistribute that remainder to the other flex columns
    // before shrinking any non-flex column.
    while deficit > PRECISION_TOLERANCE && total_flex > PRECISION_TOLERANCE {
        let mut next_flex = 0.;
        let before = deficit;
        for (width, floor, flex) in &mut resolved {
            if *flex == 0. {
                continue;
            }
            let next_width = (*width - deficit * (*flex / total_flex)).max(*floor);
            deficit -= *width - next_width;
            *width = next_width;
            if *width <= *floor {
                *flex = 0.;
            } else {
                next_flex += *flex;
            }
        }
        if deficit == before && total_flex == next_flex {
            break;
        }
        total_flex = next_flex;
    }
    while deficit > PRECISION_TOLERANCE {
        let remaining = resolved
            .iter()
            .filter(|&&(width, floor, _)| width > floor)
            .count();
        if remaining == 0 {
            break;
        }
        let share = deficit / remaining as f64;
        let before = deficit;
        for (width, floor, _) in &mut resolved {
            let new_width = (*width - share).max(*floor);
            deficit -= *width - new_width;
            *width = new_width;
        }
        if deficit == before {
            break;
        }
    }
    resolved
        .into_iter()
        .map(|(width, _, _)| width as f32)
        .collect()
}

/// Evaluates the minimum and maximum policies against one column's
/// measured content and the available table width.
#[doc(hidden)]
#[must_use]
pub fn table_policy_intrinsic_widths(
    policy: &TableColumnWidth,
    natural: [f32; 2],
    max_width: f32,
) -> [f32; 2] {
    use TableColumnWidth::*;
    match policy {
        Fixed(value) => [finite_non_negative(*value); 2],
        Fraction(fraction) if max_width.is_finite() => {
            [finite_non_negative(*fraction * max_width); 2]
        }
        Fraction(_) => [0.; 2],
        Flex(_) if policy.flex_factor().is_some() => [0.; 2],
        Flex(_) | Intrinsic => {
            let max = finite_non_negative(natural[1]);
            [finite_non_negative(natural[0]).min(max), max]
        }
        Min(pair) | Max(pair) => {
            let a = table_policy_intrinsic_widths(&pair[0], natural, max_width);
            let b = table_policy_intrinsic_widths(&pair[1], natural, max_width);
            if matches!(policy, Min(_)) {
                [a[0].min(b[0]), a[1].min(b[1])]
            } else {
                [a[0].max(b[0]), a[1].max(b[1])]
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
struct WrapRun {
    children: std::ops::Range<usize>,
    main: f64,
    cross: f32,
}

/// Resolves the tight placement size of a positioned child on one axis from
/// its parent extent and raw configuration, or `None` when the axis is not
/// sized by configuration (the caller then measures the child loosely).
///
/// This is the single policy the retained measurement pass and the
/// positioning pass share, so the size a child adopts is exactly the size
/// used for end-anchoring. Opposing offsets derive the size and win over an
/// explicit size, matching Flutter's `Positioned` conflict resolution; an
/// explicit size applies only when the opposing edge is absent; otherwise
/// the axis is unset and the caller measures the child loosely. `start`/
/// `end` are offsets and may be negative (meaningful overflow); `size` is a
/// dimension: negative finite dimensions tighten to zero as in Flutter,
/// while non-finite inputs remain unset in Incular's finite size model.
#[must_use]
pub fn positioned_axis_size(
    parent: f32,
    start: Option<f32>,
    end: Option<f32>,
    size: Option<f32>,
) -> Option<f32> {
    match (finite_offset(start), finite_offset(end)) {
        (Some(start), Some(end)) => {
            let extent = f64::from(parent) - f64::from(end) - f64::from(start);
            Some(extent.clamp(0., f64::from(f32::MAX)) as f32)
        }
        _ => size
            .filter(|value| value.is_finite())
            .map(|value| value.max(0.)),
    }
}

/// Resolves a child's leading offset on one axis.
///
/// Offsets are kept verbatim, including negative values. When only an end
/// offset applies, the measured size is subtracted from the end edge.
fn positioned_axis_offset(
    parent: f32,
    child: f32,
    start: Option<f32>,
    end: Option<f32>,
    aligned: f32,
) -> f32 {
    finite_offset(start)
        .or_else(|| finite_offset(end).map(|end| parent - end - child))
        .unwrap_or(aligned)
}

fn positioned_geometry(
    parent: Size,
    child: Size,
    position: Positioned,
    alignment: Alignment,
) -> (Size, Offset) {
    let width = positioned_axis_size(parent.width, position.left, position.right, position.width)
        .unwrap_or(child.width);
    let height = positioned_axis_size(
        parent.height,
        position.top,
        position.bottom,
        position.height,
    )
    .unwrap_or(child.height);
    let size = Size::new(width, height);
    let aligned = alignment.within(parent, size);
    let x = positioned_axis_offset(
        parent.width,
        width,
        position.left,
        position.right,
        aligned.x,
    );
    let y = positioned_axis_offset(
        parent.height,
        height,
        position.top,
        position.bottom,
        aligned.y,
    );
    (size, Offset::new(x, y))
}

/// Returns `(leading, between)` main-axis space for a flex line. `flipped` is
/// the main-axis flip: a flipped `start` packs children against the far edge,
/// and `end` mirrors `start` (flex.dart `MainAxisAlignment._distributeSpace`).
fn main_distribution(
    alignment: MainAxisAlignment,
    remaining: f32,
    count: usize,
    flipped: bool,
) -> (f32, f32) {
    if count == 0 {
        return (0.0, 0.0);
    }
    match alignment {
        MainAxisAlignment::Start => (if flipped { remaining } else { 0.0 }, 0.0),
        MainAxisAlignment::End => (if flipped { 0.0 } else { remaining }, 0.0),
        MainAxisAlignment::Center => (remaining * 0.5, 0.0),
        MainAxisAlignment::SpaceBetween if count > 1 => (0.0, remaining / (count - 1) as f32),
        MainAxisAlignment::SpaceBetween => (if flipped { remaining } else { 0.0 }, 0.0),
        MainAxisAlignment::SpaceAround => {
            let gap = remaining / count as f32;
            (gap * 0.5, gap)
        }
        MainAxisAlignment::SpaceEvenly => {
            let gap = remaining / (count + 1) as f32;
            (gap, gap)
        }
    }
}

/// Returns `(leading, between)` space for wrap items or runs. `flipped` is the
/// flip of the axis being distributed (wrap.dart `WrapAlignment._distributeSpace`).
fn wrap_distribution(
    alignment: WrapAlignment,
    remaining: f32,
    count: usize,
    flipped: bool,
) -> (f32, f32) {
    if count == 0 {
        return (0.0, 0.0);
    }
    match alignment {
        WrapAlignment::Start => (if flipped { remaining } else { 0.0 }, 0.0),
        WrapAlignment::End => (if flipped { 0.0 } else { remaining }, 0.0),
        WrapAlignment::Center => (remaining * 0.5, 0.0),
        WrapAlignment::SpaceBetween if count > 1 => (0.0, remaining / (count - 1) as f32),
        WrapAlignment::SpaceBetween => (if flipped { remaining } else { 0.0 }, 0.0),
        WrapAlignment::SpaceAround => {
            let gap = remaining / count as f32;
            (gap * 0.5, gap)
        }
        WrapAlignment::SpaceEvenly => {
            let gap = remaining / (count + 1) as f32;
            (gap, gap)
        }
    }
}

fn finite_factor(value: f32) -> Option<f32> {
    (value.is_finite() && value >= 0.0).then_some(value)
}

/// A usable offset: any finite value, including negative overflow.
fn finite_offset(value: Option<f32>) -> Option<f32> {
    value.filter(|value| value.is_finite())
}

fn safe_add(left: f32, right: f32) -> f32 {
    let value = left + right;
    if value.is_finite() { value } else { f32::MAX }
}

fn safe_mul(left: f32, right: f32) -> Option<f32> {
    let value = left * right;
    value.is_finite().then_some(value.max(0.0))
}

fn main_min(constraints: Constraints, axis: Axis) -> f32 {
    match axis {
        Axis::Horizontal => constraints.min_width(),
        Axis::Vertical => constraints.min_height(),
    }
}

fn main_max(constraints: Constraints, axis: Axis) -> f32 {
    match axis {
        Axis::Horizontal => constraints.max_width(),
        Axis::Vertical => constraints.max_height(),
    }
}

fn cross_min(constraints: Constraints, axis: Axis) -> f32 {
    match axis {
        Axis::Horizontal => constraints.min_height(),
        Axis::Vertical => constraints.min_width(),
    }
}

fn cross_max(constraints: Constraints, axis: Axis) -> f32 {
    match axis {
        Axis::Horizontal => constraints.max_height(),
        Axis::Vertical => constraints.max_width(),
    }
}

fn cross_constrain(constraints: Constraints, axis: Axis, value: f32) -> f32 {
    match axis {
        Axis::Horizontal => value.clamp(constraints.min_height(), constraints.max_height()),
        Axis::Vertical => value.clamp(constraints.min_width(), constraints.max_width()),
    }
}

fn enforce_constraints(a: Constraints, b: Constraints) -> Constraints {
    let min_width = a.min_width().max(b.min_width());
    let max_width = a.max_width().min(b.max_width());
    let min_height = a.min_height().max(b.min_height());
    let max_height = a.max_height().min(b.max_height());
    Constraints::new(
        min_width,
        max_width.max(min_width),
        min_height,
        max_height.max(min_height),
    )
}

/// Places a measured child above or below a target in its container.
///
/// If exactly one side fits, it wins. Otherwise `prefer_below` breaks
/// the tie. An overwide child is centered rather than clamped to one edge.
/// Flutter's default vertical offset is zero and its default margin is ten.
#[must_use]
pub fn position_dependent_box(
    size: Size,
    child: Size,
    target: Offset,
    prefer_below: bool,
    vertical_offset: f32,
    margin: f32,
) -> Offset {
    let below = target.y + vertical_offset;
    let above = target.y - vertical_offset - child.height;
    let lower_edge = size.height - margin;
    let fits_below = below + child.height <= lower_edge;
    let fits_above = above >= margin;
    let use_below = if fits_above == fits_below {
        prefer_below
    } else {
        fits_below
    };
    let y = if use_below {
        if below.is_nan() || lower_edge.is_nan() {
            f32::NAN
        } else {
            below.min(lower_edge)
        }
    } else if above.is_nan() || margin.is_nan() {
        f32::NAN
    } else {
        above.max(margin)
    };

    let horizontal_space = size.width - child.width;
    let x = if horizontal_space <= 2.0 * margin {
        horizontal_space / 2.0
    } else {
        incular_core::clamp_double(
            f64::from(target.x - child.width / 2.0),
            f64::from(margin),
            f64::from(horizontal_space - margin),
        ) as f32
    };
    Offset::new(x, y)
}
