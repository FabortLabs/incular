//! `Scrollable.ensureVisible`: scrolls every enclosing viewport so a mounted
//! element is revealed (Flutter `widgets/scrollable.dart:491-531` and
//! `ScrollPosition.ensureVisible`, `widgets/scroll_position.dart:812-878`).

use std::time::Duration;

use incular_animation::{Curve, Curves};
use incular_config::Axis;
use incular_core::{Offset, Rect, Size};
use incular_scroll::{ScrollController, ScrollPhysics};

use super::{Scrollable, SliverRevealGeometry};
use crate::tree::{ElementId, RenderKind, WidgetTree};

/// A viewport reveal calculation (Flutter `RevealedOffset`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RevealedOffset {
    /// The logical scroll offset that would reveal the requested rectangle.
    pub offset: f32,
    /// The rectangle's projected placement in viewport-local coordinates.
    pub rect: Rect,
}

/// How [`Scrollable::ensure_visible`] chooses each viewport's target offset
/// (Flutter `ScrollPositionAlignmentPolicy`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollPositionAlignmentPolicy {
    /// Places the target at [`EnsureVisible::alignment`] within the viewport.
    #[default]
    Explicit,
    /// Scrolls only toward the end, until the target's trailing edge is
    /// visible (alignment 1.0, never moving back).
    KeepVisibleAtEnd,
    /// Scrolls only toward the start, until the target's leading edge is
    /// visible (alignment 0.0, never moving forward).
    KeepVisibleAtStart,
}

/// Options for [`Scrollable::ensure_visible`], with Flutter's defaults:
/// alignment 0.0, a zero duration (jump), `Curves.ease` and the explicit
/// alignment policy.
#[derive(Clone, Debug, PartialEq)]
pub struct EnsureVisible {
    alignment: f32,
    duration: Duration,
    curve: Curve,
    alignment_policy: ScrollPositionAlignmentPolicy,
}

impl Default for EnsureVisible {
    fn default() -> Self {
        Self {
            alignment: 0.0,
            duration: Duration::ZERO,
            curve: Curves::EASE,
            alignment_policy: ScrollPositionAlignmentPolicy::Explicit,
        }
    }
}

impl EnsureVisible {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Where the target lands along the main axis: 0.0 puts its leading edge
    /// at the viewport's leading edge, 1.0 its trailing edge at the trailing
    /// edge, 0.5 centres it.
    #[must_use]
    pub fn alignment(mut self, alignment: f32) -> Self {
        self.alignment = alignment;
        self
    }

    /// A non-zero duration animates each viewport with
    /// [`ScrollController::animate_to`]; zero jumps.
    #[must_use]
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }

    #[must_use]
    pub fn curve(mut self, curve: Curve) -> Self {
        self.curve = curve;
        self
    }

    #[must_use]
    pub fn alignment_policy(mut self, policy: ScrollPositionAlignmentPolicy) -> Self {
        self.alignment_policy = policy;
        self
    }
}

/// Options for automatic nearest-edge reveal (Flutter `showOnScreen`).
/// By default it reveals the target's layout bounds without animation.
#[derive(Clone, Debug, PartialEq)]
pub struct ShowOnScreen {
    rect: Option<Rect>,
    pub(super) duration: Duration,
    pub(super) curve: Curve,
}

impl Default for ShowOnScreen {
    fn default() -> Self {
        Self {
            rect: None,
            duration: Duration::ZERO,
            curve: Curves::EASE,
        }
    }
}

impl ShowOnScreen {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Reveals only this target-local rectangle.
    #[must_use]
    pub fn rect(mut self, rect: Rect) -> Self {
        self.rect = Some(rect);
        self
    }

    /// A nonzero duration animates all affected viewports together.
    #[must_use]
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }

    #[must_use]
    pub fn curve(mut self, curve: Curve) -> Self {
        self.curve = curve;
        self
    }
}

type RevealAxis = (ScrollController, Axis, bool, ScrollPhysics);

