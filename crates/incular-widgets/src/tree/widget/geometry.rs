//! Constraint and viewport geometry shared by widget lowering and retained layout.

use super::super::*;

/// Converts the controller's scroll offset into the physical translation of
/// scrolled content.
///
/// Flutter's viewport keeps scroll offset zero at the *leading* edge of the
/// axis direction and mirrors the content for reversed directions
/// (`RenderViewport.computeAbsolutePaintOffset`): a child at scroll position
/// `p` with extent `e` is painted at `viewport - (p - offset) - e`. Retained
/// content is positioned mirrored inside the scrollable (`content - p - e`),
/// so scrolled content translates by `-(content - viewport - offset)`, which
/// is negative past the end when the content is shorter than the viewport and
/// leaves it aligned to the leading (reversed) edge.
#[inline]
pub(in crate::tree) fn physical_scroll_offset(controller: &ScrollController, reverse: bool) -> f32 {
    if reverse {
        controller.content_extent() - controller.viewport_extent() - controller.offset()
    } else {
        controller.offset()
    }
}

#[inline]
pub(in crate::tree) fn scroll_translation(
    controller: &ScrollController,
    axis: Axis,
    reverse: bool,
) -> Offset {
    let offset = physical_scroll_offset(controller, reverse);
    axis.offset(-offset, 0.)
}

const FIRST_NONCONSECUTIVE_INTEGER: f32 = (1_u32 << f32::MANTISSA_DIGITS) as f32;

/// Biases the retained cache so visible coordinates stay representable even
/// if its trailing edge is the first one past the exact integer range.
#[inline]
pub(in crate::tree) fn sliver_precision_origin(position: f32, farthest_extent: f32) -> f32 {
    if position.abs() + farthest_extent >= FIRST_NONCONSECUTIVE_INTEGER {
        position
    } else {
        0.
    }
}

/// A reversed sliver only needs a common coordinate origin for its
/// retained children and scroll transform. Keep the normal origin until
/// one logical pixel is no longer representable at the content extent;
/// large lazy seek estimates then use zero rather than cancelling two
/// enormous f32 translations to obtain a small viewport coordinate.
#[inline]
pub(in crate::tree) fn sliver_mirror_origin(content: f32) -> f32 {
    if content >= FIRST_NONCONSECUTIVE_INTEGER {
        0.
    } else {
        content
    }
}

#[inline]
pub(in crate::tree) fn sliver_scroll_translation(
    config: &crate::scrolling::SliverViewportConfig,
) -> Offset {
    let controller = &config.controller;
    let offset = controller.offset() - config.retained_scroll_origin.get();
    let main = if config.reverse {
        -(sliver_mirror_origin(controller.content_extent()) - controller.viewport_extent() - offset)
    } else {
        -offset
    };
    config.axis.offset(main, 0.)
}

#[inline]
pub(in crate::tree) fn scroll_viewport_extent(axis: Axis, size: Size) -> f32 {
    axis.main_extent(size)
}

#[inline]
pub(in crate::tree) fn scroll_delta_for_axis(axis: Axis, delta: Offset) -> f32 {
    match axis {
        Axis::Horizontal => delta.x,
        Axis::Vertical => delta.y,
    }
}

#[inline]
pub(in crate::tree) fn scroll_constraints(axis: Axis, constraints: Constraints) -> Constraints {
    match axis {
        Axis::Vertical => Constraints::new(0., constraints.max_width(), 0., f32::INFINITY),
        Axis::Horizontal => Constraints::new(0., f32::INFINITY, 0., constraints.max_height()),
    }
}

#[inline]
pub(in crate::tree) fn scroll_size(axis: Axis, constraints: Constraints, content: Size) -> Size {
    let main = if axis.main_extent(content).is_finite()
        && ((axis.is_horizontal() && constraints.is_width_bounded())
            || (axis.is_vertical() && constraints.is_height_bounded()))
    {
        axis.main_extent(constraints.biggest())
    } else {
        axis.main_extent(content)
    };
    let cross = if (axis.is_horizontal() && constraints.is_height_bounded())
        || (axis.is_vertical() && constraints.is_width_bounded())
    {
        axis.cross_extent(constraints.biggest())
    } else {
        axis.cross_extent(content)
    };
    constraints.constrain(axis.size(main, cross))
}