/// One enclosing viewport found by the ancestor walk.
struct AncestorViewport {
    element: ElementId,
    controller: ScrollController,
    axis: Axis,
    reverse: bool,
    physics: ScrollPhysics,
    centered_wheel: bool,
    cross: Option<RevealAxis>,
}

impl AncestorViewport {
    /// The grid's horizontal position is nested inside its vertical one
    /// and receives reveal requests first, independently of paint order.
    fn positions(&self) -> impl Iterator<Item = (&ScrollController, Axis, bool, ScrollPhysics)> {
        let primary = (&self.controller, self.axis, self.reverse, self.physics);
        let cross = self
            .cross
            .as_ref()
            .map(|(controller, axis, reverse, physics)| (controller, *axis, *reverse, *physics));
        if cross.is_some() && self.axis == Axis::Vertical {
            [cross, Some(primary)]
        } else {
            [Some(primary), cross]
        }
        .into_iter()
        .flatten()
    }
}

impl WidgetTree {
    fn enclosing_viewport(
        &self,
        element: ElementId,
        allow_bare_grid: bool,
    ) -> Option<AncestorViewport> {
        let mut cursor = self.parent(element);
        while let Some(candidate) = cursor {
            let kind = self
                .render_id(candidate)
                .and_then(|render| self.render_object_kind(render));
            let found = match kind {
                Some(RenderKind::Scroll {
                    controller,
                    axis,
                    reverse,
                    physics,
                    ..
                }) => Some((controller.clone(), *axis, *reverse, *physics, false)),
                Some(RenderKind::SliverViewport { config }) => Some((
                    config.controller.clone(),
                    config.axis,
                    config.reverse,
                    config.physics,
                    false,
                )),
                Some(
                    RenderKind::ListWheelScrollView { config }
                    | RenderKind::ListWheelViewport { config },
                ) => {
                    let (controller, physics) = config.scroll_interaction();
                    Some((controller.clone(), Axis::Vertical, false, physics, true))
                }
                Some(
                    RenderKind::TwoDimensionalScrollView { config }
                    | RenderKind::TwoDimensionalViewport { config },
                ) if allow_bare_grid
                    || matches!(kind, Some(RenderKind::TwoDimensionalScrollView { .. })) =>
                {
                    let [horizontal, vertical] = config.scroll_interactions();
                    let (
                        (controller, axis, reverse, physics),
                        (other, cross_axis, cross_reverse, cross_physics),
                    ) = if config.main_axis() == Axis::Horizontal {
                        (horizontal, vertical)
                    } else {
                        (vertical, horizontal)
                    };
                    return Some(AncestorViewport {
                        element: candidate,
                        controller: controller.clone(),
                        axis,
                        reverse,
                        physics,
                        centered_wheel: false,
                        cross: Some((other.clone(), cross_axis, cross_reverse, cross_physics)),
                    });
                }
                _ => None,
            };
            if let Some((controller, axis, reverse, physics, centered_wheel)) = found {
                return Some(AncestorViewport {
                    element: candidate,
                    controller,
                    axis,
                    reverse,
                    physics,
                    centered_wheel,
                    cross: None,
                });
            }
            cursor = self.parent(candidate);
        }
        None
    }

    /// `rect` (in `target`'s coordinates) in `viewport`'s coordinates.
    fn rect_in_viewport(&self, target: ElementId, rect: Rect, viewport: ElementId) -> Option<Rect> {
        let (target_world, _) = self.element_geometry(target)?;
        let (viewport_world, _) = self.element_geometry(viewport)?;
        Some(
            viewport_world
                .inverse()?
                .then(target_world)
                .transform_rect_bbox(rect),
        )
    }

    /// Matches the horizontal-to-vertical handoff in Flutter's
    /// RenderTwoDimensionalViewport.showInViewport. When the horizontal
    /// position moves, the projected rectangle is the input to the
    /// subsequent vertical reveal, not a second independent nearest-edge
    /// calculation from the original rectangle.
    fn show_grid_rectangle(
        &self,
        viewport: &AncestorViewport,
        target: ElementId,
        rect: Rect,
        moves: &mut Vec<(ScrollController, f32)>,
    ) -> Option<Rect> {
        let (_, size) = self.element_geometry(viewport.element)?;
        let mut handed_rect = rect;
        let mut projected = self.rect_in_viewport(target, rect, viewport.element)?;
        for (controller, axis, reverse, physics) in viewport.positions() {
            if !physics.allows_implicit_scrolling() {
                continue;
            }
            let geometry = self.rect_in_viewport(target, handed_rect, viewport.element)?;
            let pixels = controller.offset();
            let aligned = |alignment| {
                offset_to_reveal(
                    geometry,
                    size,
                    axis,
                    reverse,
                    pixels,
                    alignment,
                    SliverRevealGeometry::default(),
                )
            };
            let first = aligned(0.0);
            let last = aligned(1.0);
            if !first.is_finite() || !last.is_finite() {
                return None;
            }
            let target = pixels.clamp(first.min(last), first.max(last));
            if target == pixels {
                continue;
            }
            let clamped = target.clamp(controller.min_offset(), controller.max_offset());
            if clamped != pixels {
                moves.push((controller.clone(), clamped));
            }
            projected = project_revealed_rect(geometry, axis, reverse, pixels, target);
            handed_rect = projected;
        }
        Some(projected)
    }

    fn reveal_in_wheel(
        &self,
        viewport: ElementId,
        target: ElementId,
        rect: Rect,
    ) -> Option<RevealedOffset> {
        let (row, offset, center_y) = self.wheel_reveal_geometry(viewport, target)?;
        // The target's transform relative to the row excludes the wheel's
        // current scrolling and projection. The row will face the viewer
        // once centered. Flutter applies only the vertical center margin.
        let bounds = self.rect_in_viewport(target, rect, row)?;
        Some(RevealedOffset {
            offset,
            rect: Rect::from_origin_size(bounds.origin + Offset::new(0., center_y), bounds.size),
        })
    }

    /// Gives the owning sliver first refusal on a descendant reveal (e.g.
    /// a floating header can expand). Return its trimmed rectangle in
    /// viewport-local coordinates for ordinary reveal to continue.
    fn reveal_in_sliver(
        &self,
        viewport: ElementId,
        target: ElementId,
        rect: Rect,
        options: &ShowOnScreen,
    ) -> Option<Rect> {
        let RenderKind::SliverViewport { config } =
            self.render_object_kind(self.render_id(viewport)?)?
        else {
            return None;
        };
        let (child, child_id) = self.viewport_sliver_child(viewport, target)?;
        let child_rect = self.rect_in_viewport(target, rect, child)?;
        let trimmed = config
            .delegate
            .reveal_child(child_id, child_rect, options)?;
        self.rect_in_viewport(child, trimmed, viewport)
    }

    fn reveal_sliver_for_rect(
        &self,
        viewport: &AncestorViewport,
        target: ElementId,
        rect: Rect,
    ) -> SliverRevealGeometry {
        let mut sliver = self.sliver_reveal_geometry(viewport.element, target);
        if !sliver.pins_at_edge {
            return sliver;
        }

        // Flutter only treats the target as pinned if its requested rect
        // does not protrude past the sliver's growth-leading edge.
        let child_bounds = self
            .viewport_child_containing(viewport.element, target)
            .and_then(|child| {
                let (_, size) = self.element_geometry(child)?;
                self.rect_in_viewport(
                    child,
                    Rect::from_origin_size(Offset::ZERO, size),
                    viewport.element,
                )
            });
        sliver.pins_at_edge = child_bounds.is_some_and(|child| {
            let (start, child_start) = match viewport.axis {
                Axis::Vertical => (rect.origin.y, child.origin.y),
                Axis::Horizontal => (rect.origin.x, child.origin.x),
            };
            if viewport.reverse ^ sliver.reverse_growth {
                start + viewport.axis.main_extent(rect.size)
                    <= child_start + viewport.axis.main_extent(child.size)
            } else {
                start >= child_start
            }
        });
        sliver
    }
}