#[inline]
pub(in crate::tree) fn sliver_viewport_size(
    axis: Axis,
    constraints: Constraints,
    shrink_wrap: bool,
) -> Size {
    let biggest = constraints.biggest();
    let main = if shrink_wrap
        && ((axis.is_vertical() && !constraints.is_height_bounded())
            || (axis.is_horizontal() && !constraints.is_width_bounded()))
    {
        0.
    } else {
        axis.main_extent(biggest)
    };
    let cross = axis.cross_extent(biggest);
    constraints.constrain(axis.size(main, cross))
}

/// Selects the first retained sliver child at or after the physical viewport
/// origin. Keeping its logical identity and offset lets a variable-extent
/// sliver compensate the scroll position when rows above that child are
/// measured more accurately.
pub(in crate::tree) fn sliver_anchor(
    layout: &SliverViewportLayout,
    physical_offset: f32,
) -> Option<(SliverChildId, f64)> {
    let physical_offset = f64::from(physical_offset);
    layout
        .children
        .iter()
        // Reverse-growing children move away from the center as estimates
        // refine, as in Flutter, so only forward children anchor.
        .filter(|child| !layout.grows_in_reverse(child) && !child.placement.is_hidden())
        .find(|child| {
            child.offset + f64::from(child.extent) > physical_offset
                || (child.extent <= 0. && child.offset >= physical_offset)
        })
        .map(|child| (child.id, child.offset))
}

/// Applies a child's additional constraints without ever allowing it to
/// escape the bounds imposed by its parent.
pub(in crate::tree) fn enforced_constraints(
    parent: Constraints,
    additional: Constraints,
) -> Constraints {
    Constraints::new(
        additional
            .min_width()
            .clamp(parent.min_width(), parent.max_width()),
        additional
            .max_width()
            .clamp(parent.min_width(), parent.max_width()),
        additional
            .min_height()
            .clamp(parent.min_height(), parent.max_height()),
        additional
            .max_height()
            .clamp(parent.min_height(), parent.max_height()),
    )
}

pub(in crate::tree) fn unconstrained_constraints(
    parent: Constraints,
    constrained_axis: Option<Axis>,
) -> Constraints {
    match constrained_axis {
        Some(Axis::Horizontal) => {
            Constraints::new(parent.min_width(), parent.max_width(), 0., f32::INFINITY)
        }
        Some(Axis::Vertical) => {
            Constraints::new(0., f32::INFINITY, parent.min_height(), parent.max_height())
        }
        None => Constraints::unbounded(),
    }
}

pub(in crate::tree) fn fractional_constraints(
    parent: Constraints,
    width_factor: Option<f32>,
    height_factor: Option<f32>,
) -> Constraints {
    let width = width_factor
        .filter(|_| parent.max_width().is_finite())
        .map(|factor| parent.max_width() * factor);
    let height = height_factor
        .filter(|_| parent.max_height().is_finite())
        .map(|factor| parent.max_height() * factor);
    // Flutter's `_getInnerConstraints`: an axis without a factor keeps the
    // parent's minimum as well as its maximum, so a tight parent stays tight.
    Constraints::new(
        width.unwrap_or(parent.min_width()),
        width.unwrap_or(parent.max_width()),
        height.unwrap_or(parent.min_height()),
        height.unwrap_or(parent.max_height()),
    )
}

/// Offset of a child aligned inside a box, as Flutter's `alignChild`:
/// `alignment.alongOffset(parent - child)`. The result is negative when the
/// child overflows the box, which centers the overflow for center alignment.
#[inline]
pub(in crate::tree) fn aligned_child_offset(
    alignment: Alignment,
    parent: Size,
    child: Size,
) -> Offset {
    Offset::new(
        (parent.width - child.width) * (alignment.x + 1.) / 2.,
        (parent.height - child.height) * (alignment.y + 1.) / 2.,
    )
}