/// `RenderAbstractViewport.getOffsetToReveal` for a target whose rectangle is
/// `rect` in the viewport's coordinates while the viewport sits at `pixels`.
/// The scroll-space leading edge is measured from the axis direction's
/// leading side (`AxisDirection.up` and `left` measure from the far side,
/// `rendering/viewport.dart` `getOffsetToReveal`).
fn offset_to_reveal(
    rect: Rect,
    viewport: Size,
    axis: Axis,
    reverse: bool,
    pixels: f32,
    alignment: f32,
    sliver: SliverRevealGeometry,
) -> f32 {
    let (start, extent, viewport_extent) = match axis {
        Axis::Vertical => (rect.origin.y, rect.size.height, viewport.height),
        Axis::Horizontal => (rect.origin.x, rect.size.width, viewport.width),
    };
    let leading = if reverse {
        viewport_extent - (start + extent)
    } else {
        start
    };
    let leading_obstruction = if sliver.reverse_growth {
        0.
    } else {
        sliver.obstruction_before
    };
    let leading_scroll_offset = pixels + leading - leading_obstruction;
    if sliver.pins_at_edge {
        if !sliver.reverse_growth && alignment <= 0. {
            return pixels.max(leading_scroll_offset);
        }
        if sliver.reverse_growth && alignment >= 1. {
            // The reverse-growing header sticks to the trailing edge.
            // Its current logical trailing coordinate is the latest
            // offset at which the query must move toward it.
            return pixels.min(pixels + leading + extent);
        }
    }
    leading_scroll_offset - (viewport_extent - sliver.obstruction_before - extent) * alignment
}

fn project_revealed_rect(rect: Rect, axis: Axis, reverse: bool, pixels: f32, offset: f32) -> Rect {
    let shift = if reverse {
        offset - pixels
    } else {
        pixels - offset
    };
    let translation = match axis {
        Axis::Vertical => Offset::new(0., shift),
        Axis::Horizontal => Offset::new(shift, 0.),
    };
    Rect::from_origin_size(rect.origin + translation, rect.size)
}

impl Scrollable {
    /// Calculates where the nearest enclosing viewport would reveal a target,
    /// without scrolling it. Alignment 0 is the logical leading edge and
    /// alignment 1 the trailing edge. `rect` is in target-local coordinates;
    /// `None` uses the target's layout bounds.
    ///
    /// Use after layout. The offset is not clamped to the scroll range.
    /// A wheel centers the entire row regardless of alignment. A grid
    /// defaults to its configured main axis.
    #[must_use]
    pub fn get_offset_to_reveal(
        tree: &WidgetTree,
        target: ElementId,
        alignment: f32,
        rect: Option<Rect>,
    ) -> Option<RevealedOffset> {
        Self::query_reveal(tree, target, alignment, rect, None)
    }

    fn query_reveal(
        tree: &WidgetTree,
        target: ElementId,
        alignment: f32,
        rect: Option<Rect>,
        requested_axis: Option<Axis>,
    ) -> Option<RevealedOffset> {
        let viewport = tree.enclosing_viewport(target, true)?;
        let (_, target_size) = tree.element_geometry(target)?;
        let rect = rect.unwrap_or_else(|| Rect::from_origin_size(Offset::ZERO, target_size));
        if viewport.centered_wheel {
            return tree.reveal_in_wheel(viewport.element, target, rect);
        }
        if !alignment.is_finite() {
            return None;
        }
        let (_, viewport_size) = tree.element_geometry(viewport.element)?;
        let rect = tree.rect_in_viewport(target, rect, viewport.element)?;
        let (controller, axis, reverse) = viewport
            .cross
            .as_ref()
            .filter(|(_, axis, ..)| Some(*axis) == requested_axis)
            .map_or(
                (&viewport.controller, viewport.axis, viewport.reverse),
                |(controller, axis, reverse, _)| (controller, *axis, *reverse),
            );
        let pixels = controller.offset();
        let offset = offset_to_reveal(
            rect,
            viewport_size,
            axis,
            reverse,
            pixels,
            alignment,
            tree.reveal_sliver_for_rect(&viewport, target, rect),
        );
        if !offset.is_finite() || !rect.origin.x.is_finite() || !rect.origin.y.is_finite() {
            return None;
        }
        Some(RevealedOffset {
            offset,
            rect: project_revealed_rect(rect, axis, reverse, pixels, offset),
        })
    }

    /// Returns the full semantics clip of the target's nearest single-child
    /// viewport, in viewport-local coordinates after layout. Unlike the
    /// published accessibility bounds, this includes the offscreen child.
    /// Sliver and two-dimensional viewports use different clip policies.
    #[must_use]
    pub fn describe_semantics_clip(tree: &WidgetTree, target: ElementId) -> Option<Rect> {
        let viewport = tree.enclosing_viewport(target, true)?;
        let render = tree.render_id(viewport.element)?;
        let RenderKind::Scroll {
            controller,
            axis,
            reverse,
            ..
        } = tree.render_object_kind(render)?
        else {
            return None;
        };
        let (_, size) = tree.element_geometry(viewport.element)?;
        let minimum = controller.min_offset();
        let maximum = controller.max_offset();
        let pixels = controller.offset();
        let leading = if *reverse {
            maximum - pixels
        } else {
            pixels - minimum
        };
        let travel = maximum - minimum;
        let (origin, extent) = match axis {
            Axis::Horizontal => (
                Offset::new(-leading, 0.),
                Size::maybe_new(size.width + travel, size.height)?,
            ),
            Axis::Vertical => (
                Offset::new(0., -leading),
                Size::maybe_new(size.width, size.height + travel)?,
            ),
        };
        Some(Rect::from_origin_size(origin, extent))
    }

    /// Calculates a reveal with an explicit requested axis. The nearest
    /// one-dimensional viewport always uses its own axis, even when the
    /// caller requests the cross axis, as in Flutter.
    #[must_use]
    pub fn get_offset_to_reveal_with_axis(
        tree: &WidgetTree,
        target: ElementId,
        alignment: f32,
        rect: Option<Rect>,
        axis: Axis,
    ) -> Option<RevealedOffset> {
        Self::query_reveal(tree, target, alignment, rect, Some(axis))
    }

    /// Reveals a top-level persistent header itself, without a descendant
    /// target. The index is relative to the viewport's sliver list in its
    /// latest completed layout; an explicit rectangle uses the header's
    /// presented content coordinates.
    ///
    /// Returns the number of viewports that move, which may be zero even
    /// when the header expands. Returns `None` if the indexed header has
    /// no presented content or its layout is not ready.
    pub fn show_persistent_header_on_screen(
        tree: &WidgetTree,
        viewport: ElementId,
        sliver_index: usize,
        options: ShowOnScreen,
    ) -> Option<usize> {
        tree.viewport_persistent_header_settings(viewport, sliver_index)?;
        let child = tree.viewport_persistent_header_content(viewport, sliver_index)?;
        Some(Self::show_on_screen(tree, child, options))
    }

    /// Reveals the target with the least scroll movement in each enclosing
    /// viewport, innermost first. An oversized target keeps its currently
    /// visible portion if the position is already between the two aligned
    /// edges. A viewport that disallows implicit scrolling is left unchanged
    /// and passes the original rectangle on to its ancestors.
    ///
    /// Call after layout. For nested standard viewports, each outer viewport
    /// receives the inner viewport's projected target rectangle. Returns
    /// the number of viewports asked to move; a floating header can also
    /// expand without moving its viewport. A wheel centers the target row.
    /// A two-dimensional viewport may move both its positions and counts
    /// as one affected viewport.
    pub fn show_on_screen(tree: &WidgetTree, target: ElementId, options: ShowOnScreen) -> usize {
        let Some((_, size)) = tree.element_geometry(target) else {
            return 0;
        };
        let mut request = options
            .rect
            .unwrap_or_else(|| Rect::from_origin_size(Offset::ZERO, size));
        let mut object = target;
        let mut ancestor_cursor = target;
        let mut moves = Vec::new();
        let mut extra_grid_positions = 0;

        while let Some(viewport) = tree.enclosing_viewport(ancestor_cursor, true) {
            ancestor_cursor = viewport.element;
            if viewport.cross.is_some() {
                let before = moves.len();
                let Some(rect) = tree.show_grid_rectangle(&viewport, object, request, &mut moves)
                else {
                    moves.truncate(before);
                    break;
                };
                extra_grid_positions += (moves.len() - before).saturating_sub(1);
                object = viewport.element;
                request = rect;
                continue;
            }
            if viewport.centered_wheel {
                let Some(revealed) = tree.reveal_in_wheel(viewport.element, object, request) else {
                    break;
                };
                if revealed.offset != viewport.controller.offset() {
                    moves.push((viewport.controller, revealed.offset));
                }
                object = viewport.element;
                request = revealed.rect;
                continue;
            }
            let sliver_rect = tree.reveal_in_sliver(viewport.element, object, request, &options);
            if !viewport.physics.allows_implicit_scrolling() {
                if let Some(rect) = sliver_rect {
                    object = viewport.element;
                    request = rect;
                }
                continue;
            }
            let Some((_, size)) = tree.element_geometry(viewport.element) else {
                break;
            };
            let Some(rect) =
                sliver_rect.or_else(|| tree.rect_in_viewport(object, request, viewport.element))
            else {
                break;
            };
            let pixels = viewport.controller.offset();
            let sliver = tree.reveal_sliver_for_rect(&viewport, object, rect);
            let aligned = |alignment| {
                offset_to_reveal(
                    rect,
                    size,
                    viewport.axis,
                    viewport.reverse,
                    pixels,
                    alignment,
                    sliver,
                )
            };
            let start = aligned(0.);
            let end = aligned(1.);
            if !start.is_finite() || !end.is_finite() {
                break;
            }
            let target = pixels.clamp(start.min(end), start.max(end));
            let min = viewport.controller.min_offset();
            let max = viewport.controller.max_offset().max(min);
            let target = target.clamp(min, max);
            if target != pixels {
                moves.push((viewport.controller.clone(), target));
            }
            object = viewport.element;
            request = project_revealed_rect(rect, viewport.axis, viewport.reverse, pixels, target);
        }
        let count = moves.len() - extra_grid_positions;
        for (controller, offset) in moves {
            if options.duration.is_zero() {
                controller.reveal_at(offset);
            } else {
                controller.animate_to(offset, options.duration, options.curve.clone());
            }
        }
        count
    }

    /// Scrolls every viewport enclosing `element` so it becomes visible
    /// (Flutter `Scrollable.ensureVisible`, `widgets/scrollable.dart:491-531`).
    ///
    /// Viewports are visited innermost first. The innermost reveals the
    /// element's whole box; each outer viewport reveals the enclosing inner
    /// viewport, aiming at the part of it where the element sits
    /// (`ScrollPosition.ensureVisible`'s `targetRenderObject`, which keeps the
    /// first target as visible as possible; flutter/flutter#65100). As in
    /// Flutter, every target is computed from the geometry of the last
    /// completed layout, before any viewport moves.
    ///
    /// Each target is clamped to the viewport's scroll range. A viewport
    /// already at its target is left alone; otherwise it jumps (zero
    /// duration) or animates with [`ScrollController::animate_to`]. Returns
    /// how many viewports were asked to move.
    ///
    /// Call it after layout. A sequential sliver viewport accounts for
    /// its preceding pinned slivers and a wheel centers the target row.
    /// A two-dimensional scroll view aligns both positions independently
    /// against the same target and counts as one affected viewport.
    pub fn ensure_visible(tree: &WidgetTree, element: ElementId, options: EnsureVisible) -> usize {
        let Some((_, target_size)) = tree.element_geometry(element) else {
            return 0;
        };
        let mut moves = Vec::new();
        let mut extra_grid_positions = 0;
        let mut object = element;
        let mut first_target: Option<(ElementId, Size)> = None;
        while let Some(viewport) = tree.enclosing_viewport(object, false) {
            let Some((_, viewport_size)) = tree.element_geometry(viewport.element) else {
                break;
            };
            let Some((_, object_size)) = tree.element_geometry(object) else {
                break;
            };
            if viewport.centered_wheel {
                let Some((_, offset, _)) = tree.wheel_reveal_geometry(viewport.element, object)
                else {
                    break;
                };
                let controller = viewport.controller;
                let pixels = controller.offset();
                let offset = offset.clamp(controller.min_offset(), controller.max_offset());
                let offset = match options.alignment_policy {
                    ScrollPositionAlignmentPolicy::Explicit => offset,
                    ScrollPositionAlignmentPolicy::KeepVisibleAtEnd => offset.max(pixels),
                    ScrollPositionAlignmentPolicy::KeepVisibleAtStart => offset.min(pixels),
                };
                if offset != pixels {
                    moves.push((controller, offset));
                }
                first_target.get_or_insert((element, target_size));
                object = viewport.element;
                continue;
            }
            // `ScrollPosition.ensureVisible`: with a recorded first target the
            // revealed rectangle is that target's box, clipped to the size of
            // the object being revealed (`object.paintBounds.intersect(
            // targetRenderObject.paintBounds)`), carried into the object.
            // _PagePosition drops targetRenderObject when an inner view
            // already handled it. Align the whole enclosing page instead
            // of dragging a cell inside it to the far edge of the pager.
            let preserved_target = if viewport.physics.page_geometry_fraction().is_some() {
                None
            } else {
                first_target
            };
            let rect = match preserved_target {
                Some((target, size)) => tree.rect_in_viewport(
                    target,
                    Rect::from_origin_size(
                        Offset::ZERO,
                        Size::new(
                            size.width.min(object_size.width),
                            size.height.min(object_size.height),
                        ),
                    ),
                    viewport.element,
                ),
                None => tree.rect_in_viewport(
                    object,
                    Rect::from_origin_size(Offset::ZERO, object_size),
                    viewport.element,
                ),
            };
            let Some(rect) = rect else {
                break;
            };
            let before = moves.len();
            let sliver = tree.reveal_sliver_for_rect(&viewport, object, rect);
            for (controller, axis, reverse, _) in viewport.positions() {
                let pixels = controller.offset();
                let min = controller.min_offset().min(0.0);
                let max = controller.max_offset().max(0.0);
                let reveal = |alignment| {
                    offset_to_reveal(
                        rect,
                        viewport_size,
                        axis,
                        reverse,
                        pixels,
                        alignment,
                        sliver,
                    )
                    .clamp(min, max)
                };
                // Flutter swaps the keep-visible policies for a reversed position.
                let policy = match (reverse, options.alignment_policy) {
                    (true, ScrollPositionAlignmentPolicy::KeepVisibleAtEnd) => {
                        ScrollPositionAlignmentPolicy::KeepVisibleAtStart
                    }
                    (true, ScrollPositionAlignmentPolicy::KeepVisibleAtStart) => {
                        ScrollPositionAlignmentPolicy::KeepVisibleAtEnd
                    }
                    (_, policy) => policy,
                };
                let target = match policy {
                    ScrollPositionAlignmentPolicy::Explicit => reveal(options.alignment),
                    ScrollPositionAlignmentPolicy::KeepVisibleAtEnd => reveal(1.0).max(pixels),
                    ScrollPositionAlignmentPolicy::KeepVisibleAtStart => reveal(0.0).min(pixels),
                };
                if target != pixels {
                    moves.push((controller.clone(), target));
                }
            }
            extra_grid_positions += (moves.len() - before).saturating_sub(1);
            first_target.get_or_insert((element, target_size));
            object = viewport.element;
        }
        let count = moves.len() - extra_grid_positions;
        for (controller, target) in moves {
            if options.duration.is_zero() {
                controller.jump_to(target);
            } else {
                controller.animate_to(target, options.duration, options.curve.clone());
            }
        }
        count
    }
}
