//! Constraint propagation, retained layout, transforms, and viewport geometry.

use super::*;

mod behavior;
pub(super) mod dependencies;
mod dry_baseline;
pub(super) mod flex_measure;
mod intrinsics;
#[cfg(debug_assertions)]
mod parent_data_diagnostics;
mod render_box;

use super::rendering::{
    fitted_transform, resolve_transform, transform_around, transform_around_alignment,
};
use super::text::with_text_field_display;

fn list_body_dry_constraints(axis: Axis, bounds: Constraints) -> Option<(f32, Constraints)> {
    match axis {
        Axis::Horizontal if !bounds.is_width_bounded() && bounds.is_height_bounded() => {
            let height = bounds.max_height();
            Some((height, Constraints::new(0., f32::INFINITY, height, height)))
        }
        Axis::Vertical if !bounds.is_height_bounded() && bounds.is_width_bounded() => {
            let width = bounds.max_width();
            Some((width, Constraints::new(width, width, 0., f32::INFINITY)))
        }
        _ => None,
    }
}

fn fitted_box_layout_size(fit: ImageFit, constraints: Constraints, child: Size) -> Size {
    // ScaleDown sizes against the upper bounds before applying minimums;
    // unlike the other fits, a minimum does not grow the other axis.
    if fit == ImageFit::ScaleDown {
        constraints.constrain(
            constraints
                .loosen()
                .constrain_preserving_aspect_ratio(child),
        )
    } else {
        constraints.constrain_preserving_aspect_ratio(child)
    }
}

impl WidgetTree {
    /// A paint-only box effect shares the child's layout bounds and baseline.
    fn layout_baseline_proxy(
        &mut self,
        id: RenderObjectId,
        child: Option<RenderObjectId>,
        constraints: Constraints,
    ) -> Result<(Size, ChildOffsets), TreeError> {
        let (size, (alphabetic, ideographic), offsets) = if let Some(child) = child {
            self.layout_render(child, constraints)?;
            let child = self.render_live(child, "box proxy child remains live");
            (
                constraints.constrain(child.size),
                child.shifted_baseline_metrics(0.0),
                ChildOffsets::One(Offset::ZERO),
            )
        } else {
            (
                constraints.smallest(),
                (None, None),
                ChildOffsets::default(),
            )
        };
        self.render_live_mut(id, "box proxy remains live")
            .set_baseline_metrics(alphabetic, ideographic);
        Ok((size, offsets))
    }
}

fn wheel_band_pieces(
    band: &crate::advanced_scrolling::WheelBandPaint,
    viewport: Size,
    flat: incular_core::Rect,
    source_y: f32,
    angle: f32,
) -> (
    incular_core::Matrix4,
    crate::WheelMatrix,
    Option<incular_rendering::ProjectivePieces>,
) {
    use incular_core::{Matrix4, Rect};
    let cylinder = band
        .projection
        .transform_for(viewport, angle, false, 1., false);
    let flat_to_paint = cylinder.multiply(crate::WheelMatrix::translation(
        0.,
        source_y - flat.origin.y,
        0.,
    ));
    let scaled_extent = flat.size.height * band.magnification;
    let top = (viewport.height - scaled_extent) * 0.5;
    let bottom = top + scaled_extent;
    let pieces = (flat.origin.y >= top - scaled_extent && flat.origin.y <= bottom).then(|| {
        let rect = |y, height: f32| {
            Rect::from_origin_size(
                Offset::new(0., y),
                Size::new(viewport.width, height.max(0.)),
            )
        };
        let primary_clip = if flat.origin.y <= top {
            rect(0., top)
        } else {
            rect(bottom, top)
        };
        let magnify = band
            .projection
            .transform_for(viewport, 0., true, band.magnification, true);
        let band_matrix = Matrix4::from_columns(magnify.values.map(f64::from)).multiply(
            Matrix4::translation(0., f64::from(flat.origin.y - source_y), 0.),
        );
        incular_rendering::ProjectivePieces {
            primary_clip,
            band: rect(top, scaled_extent),
            band_matrix,
        }
    });
    (
        Matrix4::from_columns(cylinder.values.map(f64::from)),
        flat_to_paint,
        pieces,
    )
}

/// Whether `node` is an expanding viewport under tight constraints. Nothing
/// below it can change its parent's geometry, so it is laid out by itself.
fn is_viewport_boundary(node: &RenderNode) -> bool {
    matches!(node.object.kind(), RenderKind::SliverViewport { config } if !config.shrink_wrap)
        && node.parent.is_some()
        && node.constraints.is_some_and(|bounds| {
            bounds.min_width() == bounds.max_width() && bounds.min_height() == bounds.max_height()
        })
}

/// The marks a node keeps everything above it to have while it carries the
/// current [`WidgetTree::marked_paths`] period.
const MARKED_PATH: DirtyFlags = DirtyFlags::LAYOUT.union(DirtyFlags::PAINT);

/// A builder whose layout is running.
#[derive(Clone, Copy, Debug)]
pub(super) struct BuilderLayout {
    render: RenderObjectId,
    /// Marks that the builder and everything above it are known to have, up
    /// to the root or the boundary being laid out by itself.
    marked: DirtyFlags,
}

/// Width negotiation shared by dry and live RenderEditable layout.
struct EditableWidthPlan {
    available: f32,
    probe: f32,
    shrink: bool,
    inset: f32,
    padding: f32,
}

impl EditableWidthPlan {
    fn new(field: &TextFieldRender, constraints: Constraints) -> Self {
        let shrink = !field.force_line && field.desired.width == 0.;
        let requested = if field.desired.width > 0. {
            field.desired.width
        } else if constraints.is_width_bounded() || shrink {
            constraints.max_width()
        } else {
            260.
        };
        let available = requested.clamp(constraints.min_width(), constraints.max_width());
        let probe = if shrink && field.text_width_basis == incular_text::TextWidthBasis::Parent {
            f32::INFINITY
        } else {
            available
        };
        let padding = field.content_padding.horizontal();
        Self {
            available,
            probe,
            shrink,
            padding,
            inset: padding + super::text::editable_caret_margin(field),
        }
    }

    fn text_width(&self, box_width: f32) -> Option<f32> {
        box_width
            .is_finite()
            .then(|| (box_width - self.inset).max(0.))
    }

    fn finish_width(&self, metrics: incular_text::TextMetrics, constraints: Constraints) -> f32 {
        if !self.shrink {
            return self.available;
        }
        // Only the paragraph maximum reserves the caret gutter before
        // shaping. A 100 px minimum can become a 103 px editable.
        let minimum = (constraints.min_width() - self.padding)
            .max(0.)
            .min((self.available - self.inset).max(0.));
        (metrics.size.width.max(minimum) + self.inset)
            .clamp(constraints.min_width(), constraints.max_width())
    }
}

fn editable_size_for_metrics(
    field: &TextFieldRender,
    constraints: Constraints,
    width: f32,
    metrics: incular_text::TextMetrics,
) -> Size {
    let line_height = if field.max_lines == Some(1) && !field.multiline {
        metrics.size.height.max(1.)
    } else {
        metrics.line_height.max(1.)
    };
    let minimum_lines = field.min_lines.or(field.max_lines).unwrap_or(1).max(1) as f32;
    let padding = field.content_padding.vertical();
    let minimum_height = line_height * minimum_lines + padding;
    let content_height = metrics.size.height.max(line_height);
    let height = if field.desired.height > 0. {
        field.desired.height
    } else if field.expands && constraints.is_height_bounded() {
        constraints.max_height()
    } else if field.multiline {
        field.max_lines.map_or(content_height, |lines| {
            content_height.min(line_height * lines as f32)
        }) + padding
    } else {
        content_height + padding
    };
    constraints.constrain(Size::new(width, height.max(minimum_height)))
}

fn editable_paragraph_options(
    engine: &mut TextEngine,
    field: &TextFieldRender,
    width: Option<f32>,
) -> TextLayoutOptions {
    let strut = field
        .strut
        .as_deref()
        .map(|strut| engine.resolve_strut(strut, &field.style));
    TextLayoutOptions::new(
        width,
        rendering::physical_text_align(field.text_align, field.text_direction),
    )
    .text_direction(field.text_direction)
    .soft_wrap(field.multiline)
    .max_lines(if field.multiline {
        None
    } else {
        field.max_lines
    })
    .height_behavior(field.text_height_behavior.unwrap_or_default())
    .strut(strut)
}

fn transformed_unconstrained_bounds(
    parent: Constraints,
    constrained_axis: Option<Axis>,
    transform: Option<&ConstraintMapper>,
) -> Result<Constraints, ConstraintMappingError> {
    match transform {
        Some(transform) => transform.apply(parent),
        None => Ok(unconstrained_constraints(parent, constrained_axis)),
    }
}

fn constraint_measurement_key(bounds: Constraints) -> BoxConstraintKey {
    [
        bounds.min_width(),
        bounds.max_width(),
        bounds.min_height(),
        bounds.max_height(),
    ]
    .map(|extent| if extent == 0. { 0 } else { extent.to_bits() })
}

#[derive(Clone, Copy)]
enum ConstraintMeasurement {
    Dry,
    Layout,
}

pub(super) fn project_paint_matrix_rect(matrix: incular_core::Matrix4, local: Rect) -> Rect {
    let x = f64::from(local.origin.x);
    let y = f64::from(local.origin.y);
    let right = x + f64::from(local.size.width);
    let bottom = y + f64::from(local.size.height);
    let values = matrix.columns();
    let camera_weight = |x, y| values[3] * x + values[7] * y + values[15];
    if [(x, y), (right, y), (x, bottom), (right, bottom)]
        .into_iter()
        .any(|(x, y)| {
            let weight = camera_weight(x, y);
            !weight.is_finite() || weight <= 0.
        })
    {
        return Rect::default();
    }
    let bounds = matrix.transform_rect(incular_core::Rect64::new(x, y, right, bottom));
    let origin = Offset::new(bounds.x0 as f32, bounds.y0 as f32);
    if let Some(size) = Size::maybe_new(bounds.width() as f32, bounds.height() as f32)
        && origin.x.is_finite()
        && origin.y.is_finite()
    {
        Rect::from_origin_size(origin, size)
    } else {
        Rect::default()
    }
}

impl WidgetTree {
    pub(super) fn sync_viewport_restoration(
        &mut self,
        viewport: ElementId,
        controller: &ScrollController,
        bucket: Option<&incular_core::RestorationScope>,
        page_fraction: Option<f32>,
    ) {
        let Some(element) = self.elements.get_mut(viewport.0) else {
            return;
        };
        if bucket.is_none() && element.scrolling_state.is_none() {
            return;
        }
        let binding = &mut element.scrolling_state_mut().restoration;
        match (&*binding, bucket) {
            (None, None) => return,
            (Some(binding), Some(scope))
                if binding.scope.same_location(scope)
                    && &binding.controller == controller
                    && binding.page_fraction == page_fraction =>
            {
                return;
            }
            _ => {}
        }
        drop(binding.take());
        *binding = bucket.map(|scope| {
            let key =
                incular_core::RestorationKey::new("offset").expect("fixed viewport offset key");
            controller.bind_viewport_restoration(scope.clone(), key.clone(), page_fraction);
            Box::new(ViewportRestorationBinding {
                scope: scope.clone(),
                controller: controller.clone(),
                key,
                page_fraction,
            })
        });
    }

    /// A constraint transformer is a function of its input bounds. Share the
    /// successful mapping between dry measurement and real layout, but
    /// invalidate it whenever the corresponding render object is dirtied.
    fn memoized_unconstrained_bounds(
        &self,
        id: RenderObjectId,
        bounds: Constraints,
        constrained_axis: Option<Axis>,
        transform: Option<&ConstraintMapper>,
        measurement: ConstraintMeasurement,
    ) -> Result<Constraints, ConstraintMappingError> {
        let Some(transform) = transform else {
            return Ok(unconstrained_constraints(bounds, constrained_axis));
        };
        let key = constraint_measurement_key(bounds);
        let last_layout = {
            let memos = self.render_measurements.borrow();
            memos.get(&id).and_then(|memo| {
                if let Some(&mapped) = memo.dry_mapped_bounds.get(&key) {
                    return Some((mapped, true));
                }
                memo.last_layout_mapping
                    .filter(|(last, _)| *last == key)
                    .map(|(_, mapped)| (mapped, false))
            })
        };
        let mapped = match last_layout {
            Some((mapped, in_dry_cache)) => {
                if in_dry_cache || matches!(measurement, ConstraintMeasurement::Layout) {
                    return Ok(mapped);
                }
                mapped
            }
            None => transformed_unconstrained_bounds(bounds, constrained_axis, Some(transform))?,
        };
        let mut memos = self.render_measurements.borrow_mut();
        let memo = memos.entry(id).or_default();
        match measurement {
            ConstraintMeasurement::Dry => {
                memo.dry_mapped_bounds.insert(key, mapped);
            }
            // A resized/animated viewport has arbitrarily many consecutive
            // constraints. Only explicit dry probes need a multi-key cache.
            ConstraintMeasurement::Layout => memo.last_layout_mapping = Some((key, mapped)),
        }
        Ok(mapped)
    }
}

fn transformed_unconstrained_intrinsic_probe(
    axis: Axis,
    cross: f32,
    constrained_axis: Option<Axis>,
    transform: Option<&ConstraintMapper>,
) -> Result<Constraints, ConstraintMappingError> {
    let probe = match axis {
        Axis::Horizontal => Constraints::at_most(f32::INFINITY, cross),
        Axis::Vertical => Constraints::at_most(cross, f32::INFINITY),
    };
    let transformed = transformed_unconstrained_bounds(probe, constrained_axis, transform)?;
    // RenderConstraintsTransformBox forwards only the transformed
    // maximum of the other axis, not any requested bound on this result.
    Ok(match axis {
        Axis::Horizontal => Constraints::at_most(f32::INFINITY, transformed.max_height()),
        Axis::Vertical => Constraints::at_most(transformed.max_width(), f32::INFINITY),
    })
}

fn fitted_additional_constraints(
    parent: Constraints,
    additional: Constraints,
    (fill_width, fill_height): (bool, bool),
) -> Constraints {
    let bounds = widget::enforced_constraints(parent, additional);
    if !fill_width && !fill_height {
        return bounds;
    }
    let (min_width, max_width) = if fill_width && parent.is_width_bounded() {
        (parent.max_width(), parent.max_width())
    } else {
        (bounds.min_width(), bounds.max_width())
    };
    let (min_height, max_height) = if fill_height && parent.is_height_bounded() {
        (parent.max_height(), parent.max_height())
    } else {
        (bounds.min_height(), bounds.max_height())
    };
    Constraints::new(min_width, max_width, min_height, max_height)
}

fn limited_child_constraints(parent: Constraints, max_width: f32, max_height: f32) -> Constraints {
    let max_width = if parent.is_width_bounded() {
        parent.max_width()
    } else {
        max_width.max(parent.min_width())
    };
    let max_height = if parent.is_height_bounded() {
        parent.max_height()
    } else {
        max_height.max(parent.min_height())
    };
    Constraints::new(
        parent.min_width(),
        max_width,
        parent.min_height(),
        max_height,
    )
}

fn preview_unbounded_axis(
    constraints: Constraints,
    width: bool,
    height: bool,
) -> Option<&'static str> {
    if width && !constraints.is_width_bounded() {
        Some("width")
    } else if height && !constraints.is_height_bounded() {
        Some("height")
    } else {
        None
    }
}

/// WidgetSpan's render wrapper divides the paragraph's width constraint
/// before measuring its child and constrains again after scaling its size.
fn inline_scaler_child_bounds(constraints: Constraints, scale: f32) -> Constraints {
    let max_width = if scale == 0. {
        f32::INFINITY
    } else {
        constraints.max_width() / scale
    };
    Constraints::at_most(max_width, f32::INFINITY)
}

fn scaled_inline_size(size: Size, constraints: Constraints, scale: f32) -> Size {
    constraints.constrain(Size::new(size.width * scale, size.height * scale))
}

/// Child placements a layout behavior returns, parallel to its children.
/// Most render objects have at most one child, so a single offset stays
/// inline instead of costing an allocation per node on every relayout.
#[derive(Debug)]
pub(super) enum ChildOffsets {
    One(Offset),
    /// Two children, as a widget and an overlay or decoration sibling.
    Two(Offset, Offset),
    Many(Vec<Offset>),
}

impl ChildOffsets {
    /// Appends an offset; only a third offset allocates.
    pub(super) fn push(&mut self, offset: Offset) {
        *self = match std::mem::take(self) {
            Self::Many(mut offsets) if !offsets.is_empty() => {
                offsets.push(offset);
                Self::Many(offsets)
            }
            Self::Many(_) => Self::One(offset),
            Self::One(first) => Self::Two(first, offset),
            Self::Two(first, second) => Self::Many(vec![first, second, offset]),
        };
    }
}

impl Default for ChildOffsets {
    fn default() -> Self {
        Self::Many(Vec::new())
    }
}

impl From<Vec<Offset>> for ChildOffsets {
    fn from(offsets: Vec<Offset>) -> Self {
        Self::Many(offsets)
    }
}

impl FromIterator<Offset> for ChildOffsets {
    fn from_iter<I: IntoIterator<Item = Offset>>(iter: I) -> Self {
        let mut iter = iter.into_iter();
        let Some(first) = iter.next() else {
            return Self::default();
        };
        let Some(second) = iter.next() else {
            return Self::One(first);
        };
        let Some(third) = iter.next() else {
            return Self::Two(first, second);
        };
        let mut offsets = Vec::with_capacity(iter.size_hint().0.saturating_add(3));
        offsets.push(first);
        offsets.push(second);
        offsets.push(third);
        offsets.extend(iter);
        Self::Many(offsets)
    }
}

impl IntoIterator for ChildOffsets {
    type Item = Offset;
    type IntoIter = std::iter::Chain<
        std::iter::Flatten<std::array::IntoIter<Option<Offset>, 2>>,
        std::vec::IntoIter<Offset>,
    >;

    fn into_iter(self) -> Self::IntoIter {
        match self {
            Self::One(offset) => [Some(offset), None].into_iter().flatten().chain(Vec::new()),
            Self::Two(first, second) => [Some(first), Some(second)]
                .into_iter()
                .flatten()
                .chain(Vec::new()),
            Self::Many(offsets) => [None, None].into_iter().flatten().chain(offsets),
        }
    }
}

impl WidgetTree {
    pub fn mark_paint(&mut self, id: ElementId) -> Result<(), TreeError> {
        let render = self.render_id(id).ok_or(TreeError::MissingElement(id))?;
        self.mark_render_dirty(render, DirtyFlags::PAINT, false);
        Ok(())
    }
    /// Whether this tree emits debug per-render-object layout spans.
    #[must_use]
    pub fn debug_profile_layouts_enabled(&self) -> bool {
        #[cfg(debug_assertions)]
        return self.debug_profile_layouts;
        #[cfg(not(debug_assertions))]
        false
    }

    /// Enables debug layout spans without invalidating layout.
    pub fn set_debug_profile_layouts(&mut self, enabled: bool) {
        #[cfg(debug_assertions)]
        {
            self.debug_profile_layouts = enabled;
        }
        #[cfg(not(debug_assertions))]
        let _ = enabled;
    }

    pub fn layout(&mut self, constraints: Constraints) -> Result<(), TreeError> {
        self.layout_pass(constraints, false)
    }

    /// The runtime may reuse geometry, unlike an explicit layout request
    /// (which must still profile cached nodes). Poll externally owned sources
    /// in their normal order and only once, including on a dirty frame.
    #[doc(hidden)]
    pub fn layout_for_frame(&mut self, constraints: Constraints) -> Result<(), TreeError> {
        let mut polled = false;
        if self.can_retain_frame_layout(constraints) {
            self.refresh_text_fields();
            self.refresh_sliver_ranges();
            self.refresh_advanced_scroll_ranges();
            polled = true;
            if self.root_layout_is_current(constraints) {
                self.diagnostics.layout_cache_hits += 1;
                self.refresh_focus_geometry(false);
                return Ok(());
            }
        }
        let _span = tracing::info_span!("incular.layout").entered();
        self.layout_pass(constraints, polled)
    }

    fn root_layout_is_current(&self, constraints: Constraints) -> bool {
        self.pending_layout_boundaries.is_empty()
            && self
                .root
                .and_then(|id| self.render_id(id))
                .and_then(|id| self.renders.get(id.0))
                .is_some_and(|node| {
                    node.constraints == Some(constraints)
                        && !node.dirty.contains(DirtyFlags::LAYOUT)
                })
    }

    fn can_retain_frame_layout(&self, constraints: Constraints) -> bool {
        // Even an otherwise clean tree can owe a retirement, a portal
        // placement, or a notification. Do not consume any of those queues
        // speculatively. Revision cells belong to individual builders;
        // another window may have consumed the thread-wide wakeup.
        let tracked = &self.tracked;
        self.root_layout_is_current(constraints)
            && !self.debug_profile_layouts_enabled()
            && self.departures.done.borrow().is_empty()
            && !self.dependency_root.has_dirty_consumers()
            && tracked.pending_static_scope_updates.is_empty()
            && !self.has_pending_application_fonts()
            && self.automatic_keep_alives.is_empty()
            && !tracked.stateful_revisions_stale
            && tracked.stateful_revisions_resets == super::layout_builder_resets()
            && tracked
                .stateful_revisions
                .iter()
                .all(|entry| entry.revision.get() == entry.seen)
            && self.preview_layout_reports.is_empty()
            && self.pending_preview_error_cards.is_empty()
            && tracked.transient_portals.is_empty()
            && self.overlay_portal_leases.is_empty()
            && self.transient_placements.is_empty()
            && self.native_transient_presentations.is_empty()
            && self.view_space_overlay_roots.is_empty()
            && self.projected_view_overlay_roots.is_empty()
            && self.layout_overlay_popups.is_empty()
            && self.rendered_overlay_spaces.is_empty()
            && self.measured_overlay_slots.is_empty()
            && self.global_keys.parked.is_empty()
            && self.retiring_image_streams.is_empty()
            && (!cfg!(debug_assertions) || tracked.raw_scrollbars.is_empty())
            && tracked.selection_boundaries.is_empty()
            && !tracked.notification_subscriptions_dirty
    }

    fn layout_pass(&mut self, constraints: Constraints, polled: bool) -> Result<(), TreeError> {
        let demand_before_layout = self.painter_semantics_revision();
        let result = self.layout_transaction(constraints, polled).and_then(|()| {
            // A LayoutBuilder can mount or remove a debugger after an
            // earlier painter sibling was laid out. Flush the demand-driven
            // invalidation before publishing or painting this frame.
            if demand_before_layout != self.painter_semantics_revision()
                && self.has_dirty_dependencies()
            {
                self.layout_transaction(constraints, false)?;
            }
            Ok(())
        });
        // New providers resolve while builders materialize in layout.
        // Once this transaction ends, an unobserved source is no longer
        // discoverable through a retired mount's live cache entry.
        self.retiring_image_streams.clear();
        result
    }

    fn layout_transaction(
        &mut self,
        constraints: Constraints,
        polled: bool,
    ) -> Result<(), TreeError> {
        let _phase_guard = self.guard_phase_root(FramePhase::Layout);
        // Exits that settled since the last frame leave the tree first.
        self.finish_departures();
        // Runtime-owned environment fields and inherited scopes share the same
        // exact dependency tracker. Drain those invalidations before consulting
        // retained layout caches so an environment-dependent LayoutBuilder can
        // rematerialize without forcing unrelated subtree rebuilds.
        self.apply_inherited_invalidations();
        self.refresh_static_scope_updates()?;
        self.refresh_application_fonts();
        if !polled {
            self.refresh_text_fields();
        }
        self.apply_automatic_keep_alive_changes();
        self.refresh_stateful_layout_builders(true)?;
        if !polled {
            self.refresh_sliver_ranges();
            self.refresh_advanced_scroll_ranges();
        }
        self.preview_layout_reports.clear();
        for element in std::mem::take(&mut self.pending_preview_error_cards) {
            if let Some(node) = self.elements.get_mut(element.0)
                && let Some(state) = node.auxiliary_state.as_ref()
                && state.preview_layout_failure.is_some()
            {
                node.expire_layout_builder_child();
                let render = node.render;
                self.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
            }
        }
        if let Some(root) = self.root.and_then(|id| self.render_id(id)) {
            let mut overlap_epoch = crate::scrolling::overlap_layout_epoch();
            self.layout_from_root(root, constraints)?;
            // An absorber publishes during layout. Its injector may be
            // inside a retained body whose constraints did not change and
            // whose cached layout therefore ran before seeing the producer.
            // Refresh only on an actual publication, before paint and hits.
            for _ in 0..4 {
                let next = crate::scrolling::overlap_layout_epoch();
                if next == overlap_epoch {
                    break;
                }
                overlap_epoch = next;
                self.refresh_sliver_ranges();
                if !self
                    .renders
                    .get(root.0)
                    .is_some_and(|node| node.dirty.contains(DirtyFlags::LAYOUT))
                    && self.pending_layout_boundaries.is_empty()
                {
                    break;
                }
                self.layout_from_root(root, constraints)?;
            }
        } else {
            self.pending_layout_boundaries.clear();
        }
        self.resolve_transient_placements(constraints)?;
        // New descendants can request retention during their first build.
        self.apply_automatic_keep_alive_changes();
        // Builders have materialized: a global-keyed element nobody took
        // over in this frame is gone.
        self.finalize_parked_global_elements();
        #[cfg(debug_assertions)]
        self.validate_visible_scrollbar_positions()?;
        self.refresh_selection_states();
        self.refresh_notification_listeners();
        self.refresh_focus_geometry(false);
        Ok(())
    }

    /// Lays out from `root`, then every boundary that stopped a relayout
    /// request below it, until no boundary passes a change on to its parent
    /// and none is left. A boundary's layout can queue another: a lazy list
    /// item it builds may change a child list below a tight node.
    fn layout_from_root(
        &mut self,
        root: RenderObjectId,
        constraints: Constraints,
    ) -> Result<(), TreeError> {
        loop {
            self.layout_render(root, constraints)?;
            if !self.flush_layout_boundaries(root)? && self.pending_layout_boundaries.is_empty() {
                return Ok(());
            }
        }
    }

    /// Re-lays out each pending boundary with its stored constraints.
    /// Returns whether one changed what its parent reads (its size or
    /// baselines), which marks the parent and needs another pass.
    fn flush_layout_boundaries(&mut self, root: RenderObjectId) -> Result<bool, TreeError> {
        if self.pending_layout_boundaries.is_empty() {
            return Ok(false);
        }
        let mut escalated = false;
        let mut ordered: Vec<_> = self.pending_layout_boundaries.iter().copied().collect();
        ordered
            .sort_by_cached_key(|id| self.layout_boundary_depth(*id, root).unwrap_or(usize::MAX));
        for id in ordered {
            if !self.pending_layout_boundaries.remove(&id) {
                // An ancestor's layout already reached this boundary.
                continue;
            }
            self.end_marked_path(id);
            if let Some(popup) = self.popup_ancestor(id) {
                // A tight viewport inside a popup still waits for the anchor
                // and its new geometry, and what changed may resize the
                // popup. Let placement reach it.
                self.retain_boundary_layout_dirty(id, Some(popup));
                continue;
            }
            if self.layout_boundary_depth(id, root).is_none() {
                // A kept-alive sliver child can go off-screen after this
                // work was queued. Preserve dirtiness up to that parked row.
                self.retain_boundary_layout_dirty(id, None);
                continue;
            }
            let Some((constraints, before)) = self
                .renders
                .get(id.0)
                .and_then(|node| Some((node.constraints?, parent_visible_layout(node))))
            else {
                continue;
            };
            self.flushing_layout_boundary = Some(id);
            let laid_out = self.layout_render(id, constraints);
            self.flushing_layout_boundary = None;
            // Requests during the flush ended here, below unmarked ancestors.
            self.end_marked_path(id);
            if let Err(error) = laid_out {
                self.pending_layout_boundaries.insert(id);
                return Err(error);
            }
            let node = self.render_live(id, "relayout boundary must remain live");
            let after = parent_visible_layout(node);
            if crate::render_box::ChildReads::ALL.changed(before, after)
                && let Some(parent) = node.parent
            {
                match child_layout_use(self.render_live(parent, "boundary parent must remain live"))
                {
                    ChildLayoutUse::Ignored => continue,
                    ChildLayoutUse::Paint => {
                        if after.0 != before.0 {
                            self.mark_render_paint(parent);
                        }
                        continue;
                    }
                    ChildLayoutUse::Baselines if after.1 == before.1 => continue,
                    ChildLayoutUse::Geometry
                        if dependencies::reads(
                            self.render_live(parent, "boundary parent"),
                            node,
                        )
                        .is_some_and(|mask| !mask.changed(before, after)) =>
                    {
                        continue;
                    }
                    _ => {}
                }
                self.mark_render_dirty(parent, DirtyFlags::LAYOUT, true);
                escalated = true;
            }
        }
        Ok(escalated)
    }

    /// Stop when the node's outer size is fixed, or the parent does
    /// not use that size in layout. Probes can read more than geometry;
    /// always report to them. Check baselines again after layout.
    fn is_relayout_boundary(&self, id: RenderObjectId) -> bool {
        let Some(node) = self.renders.get(id.0) else {
            return false;
        };
        let (Some(bounds), Some(parent)) = (node.constraints, node.parent) else {
            return false;
        };
        let tight =
            bounds.min_width() == bounds.max_width() && bounds.min_height() == bounds.max_height();
        !node.parked
            && (tight
                || fixed_alignment(node).is_some()
                || !matches!(
                    child_layout_use(self.render_live(parent, "layout parent must remain live")),
                    ChildLayoutUse::Geometry
                ))
    }

    /// Records that a probe read `id`'s measurements, which its next
    /// relayout request must then report to the parent.
    pub(super) fn note_measured(&self, id: RenderObjectId) {
        if let Some(node) = self.renders.get(id.0) {
            node.measured.set(true);
        }
        self.end_marked_path(id);
    }

    /// The open popup `id` is in, if any.
    fn popup_ancestor(&self, mut id: RenderObjectId) -> Option<RenderObjectId> {
        if self.tracked.transient_portals.is_empty() {
            return None;
        }
        loop {
            let node = self.renders.get(id.0)?;
            if node.parked {
                return None;
            }
            if matches!(node.object.kind(), RenderKind::Positioned { .. })
                && self.transient_popup_marker(id).is_some()
            {
                return Some(id);
            }
            id = node.parent?;
        }
    }

    fn is_deferred_popup(&self, id: RenderObjectId) -> bool {
        self.renders
            .get(id.0)
            .is_some_and(|node| matches!(node.object.kind(), RenderKind::Positioned { .. }))
            && self
                .transient_popup_marker(id)
                .is_some_and(|(scope, marker)| self.popup_uses_deferred_layout(scope, marker))
    }

    fn retain_boundary_layout_dirty(
        &mut self,
        mut current: RenderObjectId,
        stop_at: Option<RenderObjectId>,
    ) {
        while let Some(node) = self.renders.get_mut(current.0) {
            node.dirty.insert(DirtyFlags::LAYOUT);
            self.render_measurements.get_mut().remove(&current);
            if stop_at == Some(current) {
                break;
            }
            let Some(parent) = node.parent.filter(|_| !node.parked) else {
                break;
            };
            current = parent;
        }
    }

    /// Whether `id` is laid out under `root` with no parked ancestor and no
    /// ancestor builder that layout may rebuild. Such a rebuild can remove
    /// or replace `id`, so a builder below one rebuilds when layout reaches
    /// it, as Flutter builds dirty elements under a `LayoutBuilder` in that
    /// builder's own build scope.
    fn waits_for_no_ancestor_layout(&self, mut id: RenderObjectId, root: RenderObjectId) -> bool {
        while id != root {
            let Some(node) = self.renders.get(id.0) else {
                return false;
            };
            let Some(parent) = node.parent.filter(|_| !node.parked) else {
                return false;
            };
            id = parent;
            if self.layout_may_rebuild(id) {
                return false;
            }
        }
        true
    }

    /// Whether laying out `id` may run its builder: a builder whose last
    /// build was invalidated or whose revision moved, or a dirty builder
    /// whose constraints may change.
    fn layout_may_rebuild(&self, id: RenderObjectId) -> bool {
        let Some(node) = self.renders.get(id.0) else {
            return false;
        };
        if !node.dirty.contains(DirtyFlags::LAYOUT)
            || !matches!(node.object.kind(), RenderKind::LayoutBuilder)
        {
            return false;
        }
        let Some(element) = self
            .element_for_render(id)
            .and_then(|element| self.elements.get(element.0))
        else {
            return false;
        };
        let WidgetKind::LayoutBuilder {
            revision,
            constraint_dependent,
            ..
        } = element.widget.kind()
        else {
            return false;
        };
        *constraint_dependent
            || !element.layout_builder_current()
            || revision
                .as_ref()
                .is_some_and(|revision| revision.get() != element.layout_builder_revision())
    }

    fn layout_boundary_depth(&self, mut id: RenderObjectId, root: RenderObjectId) -> Option<usize> {
        let mut depth = 0;
        while id != root {
            let node = self.renders.get(id.0)?;
            if node.parked {
                return None;
            }
            id = node.parent?;
            depth += 1;
        }
        Some(depth)
    }

    /// Whether a host font change is waiting for the transient frame phase.
    #[doc(hidden)]
    #[must_use]
    pub fn has_pending_system_fonts(&self) -> bool {
        self.text_engine.borrow().has_pending_system_fonts()
    }

    /// Marks the paint-only font listeners immediately without changing
    /// the collection or invalidating the text measurements of this frame.
    #[doc(hidden)]
    pub fn notify_system_font_painters(&mut self) {
        let banners = self
            .renders
            .iter()
            .filter_map(|(id, node)| {
                matches!(node.object.kind(), RenderKind::Banner { .. })
                    .then_some(RenderObjectId(id))
            })
            .collect::<Vec<_>>();
        for id in banners {
            self.mark_render_paint(id);
        }
    }

    /// Refresh text consumers without rebuilding widgets or dirtying
    /// unrelated non-text render objects.
    #[doc(hidden)]
    pub fn apply_system_font_change(&mut self) {
        if !self.text_engine.get_mut().sync_system_fonts() {
            return;
        }
        let affected = self
            .renders
            .iter()
            .filter_map(|(id, node)| {
                let layout = match node.object.kind() {
                    RenderKind::Text { .. }
                    | RenderKind::SelectableText { .. }
                    | RenderKind::TextField(_) => true,
                    RenderKind::CustomLayout { delegate }
                        if delegate.uses_system_fonts_for_layout() =>
                    {
                        true
                    }
                    RenderKind::Banner { .. } | RenderKind::SemanticsDebugger { .. } => false,
                    _ => return None,
                };
                Some((RenderObjectId(id), layout))
            })
            .collect::<Vec<_>>();
        for (id, layout) in affected {
            if layout {
                self.mark_render_dirty(id, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
            } else {
                self.mark_render_paint(id);
            }
        }
        for render in self.expire_layout_builders() {
            self.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
        }
    }

    /// Makes every builder that is given constraints run again. It may have
    /// measured text itself, with the fonts there were.
    fn expire_layout_builders(&mut self) -> Vec<RenderObjectId> {
        self.elements
            .iter_mut()
            .filter_map(|(_, element)| {
                matches!(
                    element.widget.kind(),
                    WidgetKind::LayoutBuilder {
                        constraint_dependent: true,
                        ..
                    }
                )
                .then(|| {
                    element.expire_layout_builder_child();
                    element.render
                })
            })
            .collect()
    }

    /// Whether fonts registered since the last layout still have to reach
    /// this tree's text. The runtime schedules a frame for them.
    #[must_use]
    pub fn has_pending_application_fonts(&self) -> bool {
        self.dry_shape_refreshed_fonts.get()
            || self.text_engine.borrow().has_pending_application_fonts()
    }

    /// Lays everything out again after new application fonts arrive: any
    /// text may now resolve to a different font, and its size with it.
    fn refresh_application_fonts(&mut self) {
        let refreshed = self.text_engine.get_mut().sync_application_fonts();
        if !self.dry_shape_refreshed_fonts.replace(false) && !refreshed {
            return;
        }
        self.expire_layout_builders();
        let renders = self
            .renders
            .iter()
            .map(|(id, _)| RenderObjectId(id))
            .collect::<Vec<_>>();
        for render in renders {
            self.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, false);
        }
    }

    /// Covered retained routes and overlay entries skip measurement.
    /// Builders that need constraints may reuse an earlier layout but
    /// cannot run cold. Constraint-independent state builders still mount
    /// normally, including PageView's attachment before its dimensions.
    fn prepare_retained_hidden_subtree(&mut self, root: RenderObjectId) -> Result<(), TreeError> {
        if !self
            .renders
            .get(root.0)
            .is_some_and(|node| node.dirty.contains(DirtyFlags::LAYOUT))
        {
            return Ok(());
        }
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            let Some(node) = self.renders.get(id.0) else {
                continue;
            };
            if !node.dirty.contains(DirtyFlags::LAYOUT) {
                continue;
            }
            let kind = node.object.kind();
            let element = self.element_for_render(id);
            if matches!(kind, RenderKind::LayoutBuilder) {
                let constraints = node.constraints.or_else(|| {
                    let element = self.elements.get(element?.0)?;
                    matches!(
                        element.widget.kind(),
                        WidgetKind::LayoutBuilder {
                            constraint_dependent: false,
                            ..
                        }
                    )
                    .then_some(Constraints::tight(Size::ZERO))
                });
                if let Some(constraints) = constraints {
                    self.materialize_layout_builder(id, constraints)?;
                }
            } else if let RenderKind::SliverViewport { config } = kind
                && let Some(fraction) = config.physics.page_geometry_fraction()
                && let Some(element) = element
            {
                let controller = config.controller.clone();
                self.claim_covered_page_viewport(element, &controller, fraction)?;
            }
            if let Some(node) = self.renders.get(id.0) {
                pending.extend(node.children.iter().rev().copied());
            }
        }
        Ok(())
    }

    fn refresh_static_scope_updates(&mut self) -> Result<(), TreeError> {
        if self.tracked.pending_static_scope_updates.is_empty() {
            return Ok(());
        }
        let root = self.root.and_then(|element| self.render_id(element));
        self.with_static_scope_batch(|tree| {
            // Updating an ancestor may queue one of its nested static
            // wrappers; all of them must settle before consulting caches.
            while let Some(queued) = tree.tracked.pending_static_scope_updates.pop_first() {
                let mut id = queued;
                if !tree.tracked.pending_static_scope_updates.is_empty() {
                    // A moved element's arena order need not be its tree
                    // order. Reconcile a pending ancestor first so a child
                    // never materializes an older descriptor just before
                    // that ancestor replaces it.
                    let mut ancestor = tree.parent(id);
                    while let Some(parent) = ancestor {
                        if tree.tracked.pending_static_scope_updates.contains(&parent) {
                            id = parent;
                        }
                        ancestor = tree.parent(parent);
                    }
                    if id != queued {
                        tree.tracked.pending_static_scope_updates.insert(queued);
                        tree.tracked.pending_static_scope_updates.remove(&id);
                    }
                }
                let Some(element) = tree.elements.get(id.0) else {
                    continue;
                };
                let render = element.render;
                let Some(node) = tree.renders.get(render.0) else {
                    continue;
                };
                if node.dirty.contains(DirtyFlags::LAYOUT) {
                    // Geometry already invalidated; its ordinary layout
                    // visit will materialize the newest descriptor.
                    continue;
                }
                if let Some(constraints) = node.constraints
                    && root.is_some_and(|root| tree.layout_boundary_depth(render, root).is_some())
                {
                    tree.reconcile_retained_builder_before_layout(render, constraints)?;
                } else {
                    tree.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
                }
            }
            Ok(())
        })
    }

    /// Marks local-state layout builders dirty before the normal retained
    /// layout cache runs.  Input callbacks can mutate a control's revision
    /// without replacing its parent widget description; this keeps that
    /// update local while still allowing a changed child size to propagate.
    pub(super) fn refresh_stateful_layout_builders(
        &mut self,
        reconcile_before_layout: bool,
    ) -> Result<(), TreeError> {
        let resets = super::layout_builder_resets();
        let tracked = &mut self.tracked;
        if tracked.stateful_revisions_stale || tracked.stateful_revisions_resets != resets {
            tracked.stateful_revisions_stale = false;
            tracked.stateful_revisions_resets = resets;
            tracked.stateful_revisions.clear();
            for &id in &tracked.stateful_layout_builders {
                if let Some(element) = self.elements.get(id.0)
                    && let WidgetKind::LayoutBuilder {
                        revision: Some(revision),
                        ..
                    } = element.widget.kind()
                {
                    tracked.stateful_revisions.push(super::StatefulRevision {
                        id,
                        revision: Rc::clone(revision),
                        seen: super::StatefulRevision::UNSEEN,
                    });
                }
            }
        }
        // Most frames move no revision: one load per builder decides that.
        let mut dirty = Vec::new();
        for entry in &mut tracked.stateful_revisions {
            let value = entry.revision.get();
            if value == entry.seen {
                continue;
            }
            let Some(element) = self.elements.get(entry.id.0) else {
                continue;
            };
            let WidgetKind::LayoutBuilder {
                constraint_dependent,
                retained,
                ..
            } = element.widget.kind()
            else {
                continue;
            };
            if value == element.layout_builder_revision() {
                entry.seen = value;
                continue;
            }
            // Unseen, so a builder that layout skips is checked again, and
            // one whose revision returns to its last value is not missed.
            entry.seen = super::StatefulRevision::UNSEEN;
            // A plain stateful builder ignores its constraints, so it
            // rebuilds against its last ones and the new child only
            // dirties the layout it changes. A hovered button would
            // otherwise relayout every sibling in its column.
            let early = reconcile_before_layout
                && !constraint_dependent
                && retained
                    .as_ref()
                    .is_none_or(|slot| slot.rebuild_before_layout());
            dirty.push((element.render, early));
        }
        let Some(root) = self.root.and_then(|element| self.render_id(element)) else {
            for (render, _) in dirty {
                self.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
            }
            return Ok(());
        };
        // Ancestors first, as layout would visit them: an ancestor's rebuild
        // may remove a pending builder below it or leave it to layout.
        let mut dirty = dirty
            .into_iter()
            .map(|(render, early)| (self.layout_boundary_depth(render, root), render, early))
            .collect::<Vec<_>>();
        dirty.compact_sort_by_key(|(depth, ..)| depth.unwrap_or(usize::MAX));
        for (_, render, early) in dirty {
            let Some(node) = self.renders.get(render.0) else {
                // An early rebuild may have removed another pending builder.
                continue;
            };
            if early
                && !node.dirty.contains(DirtyFlags::LAYOUT)
                && let Some(constraints) = node.constraints
                && self.waits_for_no_ancestor_layout(render, root)
            {
                self.reconcile_retained_builder_before_layout(render, constraints)?;
            } else {
                self.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
            }
        }
        Ok(())
    }
    /// Whether a controlled editor needs to paint an externally set offset.
    #[doc(hidden)]
    pub fn has_unpainted_editable_scroll(&self) -> bool {
        self.scroll_attachments.keys().any(|id| {
            let Some(node) = self
                .render_id(*id)
                .and_then(|render| self.renders.get(render.0))
            else {
                return false;
            };
            let (RenderKind::TextField(field), Some(state)) =
                (node.object.kind(), node.text_field_state())
            else {
                return false;
            };
            field.fixed_scroll_offset.is_none()
                && field.scroll_controller.is_some()
                && field.scroll_offset(state.scroll_x, state.scroll_y)
                    != Offset::new(state.scroll_x, state.scroll_y)
        })
    }

    pub(super) fn refresh_text_fields(&mut self) {
        let pending: Vec<(RenderObjectId, DirtyFlags, bool)> = self
            .tracked
            .text_fields
            .iter()
            .filter_map(|id| {
                let element = self.elements.get(id.0)?;
                let raw = element.render.0;
                let render = self.renders.get(raw)?;
                let RenderKind::TextField(field) = render.object.kind() else {
                    return None;
                };
                let controller = &field.controller;
                let (content, visual) = controller.revisions();
                let state = render.text_field_state()?;
                let content_changed = content != state.content_revision;
                // A spell check answer restyles the text (Flutter sets
                // `renderEditable.text` when results arrive).
                let spell_changed = field.misspelled_text_style.is_some()
                    && element
                        .editor_state()
                        .and_then(|editor| editor.spell_check_session.as_ref())
                        .map_or(0, |session| session.revision())
                        != state.spell_revision;
                let layout_changed =
                    content_changed || spell_changed || visual != state.visual_revision;
                let selection_changed = field.spell_check_selection_color.is_some()
                    && state.spell_selection_visible
                        != self.text_field_spell_check_menu_visible(*id);
                let scroll_changed = field.fixed_scroll_offset.is_none()
                    && field.scroll_controller.is_some()
                    && field.scroll_offset(state.scroll_x, state.scroll_y)
                        != Offset::new(state.scroll_x, state.scroll_y);
                let dirty = if layout_changed {
                    DirtyFlags::LAYOUT | DirtyFlags::PAINT
                } else if selection_changed || scroll_changed {
                    DirtyFlags::PAINT
                } else {
                    return None;
                };
                Some((RenderObjectId(raw), dirty, content_changed || spell_changed))
            })
            .collect::<Vec<_>>();
        for (render, dirty, content_changed) in pending {
            // Text width can change the size seen by an unconstrained parent.
            // A toolbar visibility change affects only the selection paint.
            self.mark_render_dirty(render, dirty, true);
            // Content (not caret/selection) changes may alter intrinsic size:
            // route through the enclosing-sliver invalidation channel so a
            // natural header revalidates unbounded instead of retaining
            // staleness. Visual-only changes take no invalidation branch by
            // construction. Revisions are consumed below in text layout when
            // the field is measured, so the measurement pass itself can never
            // re-trigger this: after recording, revisions match until the
            // next genuine edit.
            if content_changed && let Some(element) = self.element_for_render(render) {
                self.invalidate_enclosing_sliver_measurement(element);
            }
        }
    }

    /// Materializes the child window owned by an advanced scrolling model
    /// before the normal retained layout pass snapshots its children.
    fn prepare_advanced_children(
        &mut self,
        id: RenderObjectId,
        constraints: Constraints,
    ) -> Result<(), TreeError> {
        let Some(element_id) = self.element_for_render(id) else {
            return Ok(());
        };
        let kind = self
            .render_live(id, "advanced scrolling render must remain live")
            .object
            .shared_kind();
        let viewport_size = advanced_viewport_size(constraints);
        match &*kind {
            RenderKind::ListWheelScrollView { .. } | RenderKind::ListWheelViewport { .. } => {
                self.prepare_wheel_children(id, element_id, viewport_size)?;
            }
            RenderKind::DraggableScrollableSheet { config } => {
                let invalid_controller = |error: crate::DraggableControllerInUse| {
                    TreeError::InvalidWidgetConfiguration {
                        widget: "DraggableScrollableSheet",
                        reason: error.to_string(),
                    }
                };
                let retained = self
                    .renders
                    .get(id.0)
                    .and_then(|render| render.draggable_sheet_state())
                    .map(|state| (state.state.clone(), state.mounted_config.clone()));
                let state = if let Some((Some(state), mounted_config)) = retained {
                    config
                        .check_controller(&state)
                        .map_err(invalid_controller)?;
                    let builder_changed = mounted_config
                        .as_ref()
                        .is_none_or(|mounted| !mounted.builder_ptr_eq(config));
                    if builder_changed {
                        let child = config.build_child(&state);
                        self.reconcile_advanced_children(
                            element_id,
                            vec![(AdvancedChildKey::Sheet, child)],
                        )?;
                    }
                    config
                        .update_mounted_state(&state, mounted_config.as_deref())
                        .map_err(invalid_controller)?;
                    self.draggable_sheet_state_live_mut(id).mounted_config = Some(config.clone());
                    state
                } else {
                    let (state, child) = config.mount().map_err(invalid_controller)?;
                    self.reconcile_advanced_children(
                        element_id,
                        vec![(AdvancedChildKey::Sheet, child)],
                    )?;
                    let retained = self.draggable_sheet_state_live_mut(id);
                    retained.state = Some(state.clone());
                    retained.mounted_config = Some(config.clone());
                    state
                };
                state.set_parent_height(viewport_size.height);
                state.set_parent_controllers(self.ancestor_scroll_controllers(element_id));
                state.bind_actuator(self.nearest_draggable_actuator(element_id).as_ref());
            }
            RenderKind::TwoDimensionalScrollView { .. }
            | RenderKind::TwoDimensionalViewport { .. } => {
                let viewport_size = bounded_grid_size(constraints).ok_or_else(|| {
                    TreeError::InvalidWidgetConfiguration {
                        widget: "TwoDimensionalViewport",
                        reason: grid_unbounded_message(constraints),
                    }
                })?;
                self.prepare_two_dimensional_children(id, element_id, viewport_size)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn prepare_wheel_children(
        &mut self,
        id: RenderObjectId,
        element_id: ElementId,
        viewport_size: Size,
    ) -> Result<(), TreeError> {
        if self.wheel_state_live(id).signed_viewport.is_some() {
            return self.prepare_signed_wheel_children(id, element_id, viewport_size);
        }
        // Attached publication under the same single-owner contract as
        // ordinary viewports: a retained wheel viewport claims its
        // controller, publishes geometry and vertical context together
        // through its lease, then lays out children from the published
        // offset. Headless model layouts publish checked without
        // claiming and never disturb a live owner.
        let viewport = self
            .wheel_state_live_mut(id)
            .viewport
            .as_ref()
            .expect("wheel render must own retained viewport");
        let controller = viewport.controller();
        let max_scroll_extent = viewport.max_scroll_extent();
        let physics = viewport.physics();
        let item_extent = viewport.item_extent();
        // ListWheelScrollView owns an existing position across a change
        // of controller; ListWheelViewport is just a raw render primitive.
        let is_scroll_view = matches!(
            self.render_live(id, "wheel must remain live").object.kind(),
            RenderKind::ListWheelScrollView { .. }
        );
        let mut handoff = is_scroll_view
            .then(|| {
                self.scroll_attachments
                    .get(&element_id)?
                    .first()
                    .filter(|lease| lease.controller() != &controller)
                    .map(|lease| lease.controller().offset())
            })
            .flatten();
        self.claim_scroll_viewport(element_id, &controller, None)?;
        let bucket = self.wheel_restoration_bucket(id);
        self.sync_viewport_restoration(element_id, &controller, bucket.as_ref(), None);
        if bucket.is_some() && controller.has_pending_restored_offset() {
            handoff = None;
        }
        self.publish_scroll_extents(
            Some(element_id),
            &controller,
            ViewportMetricsUpdate::with_axis(
                max_scroll_extent + viewport_size.height,
                viewport_size.height,
                incular_config::Axis::Vertical,
                false,
                physics,
            )
            .with_fixed_item_extent(item_extent)
            .with_position_handoff(handoff.map(incular_scroll::ViewportPositionHandoff::Pixels)),
        );
        let state = self.wheel_state_live_mut(id);
        let viewport = state
            .viewport
            .as_mut()
            .expect("wheel render must own retained viewport");
        if is_scroll_view {
            state.selection.sync(viewport);
        }
        let layout = viewport.layout_with_offset(
            viewport_size,
            |_, child_constraints| child_constraints.biggest(),
            controller.offset(),
            controller.revision(),
            !is_scroll_view,
        );
        let layout = if layout.max_scroll_extent != max_scroll_extent {
            self.publish_scroll_extents(
                Some(element_id),
                &controller,
                ViewportMetricsUpdate::with_axis(
                    layout.max_scroll_extent + viewport_size.height,
                    viewport_size.height,
                    incular_config::Axis::Vertical,
                    false,
                    physics,
                )
                .with_fixed_item_extent(item_extent),
            );
            let viewport = self
                .wheel_state_live_mut(id)
                .viewport
                .as_mut()
                .expect("retained wheel");
            viewport.layout_with_offset(
                viewport_size,
                |_, child_constraints| child_constraints.biggest(),
                controller.offset(),
                controller.revision(),
                !is_scroll_view,
            )
        } else {
            layout
        };
        let desired = layout
            .children
            .iter()
            .map(|child| (AdvancedChildKey::Wheel(child.index), child.child.clone()))
            .collect();
        self.reconcile_advanced_children(element_id, desired)?;
        // Acknowledge the revision the window was laid out from, not the
        // live revision: callbacks during layout may have moved the
        // controller past it, and that newer work must stay pending.
        let consumed = layout.controller_revision;
        self.sync_projected_wheel_rows(
            id,
            element_id,
            layout
                .children
                .iter()
                .map(|c| (c.faces_viewer(), c.angle, c.transform, c.untransformed_rect)),
            layout.size,
        );
        self.wheel_state_live_mut(id).layout = Some(layout);
        if let Some(element) = self.elements.get_mut(element_id.0) {
            element.scrolling_state_mut().wheel_scroll_revision = consumed;
        }
        Ok(())
    }

    fn prepare_signed_wheel_children(
        &mut self,
        id: RenderObjectId,
        element_id: ElementId,
        viewport_size: Size,
    ) -> Result<(), TreeError> {
        let controller = self
            .wheel_state_live(id)
            .signed_viewport
            .as_ref()
            .expect("signed wheel")
            .controller();
        let mut handoff = self
            .scroll_attachments
            .get(&element_id)
            .and_then(|leases| leases.first())
            .filter(|lease| lease.controller() != &controller)
            .map(|lease| {
                incular_scroll::ViewportPositionHandoff::Pixels(lease.controller().offset())
            });
        self.claim_scroll_viewport(element_id, &controller, None)?;
        let bucket = self.wheel_restoration_bucket(id);
        self.sync_viewport_restoration(element_id, &controller, bucket.as_ref(), None);
        if bucket.is_some() && controller.has_pending_restored_offset() {
            handoff = None;
        }
        {
            let state = self.wheel_state_live_mut(id);
            if let Some(viewport) = &state.viewport {
                state.selection.sync(viewport);
            }
        }
        let pixels = self.environment.scale_factor as f32;
        let lease = self
            .scroll_attachments
            .get(&element_id)
            .and_then(|leases| leases.first())
            .expect("signed wheel lease");
        let signed = self
            .renders
            .get_mut(id.0)
            .expect("retained wheel")
            .wheel_state_mut()
            .expect("retained wheel state")
            .signed_viewport
            .as_mut()
            .expect("signed wheel");
        let layout = signed
            .layout_with_publisher(
                viewport_size,
                |_, bounds| bounds.biggest(),
                |_, mut update, bounds| {
                    update.physics = update.physics.with_device_pixel_ratio(pixels);
                    lease.update_extents_with_bounds(
                        update.with_position_handoff(handoff.take()),
                        bounds,
                    )
                },
            )
            .expect("signed wheel extent publication retains its lease");
        let desired = layout
            .children
            .iter()
            .map(|child| {
                (
                    AdvancedChildKey::SignedWheel(child.index),
                    child.child.clone(),
                )
            })
            .collect();
        self.reconcile_advanced_children(element_id, desired)?;
        let consumed = layout.controller_revision;
        self.sync_projected_wheel_rows(
            id,
            element_id,
            layout
                .children
                .iter()
                .map(|c| (c.faces_viewer(), c.angle, c.transform, c.untransformed_rect)),
            layout.size,
        );
        let state = self.wheel_state_live_mut(id);
        state.layout = None;
        state.signed_layout = Some(layout);
        if let Some(element) = self.elements.get_mut(element_id.0) {
            element.scrolling_state_mut().wheel_scroll_revision = consumed;
        }
        Ok(())
    }

    fn wheel_restoration_bucket(
        &self,
        id: RenderObjectId,
    ) -> Option<incular_core::RestorationScope> {
        match self.render_live(id, "retained wheel").object.kind() {
            RenderKind::ListWheelScrollView { config } => config.restoration_bucket.clone(),
            _ => None,
        }
    }

    fn sync_projected_wheel_rows(
        &mut self,
        id: RenderObjectId,
        element_id: ElementId,
        geometry: impl Iterator<Item = (bool, f32, crate::WheelMatrix, incular_core::Rect)>,
        viewport: Size,
    ) {
        use crate::render_object::RetainedWheelRow;
        use incular_core::Matrix4;
        let state = self.wheel_state_live(id);
        let previous_group = state.band_group;
        let band = state
            .viewport
            .as_ref()
            .and_then(|viewport| viewport.band_paint());
        let next_group = if let Some(band) = &band
            && band.opacity < 1.
        {
            let alpha = (band.opacity * 255.).round() / 255.;
            let bounds = incular_core::Rect::from_origin_size(Offset::ZERO, viewport);
            if let Some(group) = previous_group {
                self.compositor
                    .update_projective_band_group(group, alpha, bounds);
                Some(group)
            } else {
                Some(self.compositor.create_projective_band_group(alpha, bounds))
            }
        } else {
            if let Some(group) = previous_group {
                self.compositor.remove(group);
            }
            None
        };

        // Retain the child pictures in a stable centered source plane.
        // Scrolling changes the projection, not the source texels.
        let desired: Vec<_> = self
            .render_live(id, "live wheel")
            .children
            .iter()
            .copied()
            .zip(geometry)
            .collect();
        let mut previous = std::mem::take(&mut self.wheel_state_live_mut(id).projected_rows);
        let mut projected = Vec::with_capacity(desired.len());
        let mut facing = Vec::with_capacity(desired.len());
        let mut projection_changed = false;
        for (render, (front, angle, flat_to_paint, flat)) in desired {
            let source_y = (viewport.height - flat.size.height) * 0.5;
            let source_to_flat = Matrix4::translation(0., f64::from(flat.origin.y - source_y), 0.);
            let (paint, flat_to_paint, pieces) = if let Some(band) = &band {
                wheel_band_pieces(band, viewport, flat, source_y, angle)
            } else {
                (
                    Matrix4::from_columns(flat_to_paint.values.map(f64::from))
                        .multiply(source_to_flat),
                    flat_to_paint,
                    None,
                )
            };
            let child_layer = self
                .render_live(render, "live wheel row")
                .object
                .layers
                .root;
            let layer = if let Some(index) = previous.iter().position(|row| row.render == render) {
                let prior = previous.swap_remove(index);
                projection_changed |= prior.flat_to_paint != flat_to_paint;
                self.compositor
                    .update_projective_transform(prior.layer, paint);
                if self
                    .compositor
                    .layer(prior.layer)
                    .is_some_and(|(_, children)| children != [child_layer])
                {
                    self.compositor.set_children(prior.layer, [child_layer]);
                }
                prior.layer
            } else {
                let layer = self.compositor.create_projective_transform(paint);
                self.compositor.set_children(layer, [child_layer]);
                layer
            };
            self.compositor.update_projective_pieces(layer, pieces);
            projected.push(RetainedWheelRow {
                render,
                layer,
                source_y,
                flat_to_paint,
            });
            if front {
                facing.push(render);
            }
        }
        // A recycled row's layer no longer owns a retained source.
        for row in previous {
            self.compositor.remove(row.layer);
        }
        let wheel = self.wheel_state_live_mut(id);
        let topology_changed =
            wheel.front_facing_children != facing || previous_group != next_group;
        wheel.band_group = next_group;
        wheel.projected_rows = projected;
        wheel.front_facing_children = facing;
        if topology_changed {
            self.sync_render_children(element_id);
        }
        if projection_changed {
            self.mark_render_semantics(id, SemanticsDirty::Bounds);
        }
    }

    fn retained_paint_offset(&self, id: RenderObjectId, offset: Offset) -> Offset {
        let Some(parent) = self.renders.get(id.0).and_then(|node| node.parent) else {
            return offset;
        };
        let Some(wheel) = self.renders.get(parent.0).and_then(RenderNode::wheel_state) else {
            return offset;
        };
        wheel
            .projected_rows
            .iter()
            .find(|row| row.render == id)
            .map_or(offset, |row| Offset::new(offset.x, row.source_y))
    }

    fn prepare_two_dimensional_children(
        &mut self,
        id: RenderObjectId,
        element_id: ElementId,
        viewport_size: Size,
    ) -> Result<(), TreeError> {
        // Each independent axis gets clearly defined ownership under one
        // element entry: claim the pair before measuring feeds either
        // record, reusing a same-pair layout without re-acquiring.
        let viewport = self
            .two_dimensional_state_live_mut(id)
            .viewport
            .as_ref()
            .expect("two-dimensional render must own retained viewport");
        let horizontal = viewport.horizontal_controller();
        let vertical = viewport.vertical_controller();
        self.claim_2d_viewport(element_id, &horizontal, &vertical)?;
        let dimensions = |controller: &ScrollController| {
            let metrics = controller.metrics();
            (
                metrics.min_scroll_extent,
                metrics.max_scroll_extent,
                metrics.viewport_dimension,
            )
        };
        let old_pan_state = (!self.input.scroll_brackets.is_empty()).then(|| {
            let never = incular_scroll::Scrollability::Never;
            (
                horizontal.attached_physics().scrollability != never,
                vertical.attached_physics().scrollability != never,
                dimensions(&horizontal),
                dimensions(&vertical),
            )
        });
        let (restoration_bucket, scroll_options, drag_mode) =
            match self.render_live(id, "mounted grid").object.kind() {
                RenderKind::TwoDimensionalScrollView { config } => (
                    config.restoration_bucket.clone(),
                    Some(config.scrollable_options()),
                    Some(config.diagonal_drag_behavior),
                ),
                _ => (None, None, None),
            };
        self.two_dimensional_state_live_mut(id)
            .sync_scrollable_scope(restoration_bucket, &horizontal, &vertical, scroll_options);
        // Lend the stored pair in place: disjoint field borrows keep the
        // leases in the map for the whole model call, so a panic unwinds
        // with the attachment pair preserved — no guard, no reinsert, no
        // teardown. Policy: unwind preserves the pair; a retry reuses it
        // through the claim fast path. Only this tree releases its
        // handles, and no releasing code runs between claim and
        // publication, so the lent pair stays live for the call.
        let pair = self
            .scroll_attachments
            .get(&element_id)
            .expect("axis pair claimed above is live");
        let [first, second] = pair.as_slice() else {
            unreachable!("2D claim stores exactly the axis pair");
        };
        let requests = &self.two_dimensional_state_live(id).keep_alive;
        let keep_alive = if requests.is_empty() {
            BTreeSet::new()
        } else {
            let viewport = self.element_live(element_id, "2D viewport cell owner");
            viewport
                .advanced_child_keys()
                .iter()
                .zip(&viewport.children)
                .filter_map(|(key, child)| match key {
                    AdvancedChildKey::TwoDimensional(vicinity) if requests.contains_key(child) => {
                        Some(*vicinity)
                    }
                    _ => None,
                })
                .collect()
        };
        let viewport = self
            .renders
            .get_mut(id.0)
            .and_then(|render| render.two_dimensional_state_mut())
            .and_then(|state| state.viewport.as_mut())
            .expect("two-dimensional render must own retained viewport");
        let layout = viewport
            .layout_with_attachments(
                viewport_size,
                |_, child_constraints| child_constraints.biggest(),
                (first, second),
                |delegate, vicinity| {
                    crate::ErrorWidget::recover_optional_build(
                        || delegate.build(vicinity),
                        || {
                            incular_core::ErrorDescription::new(format!(
                                "while building a two-dimensional child at column {}, row {}",
                                vicinity.x_index, vicinity.y_index,
                            ))
                        },
                    )
                },
                Self::decorate_two_dimensional_cell,
                |vicinity| keep_alive.contains(&vicinity),
            )
            .expect("lent axis pair stays live for the call");
        let mut desired: Vec<_> = layout
            .children
            .iter()
            .map(|child| {
                (
                    AdvancedChildKey::TwoDimensional(child.vicinity),
                    child.child.clone(),
                )
            })
            .collect();
        let mut parked_offsets = Vec::new();
        for vicinity in keep_alive {
            // Cached cells outside the materialized rectangle retain their
            // elements but don't participate in this layout or paint pass.
            if !layout.materializes(vicinity)
                && let Some(child) = viewport.cached_child(vicinity)
            {
                desired.push((AdvancedChildKey::TwoDimensional(vicinity), child.clone()));
                parked_offsets.push(viewport.parked_offset(vicinity, viewport_size));
            }
        }
        self.reconcile_advanced_children_with_parked(element_id, desired, Some(&layout.children))?;
        let state = self.two_dimensional_state_live_mut(id);
        state.layout = Some(layout);
        state.parked_offsets = parked_offsets;
        if let (Some((was_horizontal, was_vertical, old_horizontal, old_vertical)), Some(mode)) =
            (old_pan_state, drag_mode)
            && let (Some(horizontal_attachment), Some(vertical_attachment)) =
                (horizontal.attachment_id(), vertical.attachment_id())
        {
            let never = incular_scroll::Scrollability::Never;
            let admits_horizontal = horizontal.attached_physics().scrollability != never;
            let admits_vertical = vertical.attached_physics().scrollability != never;
            // Explicit physics changes can withdraw a press-time shared
            // route. Ordinary range changes retain a pending pan but cancel
            // an already accepted hold/drag when the recognizer rearms.
            let horizontal_accepts = horizontal.accepts_viewport_drag();
            let vertical_accepts = vertical.accepts_viewport_drag();
            // Applying new dimensions with canDrag=true rearms the
            // shared recognizer. Reopening a clipped axis is enough;
            // merely changing the scroll offset does not rearm it.
            let did_apply_dimensions = |old: (f32, f32, f32), controller: &ScrollController| {
                let new = dimensions(controller);
                // ScrollPosition's default extent-distance tolerance is
                // 0.001 logical px; viewport size changes are exact.
                old.2 != new.2
                    || (f64::from(old.0) - f64::from(new.0)).abs() >= 0.001
                    || (f64::from(old.1) - f64::from(new.1)).abs() >= 0.001
            };
            let dimensions_rearmed_pan = (horizontal_accepts
                && did_apply_dimensions(old_horizontal, &horizontal))
                || (vertical_accepts && did_apply_dimensions(old_vertical, &vertical));
            let retire_shared = was_vertical != admits_vertical
                || (!was_horizontal && admits_horizontal)
                || (!admits_horizontal && !admits_vertical);
            self.refresh_grid_pan_contacts(
                horizontal_attachment,
                vertical_attachment,
                mode,
                retire_shared,
                dimensions_rearmed_pan,
            );
            self.refresh_grid_extent_contacts(
                horizontal_attachment,
                vertical_attachment,
                horizontal_accepts,
                vertical_accepts,
            );
        }
        Ok(())
    }

    fn decorate_two_dimensional_cell(
        child: Widget,
        add_boundary: bool,
        add_automatic_keep_alive: bool,
    ) -> Widget {
        let child = if add_boundary {
            // Retain Incular's keyed cell moves at the viewport level.
            // A GlobalKey must remain on the child alone.
            let local_key = child
                .key()
                .filter(|key| key.global_identity().is_none())
                .cloned();
            let keep_alive = child.explicit_keep_alive_request();
            let boundary = Widget::from(crate::RepaintBoundary::new(child))
                .with_keep_alive_request(keep_alive);
            match local_key {
                Some(key) => boundary.with_key(key),
                None => boundary,
            }
        } else {
            child
        };
        if add_automatic_keep_alive {
            child.with_implicit_keep_alive_scope()
        } else {
            child
        }
    }

    fn ancestor_scroll_controllers(&self, element_id: ElementId) -> Vec<ScrollController> {
        let mut controllers = Vec::new();
        let mut parent = self
            .elements
            .get(element_id.0)
            .and_then(|element| element.parent);
        while let Some(candidate) = parent {
            if let Some(controller) = self.scroll_controller_for_element(candidate)
                && !controllers.contains(&controller)
            {
                controllers.push(controller);
            }
            parent = self
                .elements
                .get(candidate.0)
                .and_then(|element| element.parent);
        }
        controllers
    }

    fn nearest_draggable_actuator(
        &self,
        element_id: ElementId,
    ) -> Option<DraggableScrollableActuator> {
        let mut parent = self
            .elements
            .get(element_id.0)
            .and_then(|element| element.parent);
        while let Some(candidate) = parent {
            let element = self.elements.get(candidate.0)?;
            if let WidgetKind::DraggableScrollableActuator { actuator, .. } = &element.widget.kind()
            {
                return Some(actuator.clone());
            }
            parent = element.parent;
        }
        None
    }

    /// The opacity an opacity render object currently applies to its child,
    /// including a running fade. A fully transparent or opaque child pushes
    /// no compositor layer, as in Flutter, so this is the reliable reading.
    #[doc(hidden)]
    pub fn content_opacity(&self, id: RenderObjectId) -> Option<f32> {
        match self.renders.get(id.0)?.object.kind() {
            RenderKind::Opacity { alpha, controller } => Some(
                controller
                    .as_ref()
                    .map_or(*alpha, super::OpacityController::opacity),
            ),
            _ => None,
        }
    }

    #[doc(hidden)]
    pub fn content_transform(&self, id: RenderObjectId) -> Option<CoreTransform> {
        self.node_content_transform(self.renders.get(id.0)?)
    }

    fn node_content_transform(&self, node: &RenderNode) -> Option<CoreTransform> {
        match node.object.kind() {
            RenderKind::Transform {
                transform,
                origin,
                alignment,
                fraction,
                slot,
                ..
            } => Some(resolve_transform(
                slot.as_ref()
                    .map_or(*transform, crate::custom_layout::FlowSlot::transform),
                *origin,
                *alignment,
                *fraction,
                node.size,
                self.transform_child_size(node),
            )),
            RenderKind::InlineScale { scale } => Some(CoreTransform::scale(*scale)),
            RenderKind::Affine { controller } => Some(controller.parts().resolve(node.size)),
            RenderKind::Scale {
                controller, origin, ..
            } => Some(transform_around(
                CoreTransform::scale(controller.scale()),
                *origin,
                node.size,
            )),
            RenderKind::Rotation {
                controller,
                origin,
                alignment,
                ..
            } => Some(transform_around_alignment(
                CoreTransform::rotation(controller.radians()),
                *origin,
                *alignment,
                node.size,
            )),
            RenderKind::FittedBox { fit, alignment, .. } => {
                let child = *node.children.first()?;
                let child_size = self.renders.get(child.0)?.size;
                Some(fitted_transform(child_size, node.size, *fit, *alignment))
            }
            _ => None,
        }
    }

    pub(super) fn fitted_content_is_visible(&self, id: RenderObjectId) -> bool {
        self.content_transform(id)
            .and_then(CoreTransform::inverse)
            .is_some()
    }

    /// Whether the compositor holds the child's layer. A change of the child's
    /// size alone already changes [`Self::fitted_content_is_visible`].
    fn fitted_content_is_attached(&self, id: RenderObjectId) -> bool {
        self.renders
            .get(id.0)
            .and_then(|node| node.object.layers.content())
            .and_then(|content| self.compositor.layer(content))
            .is_some_and(|(_, children)| !children.is_empty())
    }

    pub(super) fn sync_fitted_clip(&mut self, id: RenderObjectId) {
        let node = self.render_live(id, "fitted clip render must remain live");
        let RenderKind::FittedBox {
            fit, clip_behavior, ..
        } = *node.object.kind()
        else {
            return;
        };
        if clip_behavior == Clip::None {
            return;
        }
        let (bounds, source) = (node.size, self.transform_child_size(node));
        let overflows = if self.fitted_content_is_visible(id) {
            // Compare aspect ratios without division or rounded transformed
            // edges: these are the axes that Flutter crops in applyBoxFit.
            let scaled_width = f64::from(bounds.width) * f64::from(source.height);
            let scaled_height = f64::from(bounds.height) * f64::from(source.width);
            match fit {
                ImageFit::Cover => scaled_width != scaled_height,
                ImageFit::FitWidth => scaled_width > scaled_height,
                ImageFit::FitHeight => scaled_width < scaled_height,
                ImageFit::None => source.width > bounds.width || source.height > bounds.height,
                _ => false,
            }
        } else {
            false
        };
        let layers = node.object.layers.clone();
        layers.apply_overflow_clip_with_coverage(
            &mut self.compositor,
            bounds,
            clip_behavior,
            overflows,
        );
    }
    /// Measured child size for fraction resolution: the fraction is
    /// documented against the child's size, which differs from the
    /// transform node's own size under tight constraints. Shared by the
    /// hit-test/semantics projection and the compositor tick.
    pub(super) fn transform_child_size(&self, node: &RenderNode) -> Size {
        node.children
            .first()
            .and_then(|child| self.renders.get(child.0))
            .map_or(node.size, |child| child.size)
    }

    pub(super) fn sync_single_child_scroll_clip(&mut self, id: RenderObjectId, offset: Offset) {
        let Some(node) = self.renders.get(id.0) else {
            return;
        };
        let RenderKind::Scroll { clip_behavior, .. } = *node.object.kind() else {
            return;
        };
        if clip_behavior == Clip::None {
            return;
        }
        let overflow = node
            .children
            .first()
            .and_then(|child| self.renders.get(child.0))
            .is_some_and(|child| {
                let placement = offset + child.offset;
                placement.x < 0.
                    || placement.y < 0.
                    || placement.x + child.size.width > node.size.width
                    || placement.y + child.size.height > node.size.height
            });
        node.object.layers.apply_overflow_clip_with_coverage(
            &mut self.compositor,
            node.size,
            clip_behavior,
            overflow,
        );
    }

    /// Only the affine fallback changes descendant geometry. Read the
    /// retained transform already applied to paint, not the next pending
    /// spring value, so input cannot move ahead of the displayed frame.
    pub(super) fn automatic_matrix_content(&self, node: &RenderNode) -> Option<CoreTransform> {
        use crate::scroll_behavior::OverscrollStyle::Stretch;
        let style = match node.object.kind() {
            RenderKind::Scroll { behavior, .. } => behavior.overscroll,
            RenderKind::SliverViewport { config } => config.behavior.overscroll,
            RenderKind::TwoDimensionalScrollView { .. } => {
                return node
                    .object
                    .layers
                    .grid_matrix_content_transform(&self.compositor);
            }
            _ => return None,
        };
        if !matches!(
            style,
            Stretch {
                shader_filter: false
            }
        ) {
            return None;
        }
        let (incular_rendering::LayerKind::Transform { transform, .. }, _) =
            self.compositor.layer(node.object.layers.content()?)?
        else {
            return None;
        };
        (!transform.is_translation()).then_some(*transform)
    }

    pub(super) fn child_content_transform(&self, id: RenderObjectId) -> CoreTransform {
        let node = self.render_live(id, "child transform render must remain live");
        match node.object.kind() {
            RenderKind::Scroll {
                controller,
                axis,
                reverse,
                ..
            } => self.automatic_matrix_content(node).unwrap_or_else(|| {
                CoreTransform::translation(scroll_translation(controller, *axis, *reverse))
            }),
            RenderKind::SliverViewport { config } => self
                .automatic_matrix_content(node)
                .unwrap_or_else(|| CoreTransform::translation(sliver_scroll_translation(config))),
            RenderKind::TwoDimensionalScrollView { .. } => self
                .automatic_matrix_content(node)
                .unwrap_or(CoreTransform::IDENTITY),
            RenderKind::PersistentHeader {
                controller,
                axis,
                reverse,
                pinned,
            } => CoreTransform::translation(
                self.persistent_header_translation(id, controller, *axis, *reverse, *pinned),
            ),
            RenderKind::Translate { controller } => CoreTransform::translation(controller.offset()),
            RenderKind::Follower { .. } => self.follower_content_transform(id),
            RenderKind::TextField(field) => super::text::editable_inline_origin(node, field)
                .map_or(CoreTransform::IDENTITY, CoreTransform::translation),
            _ => self
                .content_transform(id)
                .unwrap_or(CoreTransform::IDENTITY),
        }
    }
    /// Resolved follower placement, or `None` when the content must stay
    /// hidden: unlinked without `show_when_unlinked`, or linked behind a
    /// singular ancestor chain that admits no inverse. Both match what the
    /// compositor culls, so paint, hit testing, and semantics agree.
    fn follower_resolved_transform(&self, id: RenderObjectId) -> Option<CoreTransform> {
        let node = self.render_live(id, "follower render must remain live");
        let RenderKind::Follower {
            link,
            show_when_unlinked,
            offset,
            target_anchor,
            follower_anchor,
        } = node.object.kind()
        else {
            return Some(CoreTransform::IDENTITY);
        };
        let Some((leader_transform, leader_size)) = self.compositor.leader_placement(link) else {
            // An unlinked follower remains at its normal layout placement
            // when requested; a hidden one is culled by the compositor.
            return show_when_unlinked.then_some(CoreTransform::IDENTITY);
        };
        let base = self.render_world_transform(id);
        let world = resolve_linked_follower_world_transform(
            leader_transform,
            leader_size,
            *target_anchor,
            node.size,
            *follower_anchor,
            *offset,
        );
        Some(base.inverse()?.then(world))
    }

    pub(super) fn follower_content_transform(&self, id: RenderObjectId) -> CoreTransform {
        self.follower_resolved_transform(id)
            .unwrap_or(CoreTransform::IDENTITY)
    }

    /// Whether a follower's content is observable. Linked followers always
    /// are when placement resolves; unlinked followers only with
    /// `show_when_unlinked`. Anything this reports hidden is also culled
    /// by the compositor, so hidden content is never interactive or
    /// semantically exposed.
    pub(super) fn follower_content_visible(&self, id: RenderObjectId) -> bool {
        self.follower_resolved_transform(id).is_some()
    }
    /// Places `child` at `offset` in its parent's coordinate space. Returns
    /// the child's placement layer and whether it moved. Every write of a
    /// render's offset goes through here, so a move always drops the
    /// parent's child hit index.
    pub(super) fn place_render(
        &mut self,
        child: RenderObjectId,
        offset: Offset,
        invariant: &'static str,
    ) -> (incular_rendering::LayerId, bool) {
        let node = self.render_live_mut(child, invariant);
        let moved = node.offset != offset;
        node.offset = offset;
        let (layer, parent) = (node.object.layers.root, node.parent);
        if moved {
            self.invalidate_child_hit_index(parent);
        }
        (layer, moved)
    }

    /// Applies a new render configuration. A change that affects hit
    /// testing drops the parent's child hit index, since the child may now
    /// take hits outside its layout box.
    pub(super) fn update_render_kind(
        &mut self,
        render: RenderObjectId,
        kind: RenderKind,
        invariant: &'static str,
    ) -> Invalidation {
        let node = self.render_live_mut(render, invariant);
        // A viewport ends requests depending on its configuration.
        let changes_role = matches!(kind, RenderKind::SliverViewport { .. })
            || std::mem::discriminant(node.object.kind()) != std::mem::discriminant(&kind);
        let invalidation = node.object.update_kind(kind);
        let parent = node.parent;
        if changes_role {
            self.end_marked_path(render);
        }
        if invalidation.contains(Invalidation::HIT_TEST) {
            self.invalidate_child_hit_index(parent);
        }
        invalidation
    }

    /// Drops `parent`'s child hit index after one of its children moved,
    /// resized or changed how it is hit, or its child list changed. A
    /// layout builder or Positioned entry spans its child, so the walk
    /// continues past either wrapper.
    pub(super) fn invalidate_child_hit_index(&mut self, parent: Option<RenderObjectId>) {
        let mut parent = parent;
        while let Some(node) = parent.and_then(|parent| self.renders.get_mut(parent.0)) {
            if let Some(index) = node.hit_index.take() {
                // Kept for the next index built, which reuses its buffers.
                self.spare_hit_index.set(Some(index));
            }
            if !matches!(
                node.object.kind(),
                RenderKind::LayoutBuilder | RenderKind::Positioned { .. }
            ) {
                break;
            }
            parent = node.parent;
        }
    }

    pub(super) fn precise_sliver_placement(
        &self,
        id: RenderObjectId,
        node: &RenderNode,
    ) -> Option<CoreTransform> {
        if self.precise_sliver_placements.is_empty() {
            return None;
        }
        self.precise_sliver_placements
            .get(&id)
            .filter(|(parent, _)| node.parent == Some(*parent))
            .map(|(_, placement)| *placement)
    }

    pub(super) fn render_placement(&self, id: RenderObjectId, node: &RenderNode) -> CoreTransform {
        self.precise_sliver_placement(id, node)
            .unwrap_or_else(|| CoreTransform::translation(node.offset))
    }

    pub(super) fn render_world_transform(&self, id: RenderObjectId) -> CoreTransform {
        // The ancestor path, leaf first: on the stack up to `INLINE` deep.
        const INLINE: usize = 64;
        let mut inline = [id; INLINE];
        let mut deeper = Vec::new();
        let mut len = 0;
        let mut current = id;
        loop {
            if len < INLINE {
                inline[len] = current;
            } else {
                deeper.push(current);
            }
            len += 1;
            if self.view_space_overlay_roots.contains(&current) {
                break;
            }
            let node = self.render_live(current, "world-transform ancestor must remain live");
            let Some(parent) = node.parent else {
                break;
            };
            current = parent;
        }
        // Root first, composed in the same order as before so the result is
        // bit-identical.
        let mut path = deeper
            .iter()
            .rev()
            .chain(inline[..len.min(INLINE)].iter().rev())
            .copied()
            .peekable();
        let mut world = self.world_root_transform(current);
        while let Some(current) = path.next() {
            let node = self.render_live(current, "world-transform path render must remain live");
            world = world.then(self.render_placement(current, node));
            if path.peek().is_some() {
                world = world.then(self.child_content_transform(current));
            }
        }
        world
    }

    /// The space a path's topmost render object is placed in.
    fn world_root_transform(&self, root: RenderObjectId) -> CoreTransform {
        self.rendered_overlay_spaces
            .get(&root)
            .map_or(CoreTransform::IDENTITY, |space| space.paint_to_view)
    }

    /// [`Self::render_world_transform`] for many targets at once: what several of
    /// them have in common is composed once. `None` below a projection.
    pub(super) fn focus_affine_world_transform(
        &self,
        id: RenderObjectId,
        shared: &mut ContentWorlds,
    ) -> Option<CoreTransform> {
        let ContentWorlds { known, path } = shared;
        path.clear();
        let mut current = id;
        let mut node = self.render_live(current, "world-transform ancestor must remain live");
        // Leaf first, up to the root or to an ancestor that is known.
        let mut world = loop {
            path.push(current);
            let parent = if self.view_space_overlay_roots.contains(&current) {
                None
            } else {
                node.parent
            };
            let Some(parent) = parent else {
                break Some(self.world_root_transform(current));
            };
            node = self.render_live(parent, "world-transform ancestor must remain live");
            if edge_has_projective_paint(node, current, true) {
                break None;
            }
            if node.children.len() > 1
                && let Some(&world) = known.get(&parent)
            {
                break world;
            }
            current = parent;
        };
        // Root first, in the order of `render_world_transform`, so the result
        // is bit-identical.
        for &ancestor in path[1..].iter().rev() {
            world = world.map(|world| {
                let node =
                    self.render_live(ancestor, "world-transform path render must remain live");
                world
                    .then(self.render_placement(ancestor, node))
                    .then(self.child_content_transform(ancestor))
            });
            // Only where paths part can another one come by.
            if self.render_live(ancestor, "shared ancestor").children.len() > 1 {
                known.insert(ancestor, world);
            }
        }
        let node = self.render_live(id, "world-transform path render must remain live");
        world.map(|world| world.then(self.render_placement(id, node)))
    }

    fn inline_child_has_no_paint_placement(
        &self,
        child: RenderObjectId,
        parent: RenderObjectId,
    ) -> bool {
        !self.paragraphs_with_omitted_children.is_empty()
            && self.paragraphs_with_omitted_children.contains(&parent)
            && self
                .render_live(parent, "inline paint transform parent")
                .inline_visible_children()
                .is_some_and(|visible| !visible.contains(&child))
    }

    // A parked sliver child or a text placeholder without a laid-out box
    // has no paint placement. Cached rows and visible inline children do.
    fn child_has_zero_paint_transform(
        &self,
        child: RenderObjectId,
        child_node: &RenderNode,
        parent: RenderObjectId,
    ) -> bool {
        (child_node.parked
            && matches!(
                self.render_live(parent, "sliver paint transform parent")
                    .object
                    .kind(),
                RenderKind::SliverViewport { .. }
            ))
            || self.inline_child_has_no_paint_placement(child, parent)
    }

    fn paint_path_contains(
        &self,
        mut render: RenderObjectId,
        check: impl Fn(RenderObjectId, &RenderNode, RenderObjectId) -> bool,
    ) -> bool {
        while !self.view_space_overlay_roots.contains(&render) {
            let child = self.render_live(render, "paint transform child");
            let Some(parent) = child.parent else {
                break;
            };
            if check(render, child, parent) {
                return true;
            }
            render = parent;
        }
        false
    }

    fn paint_path_is_zero(&self, render: RenderObjectId) -> bool {
        (!self.tracked.sliver_viewports.is_empty()
            || !self.paragraphs_with_omitted_children.is_empty())
            && self.paint_path_contains(render, |child, node, parent| {
                self.child_has_zero_paint_transform(child, node, parent)
            })
    }

    pub(super) fn paint_path_has_omitted_inline_child(&self, render: RenderObjectId) -> bool {
        !self.paragraphs_with_omitted_children.is_empty()
            && self.paint_path_contains(render, |child, _, parent| {
                self.inline_child_has_no_paint_placement(child, parent)
            })
    }

    /// Full paint placement of a render relative to its owning view. Walk
    /// from the leaf so opt-in geometry observers need no temporary path.
    pub(super) fn render_world_paint_matrix(&self, id: RenderObjectId) -> incular_core::Matrix4 {
        self.render_world_paint_matrix_with_wheel_projection(id, false)
    }

    pub(super) fn render_world_paint_matrix_with_wheel_projection(
        &self,
        id: RenderObjectId,
        project_wheels: bool,
    ) -> incular_core::Matrix4 {
        use incular_core::Matrix4;
        let mut matrix = Matrix4::IDENTITY;
        let mut current = id;
        loop {
            let node = self.render_live(current, "paint matrix ancestor must remain live");
            matrix = Matrix4::from_affine(self.render_placement(current, node)).multiply(matrix);
            if self.view_space_overlay_roots.contains(&current) {
                return self
                    .rendered_overlay_spaces
                    .get(&current)
                    .map_or(matrix, |space| {
                        Matrix4::from_affine(space.paint_to_view).multiply(matrix)
                    });
            }
            let Some(parent) = node.parent else {
                return matrix;
            };
            if self.child_has_zero_paint_transform(current, node, parent) {
                return Matrix4::ZERO;
            }
            if project_wheels && let Some(projection) = self.wheel_row_projection(parent, current) {
                matrix = projection.multiply(matrix);
            }
            matrix = self.child_content_paint_matrix(parent).multiply(matrix);
            current = parent;
        }
    }

    /// Composes the paint placement of one child during a top-down
    /// diagnostic traversal. The ordinary single-node lookup walks upward.
    #[cfg(feature = "devtools")]
    pub(super) fn inspector_child_paint_matrix(
        &self,
        parent: RenderObjectId,
        child: RenderObjectId,
        parent_content_world: incular_core::Matrix4,
    ) -> incular_core::Matrix4 {
        use incular_core::Matrix4;
        if self.view_space_overlay_roots.contains(&child) {
            return self.render_world_paint_matrix(child);
        }
        let node = self.render_live(child, "child of an inspector paint node");
        if self.child_has_zero_paint_transform(child, node, parent) {
            return Matrix4::ZERO;
        }
        parent_content_world.multiply(Matrix4::from_affine(self.render_placement(child, node)))
    }

    #[cfg(feature = "devtools")]
    pub(super) fn inspector_content_paint_matrix(
        &self,
        id: RenderObjectId,
    ) -> incular_core::Matrix4 {
        self.child_content_paint_matrix(id)
    }

    fn wheel_row_projection(
        &self,
        parent: RenderObjectId,
        child: RenderObjectId,
    ) -> Option<incular_core::Matrix4> {
        let wheel = self.renders.get(parent.0)?.wheel_state()?;
        // Back-facing rows are laid out but lack a painted placement.
        // Leave their existing layout geometry alone.
        if !wheel.front_facing_children.contains(&child) {
            return None;
        }
        let row = wheel
            .projected_rows
            .iter()
            .find(|row| row.render == child)?;
        Some(incular_core::Matrix4::from_columns(
            row.flat_to_paint.values.map(f64::from),
        ))
    }

    pub(super) fn render_paint_matrix_relative_to_ancestor(
        &self,
        id: RenderObjectId,
        target: RenderObjectId,
    ) -> Option<incular_core::Matrix4> {
        self.render_paint_matrix_relative_to_ancestor_with_wheel_projection(id, target, false)
    }

    fn render_paint_matrix_relative_to_ancestor_with_wheel_projection(
        &self,
        mut id: RenderObjectId,
        target: RenderObjectId,
        project_wheels: bool,
    ) -> Option<incular_core::Matrix4> {
        use incular_core::Matrix4;
        let mut matrix = Matrix4::IDENTITY;
        while id != target {
            if self.view_space_overlay_roots.contains(&id) {
                return None;
            }
            let node = self.renders.get(id.0)?;
            let parent = node.parent?;
            if self.child_has_zero_paint_transform(id, node, parent) {
                return Some(Matrix4::ZERO);
            }
            let mut offset = Matrix4::from_affine(self.render_placement(id, node));
            if project_wheels && let Some(projection) = self.wheel_row_projection(parent, id) {
                offset = projection.multiply(offset);
            }
            matrix = self
                .child_content_paint_matrix(parent)
                .multiply(offset)
                .multiply(matrix);
            id = parent;
        }
        Some(matrix)
    }

    pub(super) fn child_content_paint_matrix(&self, id: RenderObjectId) -> incular_core::Matrix4 {
        use incular_core::Matrix4;
        let node = self.render_live(id, "paint matrix parent must remain live");
        if let Some(matrix) = node.object.kind().projective_content(node.size) {
            return matrix;
        }
        if matches!(node.object.kind(), RenderKind::FittedBox { .. })
            && !self.fitted_content_is_visible(id)
        {
            return Matrix4::ZERO;
        }
        if let RenderKind::Transform {
            origin,
            alignment,
            fraction: None,
            slot: None,
            ..
        } = node.object.kind()
            && let Some(element) = self.element_for_render(id)
            && let Some(entry) = self.elements.get(element.0)
            && let WidgetKind::Transform {
                source_matrix: Some(matrix),
                ..
            } = entry.widget.kind()
        {
            let pivot = alignment
                .map(|align| origin.unwrap_or(Offset::ZERO) + align.along_size(node.size))
                .or(*origin)
                .unwrap_or(Offset::new(node.size.width * 0.5, node.size.height * 0.5));
            let (x, y) = (f64::from(pivot.x), f64::from(pivot.y));
            return Matrix4::translation(x, y, 0.)
                .multiply(**matrix)
                .multiply(Matrix4::translation(-x, -y, 0.));
        }
        Matrix4::from_affine(self.child_content_transform(id))
    }

    /// Appends the painted placement of a direct render child to a matrix
    /// (Flutter `RenderObject.applyPaintTransform`). The ordinary retained
    /// scene projects onto XY, but the query preserves a source Matrix4's
    /// depth. A suppressed FittedBox child, or an inline or sliver child
    /// without a paint placement, sets the entire matrix to zero.
    ///
    /// Returns false and leaves the matrix unchanged if the render IDs
    /// do not describe a laid-out parent and its live direct child.
    pub fn apply_child_paint_transform(
        &self,
        parent: RenderObjectId,
        child: RenderObjectId,
        matrix: &mut incular_core::Matrix4,
    ) -> bool {
        let (Some(parent_node), Some(child_node)) =
            (self.renders.get(parent.0), self.renders.get(child.0))
        else {
            return false;
        };
        let no_placement = self.child_has_zero_paint_transform(child, child_node, parent);
        if child_node.parent != Some(parent)
            || parent_node.parked
            || (child_node.parked && !no_placement)
            || parent_node.geometry.constraints.is_none()
            || child_node.geometry.constraints.is_none()
        {
            return false;
        }
        if no_placement
            || matches!(parent_node.object.kind(), RenderKind::FittedBox { .. })
                && !self.fitted_content_is_visible(parent)
        {
            *matrix = incular_core::Matrix4::ZERO;
        } else {
            let mut placement =
                incular_core::Matrix4::from_affine(self.render_placement(child, child_node));
            if let Some(projection) = self.wheel_row_projection(parent, child) {
                placement = projection.multiply(placement);
            }
            *matrix = matrix.multiply(self.child_content_paint_matrix(parent).multiply(placement));
        }
        true
    }

    /// Qualifies a mounted element with its owning tree. The resulting
    /// address cannot accidentally resolve to the same arena slot in a
    /// different window.
    #[must_use]
    pub fn element_address(&self, element: ElementId) -> Option<ElementAddress> {
        self.element_exists(element).then_some(ElementAddress {
            tree: self.tree_id(),
            element,
        })
    }

    /// Returns the full paint matrix from this element to the destination
    /// (Flutter getTransformTo), or to the view's logical coordinates.
    /// Unlike [Self::element_transform_to], depth and perspective are
    /// preserved. A singular destination yields the homogeneous zero
    /// matrix; the coordinate projection used for input is separate.
    pub fn element_paint_matrix_to(
        &self,
        source: ElementId,
        destination: Option<ElementAddress>,
    ) -> Result<incular_core::Matrix4, TreeError> {
        use incular_core::Matrix4;
        let from = self
            .render_id(source)
            .ok_or(TreeError::MissingElement(source))?;
        let Some(destination) = destination else {
            return Ok(self.render_world_paint_matrix_with_wheel_projection(from, true));
        };
        if destination.tree != self.tree_id() {
            return Err(TreeError::UnrelatedRenderTrees);
        }
        let to = self
            .render_id(destination.element)
            .ok_or(TreeError::MissingElement(destination.element))?;
        if from == to {
            return Ok(Matrix4::IDENTITY);
        }
        let parent = |id: RenderObjectId| self.renders.get(id.0).and_then(|node| node.parent);
        if !self.view_space_overlay_roots.is_empty() {
            let overlay_root = |mut id| loop {
                if self.view_space_overlay_roots.contains(&id) {
                    break Some(id);
                }
                id = parent(id)?;
            };
            if overlay_root(from) != overlay_root(to) {
                let target = self.render_world_paint_matrix_with_wheel_projection(to, true);
                return Ok(target.inverse().map_or(Matrix4::ZERO, |inverse| {
                    inverse
                        .multiply(self.render_world_paint_matrix_with_wheel_projection(from, true))
                }));
            }
        }
        let depth = |mut id| {
            let mut depth = 0;
            while let Some(next) = parent(id) {
                id = next;
                depth += 1;
            }
            depth
        };
        let (mut a, mut b) = (from, to);
        let (mut a_depth, mut b_depth) = (depth(a), depth(b));
        while a != b {
            let (advance_a, advance_b) = (a_depth >= b_depth, a_depth <= b_depth);
            if advance_a {
                a = parent(a).ok_or(TreeError::UnrelatedRenderTrees)?;
                a_depth -= 1;
            }
            if advance_b {
                b = parent(b).ok_or(TreeError::UnrelatedRenderTrees)?;
                b_depth -= 1;
            }
        }
        let from_transform = self
            .render_paint_matrix_relative_to_ancestor_with_wheel_projection(from, a, true)
            .ok_or(TreeError::UnrelatedRenderTrees)?;
        let to_transform = self
            .render_paint_matrix_relative_to_ancestor_with_wheel_projection(to, a, true)
            .ok_or(TreeError::UnrelatedRenderTrees)?;
        // Flutter multiplies the inverse destination path on the right.
        Ok(to_transform
            .inverse()
            .map_or(Matrix4::ZERO, |inverse| from_transform.multiply(inverse)))
    }

    /// Returns the paint transform from this element to an explicit render
    /// destination, or to the view's logical coordinates if absent.
    /// A singular destination yields a zero affine projection. A genuinely
    /// perspective map cannot be represented by this affine API.
    pub fn element_transform_to(
        &self,
        source: ElementId,
        destination: Option<ElementAddress>,
    ) -> Result<CoreTransform, TreeError> {
        if let Some(matrix) = self.projective_element_transform(source, destination)? {
            return if matrix == incular_core::Matrix4::ZERO {
                Ok(CoreTransform::scale(0.))
            } else {
                matrix
                    .affine_xy_plane()
                    .ok_or(TreeError::NonAffineElementTransform)
            };
        }
        Ok(self
            .resolve_element_transform(source, destination)?
            .unwrap_or_else(|| CoreTransform::scale(0.)))
    }

    pub(super) fn has_projective_paint_ancestor(
        &self,
        mut render: RenderObjectId,
        include_wheels: bool,
    ) -> bool {
        while !self.view_space_overlay_roots.contains(&render) {
            let Some(parent) = self.renders.get(render.0).and_then(|node| node.parent) else {
                break;
            };
            let Some(node) = self.renders.get(parent.0) else {
                break;
            };
            if edge_has_projective_paint(node, render, include_wheels) {
                return true;
            }
            render = parent;
        }
        false
    }

    fn projective_element_transform(
        &self,
        source: ElementId,
        destination: Option<ElementAddress>,
    ) -> Result<Option<incular_core::Matrix4>, TreeError> {
        use incular_core::Matrix4;
        let from = self
            .render_id(source)
            .ok_or(TreeError::MissingElement(source))?;
        let to = destination
            .map(|destination| {
                if destination.tree != self.tree_id() {
                    return Err(TreeError::UnrelatedRenderTrees);
                }
                self.render_id(destination.element)
                    .ok_or(TreeError::MissingElement(destination.element))
            })
            .transpose()?;
        if !self.has_projective_paint_ancestor(from, true)
            && !to.is_some_and(|to| self.has_projective_paint_ancestor(to, true))
        {
            return Ok(None);
        }
        let Some(to) = to else {
            return Ok(Some(
                self.render_world_paint_matrix_with_wheel_projection(from, true),
            ));
        };
        if let Some(relative) =
            self.render_paint_matrix_relative_to_ancestor_with_wheel_projection(from, to, true)
        {
            return Ok(Some(relative));
        }
        let planar = incular_gestures::RawPointerEvent::remove_perspective_transform;
        Ok(Some(
            planar(self.render_world_paint_matrix_with_wheel_projection(to, true))
                .inverse_xy_plane()
                .map_or(Matrix4::ZERO, |inverse| {
                    inverse.multiply(planar(
                        self.render_world_paint_matrix_with_wheel_projection(from, true),
                    ))
                }),
        ))
    }

    pub(super) fn resolve_element_transform(
        &self,
        source: ElementId,
        destination: Option<ElementAddress>,
    ) -> Result<Option<CoreTransform>, TreeError> {
        let mut from = self
            .render_id(source)
            .ok_or(TreeError::MissingElement(source))?;
        let Some(destination) = destination else {
            return Ok((!self.paint_path_is_zero(from)).then(|| self.render_world_transform(from)));
        };
        if destination.tree != self.tree_id() {
            return Err(TreeError::UnrelatedRenderTrees);
        }
        let mut to = self
            .render_id(destination.element)
            .ok_or(TreeError::MissingElement(destination.element))?;
        if from == to {
            return Ok(Some(CoreTransform::IDENTITY));
        }
        if !self.view_space_overlay_roots.is_empty() {
            let coordinate_root = |mut render| {
                loop {
                    if self.view_space_overlay_roots.contains(&render) {
                        return Some(render);
                    }
                    render = self.renders.get(render.0)?.parent?;
                }
            };
            if coordinate_root(from) != coordinate_root(to) {
                if self.paint_path_is_zero(from) || self.paint_path_is_zero(to) {
                    return Ok(None);
                }
                return Ok(self
                    .render_world_transform(to)
                    .inverse()
                    .map(|inverse| inverse.then(self.render_world_transform(from))));
            }
        }

        let depth = |mut render| {
            let mut depth = 0;
            while let Some(parent) = self.render_live(render, "live render path").parent {
                render = parent;
                depth += 1;
            }
            depth
        };
        let edge = |child| -> Result<_, TreeError> {
            let node = self.render_live(child, "live render path");
            let parent = node.parent.ok_or(TreeError::UnrelatedRenderTrees)?;
            let transform =
                (!self.child_has_zero_paint_transform(child, node, parent)).then(|| {
                    self.child_content_transform(parent)
                        .then(self.render_placement(child, node))
                });
            Ok((parent, transform))
        };
        let mut from_depth = depth(from);
        let mut to_depth = depth(to);
        let mut from_transform = CoreTransform::IDENTITY;
        let mut to_transform = CoreTransform::IDENTITY;
        while from != to {
            // Process both sides at the same depth using the pre-step depths.
            let move_from = from_depth >= to_depth;
            let move_to = from_depth <= to_depth;
            if move_from {
                let (parent, hop) = edge(from)?;
                from = parent;
                from_depth -= 1;
                let Some(hop): Option<CoreTransform> = hop else {
                    return Ok(None);
                };
                from_transform = hop.then(from_transform);
            }
            if move_to {
                let (parent, hop) = edge(to)?;
                to = parent;
                to_depth -= 1;
                let Some(hop) = hop else {
                    return Ok(None);
                };
                to_transform = hop.then(to_transform);
            }
        }
        // Flutter getTransformTo composes the inverse destination path on
        // the right, after finding the common ancestor.
        Ok(to_transform
            .inverse()
            .map(|inverse| from_transform.then(inverse)))
    }

    /// Projects a local point to the view, or to the given ancestor.
    /// NaN coordinates indicate an unprojectable singular destination.
    pub fn element_local_to_global(
        &self,
        source: ElementId,
        point: Offset,
        ancestor: Option<ElementAddress>,
    ) -> Result<Offset, TreeError> {
        if let Some(matrix) = self.projective_element_transform(source, ancestor)? {
            let point = matrix.transform_point(incular_core::Point64::new(
                f64::from(point.x),
                f64::from(point.y),
            ));
            return Ok(Offset::new(point.x as f32, point.y as f32));
        }
        Ok(self
            .resolve_element_transform(source, ancestor)?
            .map_or(Offset::new(f32::NAN, f32::NAN), |transform| {
                transform.transform_point(point)
            }))
    }

    /// Converts a view point, or an ancestor's point, to an element's own
    /// layout plane. A singular projection has no inverse and returns
    /// the zero offset, like Flutter's `globalToLocal`.
    pub fn element_global_to_local(
        &self,
        element: ElementId,
        point: Offset,
        ancestor: Option<ElementAddress>,
    ) -> Result<Offset, TreeError> {
        if let Some(matrix) = self.projective_element_transform(element, ancestor)? {
            return Ok(matrix
                .unproject_xy_plane(incular_core::Point64::new(
                    f64::from(point.x),
                    f64::from(point.y),
                ))
                .map_or(Offset::ZERO, |point| {
                    Offset::new(point.x as f32, point.y as f32)
                }));
        }
        Ok(self
            .resolve_element_transform(element, ancestor)?
            .and_then(|transform| transform.inverse_transform_point(point))
            .unwrap_or(Offset::ZERO))
    }

    /// Laid-out geometry of a frame-ticker node, for motion that reacts to
    /// layout (in-view, layout and shared transitions, reordering).
    pub(super) fn frame_geometry(&self, id: RenderObjectId) -> FrameGeometry {
        use std::hash::{BuildHasher, BuildHasherDefault};
        let size = self
            .render_live(id, "geometry render must remain live")
            .size;
        let mut content = Offset::ZERO;
        let mut layout = Offset::ZERO;
        let mut scroll_scope = 0;
        let mut in_painting_sliver_range = true;
        let mut in_content = true;
        let mut viewport =
            Rect::from_origin_size(Offset::ZERO, self.root_layout_size().unwrap_or(Size::ZERO));
        let mut cursor = Some(id);
        while let Some(current) = cursor {
            let node = self.render_live(current, "geometry ancestor must remain live");
            in_painting_sliver_range &= node.participates_in_paint();
            let scroll = match node.object.kind() {
                RenderKind::Scroll {
                    controller,
                    axis,
                    reverse,
                    ..
                } => Some(scroll_translation(controller, *axis, *reverse)),
                RenderKind::SliverViewport { config } => Some(sliver_scroll_translation(config)),
                _ => None,
            };
            if current != id
                && let Some(translation) = scroll
            {
                if in_content {
                    in_content = false;
                    scroll_scope =
                        BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default()
                            .hash_one(current);
                }
                let scroll_size = self.render_live(current, "viewport must remain live").size;
                let rect = self
                    .render_world_transform(current)
                    .transform_rect_bbox(Rect::from_origin_size(Offset::ZERO, scroll_size));
                viewport = viewport
                    .intersection(rect)
                    .unwrap_or(Rect::from_origin_size(rect.origin, Size::ZERO));
                layout = layout + translation;
            }
            if in_content {
                content = content + node.offset;
            }
            layout = layout + node.offset;
            cursor = node.parent;
        }
        let local = Rect::from_origin_size(Offset::ZERO, size);
        let world_transform = self.render_world_transform(id);
        let visual = world_transform.transform_rect_bbox(local);
        let own = self.render_live(id, "geometry render must remain live");
        // The nearest ancestor box that differs from the node's own box:
        // single-child wrappers that only pass the size through are skipped.
        let own_rect = Rect::from_origin_size(layout, size);
        let mut parent_rect = own_rect;
        let mut origin = layout - own.offset;
        let mut cursor = own.parent;
        while let Some(current) = cursor {
            let node = self.render_live(current, "geometry ancestor must remain live");
            let rect = Rect::from_origin_size(origin, node.size);
            if rect != own_rect {
                parent_rect = rect;
                break;
            }
            origin = origin - node.offset;
            cursor = node.parent;
        }
        FrameGeometry {
            world_transform,
            in_painting_sliver_range,
            content_rect: Rect::from_origin_size(content, size),
            layout_rect: Rect::from_origin_size(layout, size),
            visual_rect: visual,
            viewport,
            scroll_scope,
            parent_rect,
        }
    }
    /// Returns the retained world-space origin of a render object, including
    /// scrolling and compositor translations applied along its ancestor path.
    #[doc(hidden)]
    pub fn render_origin(&self, mut id: RenderObjectId) -> Offset {
        let mut origin = Offset::ZERO;
        loop {
            let node = self.render_live(id, "render-origin path must remain live");
            origin = origin + node.offset;
            match node.object.kind() {
                RenderKind::Scroll {
                    controller,
                    axis,
                    reverse,
                    ..
                } => origin = origin + scroll_translation(controller, *axis, *reverse),
                RenderKind::SliverViewport { config } => {
                    origin = origin + sliver_scroll_translation(config)
                }
                RenderKind::PersistentHeader {
                    controller,
                    axis,
                    reverse,
                    pinned,
                } => {
                    origin = origin
                        + self
                            .persistent_header_translation(id, controller, *axis, *reverse, *pinned)
                }
                RenderKind::Translate { controller } => origin = origin + controller.offset(),
                _ => {}
            }
            let Some(parent) = node.parent else {
                return origin;
            };
            id = parent;
        }
    }
    /// World origin of a render object's viewport/picture. Unlike
    /// `render_origin`, this deliberately does not apply the object's own
    /// scrolling transform: a scrollbar is attached to that viewport, not to
    /// its scrolling content. Ancestor transforms still apply.
    pub(super) fn render_viewport_origin(&self, mut id: RenderObjectId) -> Offset {
        let mut origin = Offset::ZERO;
        let mut is_self = true;
        loop {
            let node = self.render_live(id, "viewport-origin path must remain live");
            origin = origin + node.offset;
            if !is_self {
                match node.object.kind() {
                    RenderKind::Scroll {
                        controller,
                        axis,
                        reverse,
                        ..
                    } => origin = origin + scroll_translation(controller, *axis, *reverse),
                    RenderKind::SliverViewport { config } => {
                        origin = origin + sliver_scroll_translation(config)
                    }
                    RenderKind::PersistentHeader {
                        controller,
                        axis,
                        reverse,
                        pinned,
                    } => {
                        origin = origin
                            + self.persistent_header_translation(
                                id, controller, *axis, *reverse, *pinned,
                            )
                    }
                    RenderKind::Translate { controller } => origin = origin + controller.offset(),
                    _ => {}
                }
            }
            let Some(parent) = node.parent else {
                return origin;
            };
            id = parent;
            is_self = false;
        }
    }
    /// Returns the compositor-only compensation for a persistent header. A
    /// header remains a normal flow child; when it reaches the viewport edge,
    /// this transform cancels its parent's scroll transform. The following
    /// persistent sibling limits the compensation and pushes it away.
    pub(super) fn persistent_header_translation(
        &self,
        header: RenderObjectId,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
        pinned: bool,
    ) -> Offset {
        if !pinned {
            return Offset::ZERO;
        }
        let Some((scroll, flow_position)) = self.scroll_flow_position(header, controller, axis)
        else {
            return Offset::ZERO;
        };
        let header_extent = self
            .renders
            .get(header.0)
            .map_or(0., |node| axis.main_extent(node.size));
        let viewport_extent = self
            .renders
            .get(scroll.0)
            .map_or(0., |node| axis.main_extent(node.size));
        let owner = self.render_live(scroll, "scroll owner must remain live");
        let physical_scroll = if let RenderKind::SliverViewport { config } = owner.object.kind() {
            -scroll_delta_for_axis(axis, sliver_scroll_translation(config))
        } else {
            physical_scroll_offset(controller, reverse)
        };
        let current_position = flow_position - physical_scroll;
        let leading_position = if reverse {
            (viewport_extent - header_extent).max(0.)
        } else {
            0.
        };
        let next_y = self
            .renders
            .iter()
            .filter_map(|(raw, node)| match node.object.kind() {
                RenderKind::PersistentHeader {
                    controller: candidate,
                    axis: candidate_axis,
                    reverse: candidate_reverse,
                    pinned: candidate_pinned,
                } if candidate == controller
                    && *candidate_axis == axis
                    && *candidate_reverse == reverse
                    && *candidate_pinned =>
                {
                    self.scroll_flow_position(RenderObjectId(raw), candidate, axis)
                        .filter(|(candidate_scroll, position)| {
                            *candidate_scroll == scroll && *position > flow_position
                        })
                        .map(|(_, position)| position)
                }
                _ => None,
            })
            .min_by(|left, right| left.total_cmp(right));
        let translation = (leading_position - current_position).max(0.);
        let translation = next_y.map_or(translation, |next| {
            // The push distance is a flow-space relationship between
            // neighboring headers.  Applying the current scroll offset here
            // would double-count the content transform and make a preceding
            // header disappear too early.
            translation.min((next - flow_position - header_extent).max(0.))
        });
        axis.offset(translation, 0.)
    }
    /// Static y-position within the scroll content and the matching scroll
    /// viewport. Dynamic scroll/pinning transforms are deliberately excluded.
    pub(super) fn scroll_flow_position(
        &self,
        mut id: RenderObjectId,
        controller: &ScrollController,
        axis: Axis,
    ) -> Option<(RenderObjectId, f32)> {
        let mut position = 0.;
        loop {
            let node = self.renders.get(id.0)?;
            position += match axis {
                Axis::Horizontal => node.offset.x,
                Axis::Vertical => node.offset.y,
            };
            if let RenderKind::Scroll {
                controller: viewport,
                ..
            } = node.object.kind()
                && viewport == controller
            {
                return Some((id, position));
            }
            id = node.parent?;
        }
    }

    pub(super) fn mark_render_dirty(
        &mut self,
        id: RenderObjectId,
        flags: DirtyFlags,
        propagate_layout: bool,
    ) {
        let already_dirty = self
            .renders
            .get(id.0)
            .is_some_and(|node| node.dirty.contains(flags));
        self.diagnostics.dirty_requests += 1;
        if already_dirty {
            self.diagnostics.dirty_queue_deduplicated += 1;
        } else {
            self.diagnostics.dirty_queue_insertions += 1;
        }
        let needs_layout = flags.contains(DirtyFlags::LAYOUT);
        let needs_paint = flags.contains(DirtyFlags::PAINT);
        // The topmost node this walk dirtied, where paint propagation resumes.
        let mut top = id;
        let mut current = Some(id);
        // Whether a probe read a node on the path: its reader may sit above
        // any boundary, so the request then goes all the way up.
        // A check records a tentative layout mark, never a direct one.
        // An opaque edge restores ordinary propagation above that point.
        let mut check_child = None;
        // Which requests may stop at a relayout boundary
        // (`stops_at_relayout_boundary`).
        let bounded = needs_layout
            && propagate_layout
            && self
                .renders
                .get(id.0)
                .is_some_and(stops_at_relayout_boundary)
            && !self.measurement_on_path(id);
        // Without entries to drop, nothing below adds one for an unbounded
        // request.
        let passes_marked = needs_layout
            && propagate_layout
            && !bounded
            && self.layout_checks.is_empty()
            && self.render_measurements.get_mut().is_empty();
        while let Some(mut render) = current {
            let passed_from = render;
            if passes_marked {
                let Some(next) = self.pass_marked_ancestors(render, flags, &mut top) else {
                    break;
                };
                render = next;
            }
            let mut deferred_popup = false;
            let mut accessory = false;
            if needs_layout {
                self.render_measurements.get_mut().remove(&render);
                if check_child.is_none() {
                    self.layout_checks.remove(&render);
                } else if !self.record_check(render, check_child) && render != id {
                    check_child = None;
                }
                let node = self.render_live(render, "dirty propagation render must remain live");
                node.measured.set(false);
                if propagate_layout {
                    match node.object.kind() {
                        RenderKind::Positioned { .. } => {
                            deferred_popup = self.is_deferred_popup(render);
                        }
                        RenderKind::LayoutBuilder => {
                            accessory = self.is_accessory_layout_boundary(render);
                        }
                        _ => {}
                    }
                }
            }
            self.paint_marks += u64::from(needs_paint);
            let node = self.render_live_mut(render, "dirty propagation render must remain live");
            let was_marked =
                node.dirty.contains(flags) && (!needs_paint || node.subtree_needs_paint);
            node.dirty.insert(flags);
            // Every node that receives PAINT must lead the paint pass to it.
            // The ancestor walk in `propagate_subtree_paint` stops at the
            // first marked node, which can be a parked descendant under a
            // hidden branch, so mark each node here as the walk passes it.
            if needs_paint {
                node.subtree_needs_paint = true;
            }
            top = render;
            // Overlay placement lays this child out independently. Its
            // content cannot change the anchor stack's layout geometry.
            if deferred_popup {
                break;
            }
            let parent = node.parent;
            let viewport = propagate_layout && needs_layout && is_viewport_boundary(node);
            if accessory || viewport {
                // A zero-sized selection accessory, a painter's semantic regions
                // or an expanding viewport under tight constraints cannot
                // change parent geometry.
                let queued = !self.pending_layout_boundaries.insert(render);
                if passes_marked && viewport && was_marked && queued {
                    self.claim_marked_path(passed_from, render, flags);
                }
                break;
            }
            // This boundary is being laid out by itself. It finishes with its
            // mark cleared, and what changed for its parent is compared then;
            // nothing would clear a mark set above it.
            if needs_layout && propagate_layout && self.flushing_layout_boundary == Some(render) {
                break;
            }
            if bounded && self.is_relayout_boundary(render) {
                self.pending_layout_boundaries.insert(render);
                break;
            }
            if bounded && (render == id || check_child.is_some()) {
                check_child = Some(render);
            }
            current = parent.filter(|_| propagate_layout && needs_layout);
        }
        if needs_paint && let Some(parent) = self.renders.get(top.0).and_then(|node| node.parent) {
            self.propagate_subtree_paint(parent);
        }
        self.mark_render_semantics(id, SemanticsDirty::Node);
    }

    /// Follows `render` and its ancestors past every node that a layout
    /// request with `flags` would leave as it is, and returns the first one
    /// it may change or end at, or `None` past the last one. `top` becomes
    /// the last node passed.
    ///
    /// Building the content of a page sends one request per builder, each
    /// from below ancestors that are still marked while they are laid out.
    /// A builder whose ancestors were passed once ends the next request.
    fn pass_marked_ancestors(
        &mut self,
        mut render: RenderObjectId,
        flags: DirtyFlags,
        top: &mut RenderObjectId,
    ) -> Option<RenderObjectId> {
        let needs_paint = flags.contains(DirtyFlags::PAINT);
        let first = render;
        let mut node = self.renders.get(render.0)?;
        // The innermost running builder layout this request comes from.
        let mut innermost = None;
        loop {
            if !node.dirty.contains(flags) || (needs_paint && !node.subtree_needs_paint) {
                return Some(render);
            }
            if node.marked_path != 0
                && node.marked_path == self.marked_paths.get()
                && MARKED_PATH.contains(flags)
            {
                debug_assert!(self.ancestors_marked(render, flags));
                *top = render;
                if let Some(innermost) = innermost {
                    self.note_marked_builders(innermost, flags);
                }
                self.claim_marked_path(first, render, flags);
                return None;
            }
            let kind = node.object.kind();
            // An open popup or a viewport can end the request.
            if matches!(
                kind,
                RenderKind::Positioned { .. } | RenderKind::SliverViewport { .. }
            ) {
                return Some(render);
            }
            let parent = node
                .parent
                .and_then(|id| self.renders.get(id.0).map(|parent| (id, parent)));
            node.measured.set(false);
            self.paint_marks += u64::from(needs_paint);
            if matches!(kind, RenderKind::LayoutBuilder) {
                // So can an accessory, a builder in one of these.
                if parent.is_some_and(|(_, parent)| {
                    matches!(
                        parent.object.kind(),
                        RenderKind::TextField(_)
                            | RenderKind::Positioned { .. }
                            | RenderKind::CustomPaint { .. }
                    )
                }) {
                    return Some(render);
                }
                let layouts =
                    &self.builder_layouts[..innermost.unwrap_or(self.builder_layouts.len())];
                if let Some(index) = layouts.iter().rposition(|layout| layout.render == render) {
                    let marked = layouts[index].marked;
                    let innermost = *innermost.get_or_insert(index);
                    if marked.contains(flags) {
                        debug_assert!(self.ancestors_marked(render, flags));
                        *top = render;
                        self.note_marked_builders(innermost, flags);
                        return None;
                    }
                }
            }
            *top = render;
            match parent {
                Some(parent) if self.flushing_layout_boundary != Some(render) => {
                    (render, node) = parent;
                }
                _ => {
                    if let Some(innermost) = innermost {
                        self.note_marked_builders(innermost, flags);
                    }
                    self.claim_marked_path(first, render, flags);
                    return None;
                }
            }
        }
    }

    /// Lets a later request end at any node from `render` up to `top`, all of
    /// which one with `flags` just left as they were. It ended at `top`: the
    /// top of the tree, a node with such a claim, or a queued viewport.
    fn claim_marked_path(
        &mut self,
        mut render: RenderObjectId,
        top: RenderObjectId,
        flags: DirtyFlags,
    ) {
        let period = self.marked_paths.get();
        if period == 0 || !flags.contains(MARKED_PATH) {
            return;
        }
        loop {
            let node = self.render_live_mut(render, "passed ancestor must remain live");
            node.marked_path = period;
            match node.parent {
                Some(parent) if render != top => render = parent,
                _ => return,
            }
        }
    }

    /// Ends the claims of [`RenderNode::marked_path`] if `render`, which no
    /// longer leaves a layout request as it is, was part of one.
    pub(super) fn end_marked_path(&self, render: RenderObjectId) {
        if let Some(node) = self.renders.get(render.0) {
            self.end_marked_paths(node.marked_path);
        }
    }

    /// Ends every claim if those of `period`, read from a node, still hold.
    fn end_marked_paths(&self, period: u32) {
        if period != 0 && period == self.marked_paths.get() {
            self.start_marked_paths(period);
        }
    }

    /// Starts the period after `period`.
    pub(super) fn start_marked_paths(&self, period: u32) {
        self.marked_paths.set(period.checked_add(1).unwrap_or(1));
    }

    /// Records that everything above the running builder layouts up to
    /// `innermost` is marked with `flags`. It stays marked while they run:
    /// only a node's own layout, which ends after theirs, clears its mark.
    fn note_marked_builders(&mut self, innermost: usize, flags: DirtyFlags) {
        for layout in self.builder_layouts[..=innermost].iter_mut().rev() {
            if layout.marked.contains(flags) {
                break;
            }
            layout.marked.insert(flags);
        }
    }

    /// Whether every ancestor of `render` that a request with `flags` would
    /// reach has those marks.
    fn ancestors_marked(&self, mut render: RenderObjectId, flags: DirtyFlags) -> bool {
        loop {
            let node = self.render_live(render, "marked ancestor must remain live");
            if !node.dirty.contains(flags)
                || (flags.contains(DirtyFlags::PAINT) && !node.subtree_needs_paint)
            {
                return false;
            }
            if is_viewport_boundary(node) {
                return self.pending_layout_boundaries.contains(&render);
            }
            match node.parent {
                Some(parent) if self.flushing_layout_boundary != Some(render) => render = parent,
                _ => return true,
            }
        }
    }

    /// Requests a repaint of `id`'s own pictures. Paint invalidation goes
    /// through here or [`Self::mark_render_dirty`] so the ancestors learn of
    /// it; inserting [`DirtyFlags::PAINT`] directly would leave the picture
    /// stale, because paint skips subtrees not marked as needing it.
    pub(super) fn mark_render_paint(&mut self, id: RenderObjectId) {
        self.render_live_mut(id, "paint request render must remain live")
            .dirty
            .insert(DirtyFlags::PAINT);
        self.propagate_subtree_paint(id);
        // Paint follows every visual state change (focus, hover, press, a
        // caret or selection move, a new size), which is also what the
        // node's own semantics read.
        self.mark_render_semantics(id, SemanticsDirty::Node);
    }

    /// Records that `parent`'s child list went from `previous` to `current`.
    /// The parent and every semantic owner above it collect their child
    /// lists again, while a child that stayed in the list keeps its retained
    /// semantics: a sliver list scrolling one row in no longer re-collects
    /// every cached row. A child new to the list (a reused or moved render
    /// keeps no marks of its own) is collected whole.
    pub(super) fn mark_child_list_semantics(
        &mut self,
        parent: RenderObjectId,
        previous: &[RenderObjectId],
        current: &[RenderObjectId],
    ) {
        // Finding newcomers is quadratic; past this size the whole subtree
        // is collected again instead.
        const MAX_COMPARISONS: usize = 64 * 64;
        if previous.len().saturating_mul(current.len()) > MAX_COMPARISONS {
            self.mark_render_semantics(parent, SemanticsDirty::Subtree);
            return;
        }
        self.mark_render_semantics(parent, SemanticsDirty::Children);
        for &child in current {
            if !previous.contains(&child) {
                self.mark_render_semantics(child, SemanticsDirty::Subtree);
            }
        }
    }

    /// Records that `id`'s semantics need collecting again, at `scope`, and
    /// marks the path from the root. An ancestor marked since the last pass
    /// has marked ancestors too, so repeated requests cost O(1); an older
    /// mark, left on a subtree that pass consumed without visiting, vouches
    /// for nothing and the walk continues past it.
    ///
    /// Does nothing while no assistive technology listens: the pass that
    /// follows once one does collects the whole tree without reading marks.
    pub(super) fn mark_render_semantics(&mut self, id: RenderObjectId, scope: SemanticsDirty) {
        if !self.semantics_enabled
            && self.semantics_full_pass
            && self.tracked.semantics_debuggers.is_empty()
        {
            return;
        }
        if scope.own_bounds() {
            self.semantic_geometry_epoch += 1;
        }
        let Some(node) = self.renders.get_mut(id.0) else {
            return;
        };
        node.semantics_dirty = node.semantics_dirty.union(scope);
        node.subtree_needs_semantics = true;
        let pass = self.semantics_pass;
        node.semantics_mark_pass = pass;
        // Ancestors learn whether content below them changed, so a node
        // that only has moved descendants can keep its own retained text.
        let content = scope.is_content_scope();
        let is_editor =
            scope.own_content() && matches!(node.object.kind(), RenderKind::TextField(_));
        let geometry = scope.own_bounds();
        let mut current = node.parent;
        while let Some(render) = current {
            let Some(node) = self.renders.get_mut(render.0) else {
                break;
            };
            if node.subtree_needs_semantics
                && node.semantics_mark_pass == pass
                && (!content || node.semantics_dirty.has_descendant_content())
                && (!geometry || node.semantics_dirty.has_descendant_bounds())
            {
                break;
            }
            node.subtree_needs_semantics = true;
            node.semantics_mark_pass = pass;
            if content {
                node.semantics_dirty = node.semantics_dirty.with_descendant_content();
            }
            if geometry {
                node.semantics_dirty = node.semantics_dirty.union(SemanticsDirty::DescendantBounds);
            }
            current = node.parent;
        }
        if is_editor && self.semantics_enabled() {
            self.mark_merged_editor_semantics(id);
        }
        if scope.own_content()
            && !self.absorbed_semantics.is_empty()
            && let Some(owner) = self
                .element_for_render(id)
                .and_then(|element| self.absorbed_semantics.owner(element))
                .and_then(|owner| self.elements.get(owner.0))
                .map(|owner| owner.render)
        {
            self.mark_render_semantics(owner, SemanticsDirty::Subtree);
        }
    }

    /// Marks `id` and its ancestors as leading to a pending paint. An
    /// ancestor already marked has marked ancestors too, so the walk stops
    /// there and repeated requests cost O(1).
    pub(super) fn propagate_subtree_paint(&mut self, id: RenderObjectId) {
        let mut current = Some(id);
        while let Some(render) = current {
            let Some(node) = self.renders.get_mut(render.0) else {
                break;
            };
            if node.subtree_needs_paint {
                break;
            }
            node.subtree_needs_paint = true;
            self.paint_marks += 1;
            current = node.parent;
        }
    }
    /// Drains the isolated preview layout failures from the most recent layout.
    pub fn take_preview_layout_errors(
        &mut self,
    ) -> Vec<crate::widget_previews::PreviewLayoutError> {
        std::mem::take(&mut self.preview_layout_reports)
    }

    /// Whether an isolated failure is waiting for its next-frame card.
    #[doc(hidden)]
    pub fn has_pending_preview_error_cards(&self) -> bool {
        !self.pending_preview_error_cards.is_empty()
    }

    /// Reattempts failed previews on hot reload even when the descriptor is
    /// unchanged. Healthy previews and their controls keep their state.
    #[doc(hidden)]
    pub fn retry_failed_preview_layouts(&mut self) {
        self.pending_preview_error_cards.clear();
        let mut retries = Vec::new();
        for (_, element) in self.elements.iter_mut() {
            if let Some(state) = element.auxiliary_state.as_mut()
                && state.preview_layout_failure.take().is_some()
            {
                element.expire_layout_builder_child();
                retries.push(element.render);
            }
        }
        for render in retries {
            self.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
        }
    }

    fn prepare_preview_layout_builder(
        &mut self,
        id: RenderObjectId,
        constraints: Constraints,
    ) -> Result<(), TreeError> {
        let element = self.element_for_render(id);
        let policy = element
            .and_then(|id| self.elements.get(id.0))
            .and_then(|node| match node.widget.kind() {
                WidgetKind::LayoutBuilder { preview_layout, .. } => Some(*preview_layout),
                _ => None,
            })
            .unwrap_or_default();
        self.materialize_layout_builder(id, constraints)?;
        let Some(element) = element.filter(|_| policy == PreviewLayoutPolicy::Boundary) else {
            return Ok(());
        };
        let node = self.element_live(element, "preview layout boundary");
        if node
            .auxiliary_state
            .as_ref()
            .is_some_and(|state| state.preview_layout_failure.is_some())
        {
            return Ok(());
        }
        let Some(&child) = self
            .render_live(id, "preview layout boundary")
            .children
            .first()
        else {
            return Ok(());
        };
        let previous = std::mem::replace(&mut self.preview_layout_active, true);
        let result = self.layout_render(child, constraints);
        self.preview_layout_active = previous;
        let Err(error) = result else {
            return Ok(());
        };
        let report = crate::widget_previews::PreviewLayoutError {
            unconstrained: matches!(
                error.cause(),
                TreeError::UnboundedPreviewLayout { .. } | TreeError::UnboundedFlex { .. }
            ),
            original: error.to_string(),
        };
        let size = if constraints.is_width_bounded() && constraints.is_height_bounded() {
            constraints.biggest()
        } else {
            constraints.constrain(Size::new(400., 400.))
        };
        // Reconcile away the unlaid subtree before paint, hit-testing or
        // semantics. Like Flutter, the first frame uses a blank placeholder;
        // the diagnostic is mounted on the subsequent frame.
        let placeholder = Widget::from_kind(WidgetKind::Box {
            size,
            color: incular_core::Color::TRANSPARENT,
        });
        self.replace_layout_builder_child(element, placeholder)?;
        let node = self.element_live_mut(element, "preview layout boundary");
        node.auxiliary_state_mut().preview_layout_failure =
            Some(Box::new(crate::widget_previews::PreviewLayoutFailure {
                error: report.clone(),
                size,
            }));
        self.preview_layout_reports.push(report);
        self.pending_preview_error_cards.push(element);
        Ok(())
    }

    pub(super) fn layout_render(
        &mut self,
        id: RenderObjectId,
        constraints: Constraints,
    ) -> Result<(), TreeError> {
        with_recursive_tree_stack(|| self.layout_render_inner(id, constraints))
            .map_err(|error| self.explain_layout_error(id, constraints, error))
    }

    pub(super) fn layout_render_inner(
        &mut self,
        id: RenderObjectId,
        constraints: Constraints,
    ) -> Result<(), TreeError> {
        let _node_guard = self.guard_render(FramePhase::Layout, id, Some(constraints));
        if !self.layout_checks.is_empty() {
            self.validate_layout_inputs(id, constraints)?;
        }
        let node = self.render_live(id, "layout render must remain live");
        #[cfg(debug_assertions)]
        self.validate_parent_data_owner(id, node)?;
        let needs =
            node.dirty.contains(DirtyFlags::LAYOUT) || node.constraints != Some(constraints);
        #[cfg(debug_assertions)]
        let _profile = self.debug_profile_layouts.then(|| {
            tracing::trace_span!(
                "incular.render.layout",
                tree = self.tree_id,
                render = ?id,
                widget = self
                    .element_for_render(id)
                    .and_then(|element| self.elements.get(element.0))
                    .map_or("<unowned>", |element| element.widget.debug_type_name()),
                cached = !needs,
                constraints = ?constraints,
            )
            .entered()
        });
        if !needs {
            self.diagnostics.layout_cache_hits += 1;
            return Ok(());
        }
        #[cfg(feature = "devtools")]
        let trace = self
            .element_for_render(id)
            .and_then(|element| self.devtools_trace_begin_element(element, TracePhase::Layout));
        #[cfg(feature = "devtools")]
        let old_layout = self.deep_trace.as_ref().map(|_| {
            let render = self.render_live(id, "retained render must remain live");
            (render.constraints, render.size)
        });
        // A render object keeps its variant for as long as it lives.
        let (builder, advanced) = match self
            .render_live(id, "retained render must remain live")
            .object
            .kind()
        {
            RenderKind::LayoutBuilder => (true, false),
            RenderKind::ListWheelScrollView { .. }
            | RenderKind::ListWheelViewport { .. }
            | RenderKind::DraggableScrollableSheet { .. }
            | RenderKind::TwoDimensionalScrollView { .. }
            | RenderKind::TwoDimensionalViewport { .. } => (false, true),
            _ => (false, false),
        };
        // Ends this builder's entry on every way out of its layout.
        let outer_builders = self.builder_layouts.len();
        if builder {
            self.builder_layouts.push(BuilderLayout {
                render: id,
                marked: DirtyFlags::empty(),
            });
            let prepared = self.prepare_preview_layout_builder(id, constraints);
            if prepared.is_err() {
                self.builder_layouts.truncate(outer_builders);
                return prepared;
            }
        }
        if advanced {
            self.prepare_advanced_children(id, constraints)?;
        }
        // Layout behaviors take `&mut self`, so the child list is copied out
        // first; a leaf, a single child or a pair copies onto the stack, and
        // a longer list into a pooled buffer (one per nesting level). An
        // error return drops its buffer; the pool refills on demand.
        let single;
        let pair;
        let mut many = self.layout_child_lists.pop().unwrap_or_default();
        let previous = self.render_live(id, "retained render must remain live");
        let children = match previous.children.as_slice() {
            [] => &[][..],
            [child] => {
                single = [*child];
                &single[..]
            }
            [first, second] => {
                pair = [*first, *second];
                &pair[..]
            }
            children => {
                many.extend_from_slice(children);
                &many[..]
            }
        };
        let kind = previous.object.shared_kind();
        let geometry_before = (
            previous.size,
            self.node_content_transform(previous),
            previous.object.layers.has_box_semantic_clip(&kind),
            super::painting::children_hidden_by_empty_extent(previous),
        );
        let notify_editor_layout =
            matches!(kind.as_ref(), RenderKind::TextField(_)) && previous.constraints.is_some();
        let laid_out = self.layout_kind(id, &kind, children, constraints);
        if builder {
            self.builder_layouts.truncate(outer_builders);
        }
        let (size, offsets) = laid_out?;
        for (&child, offset) in children.iter().zip(offsets) {
            // The parent computes this placement after the child has completed
            // its own layout. Update the retained placement layer here rather
            // than waiting for a later child layout pass (which may not occur).
            let (layer, moved) =
                self.place_render(child, offset, "retained render must remain live");
            let cleared_precision = !self.precise_sliver_placements.is_empty()
                && self.precise_sliver_placements.remove(&child).is_some();
            if moved || cleared_precision {
                // Every semantic bound below the child moved with it.
                self.mark_render_semantics(child, SemanticsDirty::Bounds);
            }
            // Only a wheel, one of the advanced kinds, paints a row elsewhere.
            let paint_offset = if advanced {
                self.retained_paint_offset(child, offset)
            } else {
                offset
            };
            self.compositor
                .update_transform(layer, CoreTransform::translation(paint_offset));
        }
        many.clear();
        self.layout_child_lists.push(many);
        let node = self.render_live_mut(id, "retained render must remain live");
        node.size = size;
        node.constraints = Some(constraints);
        node.dirty.remove(DirtyFlags::LAYOUT);
        node.dirty.insert(DirtyFlags::PAINT);
        let (parent, layer, node_offset, marked_path) = (
            node.parent,
            node.object.layers.root,
            node.offset,
            node.marked_path,
        );
        let semantic_clip_active = node.object.layers.has_box_semantic_clip(&kind);
        let viewport_paint_visibility_changed =
            geometry_before.3 != super::painting::children_hidden_by_empty_extent(node);
        self.end_marked_paths(marked_path);
        if size != geometry_before.0 {
            self.invalidate_child_hit_index(parent);
        }
        if !self.layout_checks.is_empty() {
            self.layout_checks.remove(&id);
        }
        if !self.pending_layout_boundaries.is_empty() {
            self.pending_layout_boundaries.remove(&id);
        }
        self.propagate_subtree_paint(id);
        // A new size changes the node's bounds, which the geometry marks
        // below cover. Its role, text, state and actions do not read layout,
        // except a scroll view's reported extent.
        if matches!(
            kind.as_ref(),
            RenderKind::Scroll { .. } | RenderKind::SliverViewport { .. }
        ) {
            self.mark_render_semantics(id, SemanticsDirty::Node);
            // The first drag can arrive before a compositor tick. Its
            // glow must already know the just-laid-out viewport size.
            if let Some(element) = self.element_for_render(id)
                && let Some(indicator) = self.scroll_overscroll_indicator(element)
            {
                indicator.set_viewport(size);
            }
        }
        if matches!(kind.as_ref(), RenderKind::TwoDimensionalScrollView { .. }) {
            self.mark_render_semantics(id, SemanticsDirty::Node);
            if let Some(element) = self.element_for_render(id) {
                for indicator in self.grid_overscroll_indicators(element) {
                    indicator.set_viewport(size);
                }
            }
        }
        let precise = (!self.precise_sliver_placements.is_empty())
            .then(|| self.render_live(id, "retained render must remain live"))
            .and_then(|node| self.precise_sliver_placement(id, node));
        let placement = precise.unwrap_or_else(|| {
            CoreTransform::translation(self.retained_paint_offset(id, node_offset))
        });
        self.compositor.update_transform(layer, placement);
        // Static affine wrappers, clips, and geometry-sensitive effect layers
        // receive their initial retained geometry during layout. Later
        // controller changes are handled by `update_compositor`.
        let transform = self.content_transform(id);
        // A layout that leaves the size and the content transform as they
        // were moves no semantic bound: children that moved were marked
        // above, and whoever places this node marks it. A new size changes
        // this node's bounds alone; a new content transform moves everything
        // below it.
        if viewport_paint_visibility_changed && let Some(element) = self.element_for_render(id) {
            self.sync_render_children(element);
        }
        // A sliver viewport's cache window decides which children exist, so a
        // new size can add or remove semantic nodes. A single-child scroll
        // view keeps its children; only their clip-derived hidden flags and
        // bounds move, which the bounds pass recomputes.
        let scroll_semantics_window_changed =
            size != geometry_before.0 && matches!(kind.as_ref(), RenderKind::SliverViewport { .. });
        let scroll_clip_window_changed = size != geometry_before.0
            && matches!(
                kind.as_ref(),
                RenderKind::Scroll { clip_behavior, .. }
                    if *clip_behavior != incular_config::Clip::None
            );
        if semantic_clip_active != geometry_before.2
            || (semantic_clip_active && size != geometry_before.0)
            || scroll_semantics_window_changed
            || viewport_paint_visibility_changed
        {
            // Descendants can enter or leave the accessibility clip even
            // when their own layout size and offset remain unchanged.
            self.mark_render_semantics(id, SemanticsDirty::Subtree);
        } else if matches!(kind.as_ref(), RenderKind::FittedBox { .. })
            && self.fitted_content_is_attached(id)
                != transform.and_then(CoreTransform::inverse).is_some()
        {
            // Becoming singular removes semantic descendants, not just
            // their geometry. Restoring area must republish the subtree.
            self.mark_render_semantics(id, SemanticsDirty::Subtree);
            if let Some(element) = self.element_for_render(id) {
                self.sync_render_children(element);
            }
        } else if transform != geometry_before.1 || scroll_clip_window_changed {
            self.mark_render_semantics(id, SemanticsDirty::Bounds);
        } else if size != geometry_before.0 {
            self.mark_render_semantics(id, SemanticsDirty::OwnBounds);
        }
        if matches!(
            kind.as_ref(),
            RenderKind::Scroll { .. } | RenderKind::SliverViewport { .. }
        ) {
            let shader_stretch = self.element_for_render(id).and_then(|element| {
                self.scroll_overscroll_indicator(element)
                    .and_then(|indicator| indicator.shader_stretch())
                    .filter(|_| !self.animation_muted(element))
            });
            if let Some(node) = self.renders.get_mut(id.0) {
                node.object.layers.update_scroll_stretch(
                    &mut self.compositor,
                    size,
                    shader_stretch,
                );
            }
        }
        let object = &self
            .renders
            .get(id.0)
            .expect("render verified live above")
            .object;
        let content_moved = object.layers.update_layout_geometry(
            &mut self.compositor,
            object.kind(),
            size,
            transform,
        );
        let sliver_scroll_moved = if let RenderKind::SliverViewport { config } = object.kind()
            && let Some(content) = object.layers.content()
        {
            // Layout may publish a new extent or correct the controller
            // offset after the compositor tick. Reversed viewports also
            // use the current mirror origin. Update
            // the layer in this frame as well as on compositor-only scrolls.
            let translation = CoreTransform::translation(sliver_scroll_translation(config));
            let stretch = self.element_for_render(id).and_then(|element| {
                self.scroll_overscroll_indicator(element)
                    .filter(|_| !self.animation_muted(element))
                    .and_then(|indicator| indicator.stretch_transform(size))
            });
            self.compositor.update_transform(
                content,
                stretch.map_or(translation, |stretch| stretch.then(translation)),
            )
        } else {
            false
        };
        if let RenderKind::Scroll {
            controller,
            axis,
            reverse,
            ..
        } = object.kind()
        {
            let translation = scroll_translation(controller, *axis, *reverse);
            self.sync_single_child_scroll_clip(id, translation);
        }
        if content_moved {
            // A child laid out before this node (as its own boundary, or
            // while checking this node's inputs) already changed the
            // transform that was read above.
            self.mark_render_semantics(id, SemanticsDirty::Bounds);
        }
        if sliver_scroll_moved {
            // Updating placement in layout can leave the compositor tick
            // with no change to observe. Cached descendants still moved.
            self.diagnostics.scroll_offset_updates += 1;
            self.mark_render_semantics(id, SemanticsDirty::Bounds.union(SemanticsDirty::Node));
        }
        if matches!(kind.as_ref(), RenderKind::FittedBox { .. }) {
            self.sync_fitted_clip(id);
        }
        if let RenderKind::ListWheelScrollView { config } | RenderKind::ListWheelViewport { config } =
            kind.as_ref()
            && config.clip_behavior() != Clip::None
            && let Some(node) = self.renders.get(id.0)
        {
            let overflow = node.wheel_state().is_some_and(|state| {
                state
                    .signed_layout
                    .as_ref()
                    .is_some_and(|layout| !layout.children.is_empty())
                    || state
                        .layout
                        .as_ref()
                        .is_some_and(|layout| config.clips_layout(layout))
            });
            node.object.layers.apply_overflow_clip_with_coverage(
                &mut self.compositor,
                size,
                config.clip_behavior(),
                overflow,
            );
        }
        if let RenderKind::TwoDimensionalScrollView { config }
        | RenderKind::TwoDimensionalViewport { config } = kind.as_ref()
            && let Some(node) = self.renders.get(id.0)
        {
            let overflow = node
                .two_dimensional_state()
                .and_then(|state| state.layout.as_ref())
                .is_some_and(|layout| layout.has_visual_overflow && !layout.children.is_empty());
            node.object.layers.set_layout_overflow(overflow);
            node.object.layers.apply_overflow_clip_with_coverage(
                &mut self.compositor,
                size,
                config.clip_behavior(),
                overflow,
            );
        }
        // EditableText includes Flutter's SizeChangedLayoutNotifier around
        // its retained render editor. Use the real committed size, and do
        // not add a proxy render or change the field's focus identity.
        if notify_editor_layout
            && geometry_before.0 != size
            && let Some(element) = self
                .element_for_render(id)
                .and_then(|id| self.elements.get(id.0))
        {
            let context = BuildContext::new(&element.build_context);
            crate::NotificationDispatcher::of(&context)
                .dispatch(&crate::SizeChangedLayoutNotification);
        }
        self.diagnostics.layouts += 1;
        #[cfg(feature = "devtools")]
        if let Some(element) = self.element_for_render(id)
            && let Some(element) = self.elements.get_mut(element.0)
        {
            element.dev.layouts += 1;
            if let Some((old_constraints, old_size)) = old_layout
                && (old_constraints != Some(constraints) || old_size != size)
            {
                if old_constraints != Some(constraints) {
                    element
                        .dev
                        .layout_reason
                        .get_or_insert_with(|| "incoming constraints changed".into());
                }
                element
                    .dev
                    .paint_reason
                    .get_or_insert_with(|| "layout result invalidated paint".into());
                const MAX_LAYOUT_HISTORY: usize = 64;
                if element.dev.layout_history.len() == MAX_LAYOUT_HISTORY {
                    element.dev.layout_history.remove(0);
                }
                element.dev.layout_history.push(LayoutHistoryRecord {
                    sequence: element.dev.layouts,
                    old_constraints,
                    new_constraints: constraints,
                    old_size,
                    new_size: size,
                    cause: element
                        .dev
                        .last_cause
                        .as_ref()
                        .map(InvalidationCause::summary),
                });
            }
        }
        #[cfg(feature = "devtools")]
        self.devtools_trace_end(trace);
        Ok(())
    }
}

fn grid_unbounded_message(constraints: Constraints) -> String {
    let axes = match (
        constraints.max_width().is_finite(),
        constraints.max_height().is_finite(),
    ) {
        (false, false) => "width and height",
        (false, true) => "width",
        (true, false) => "height",
        (true, true) => unreachable!("both bounds are finite"),
    };
    format!("TwoDimensionalViewport received unbounded {axes}; both axes must be bounded.")
}

fn bounded_grid_size(constraints: Constraints) -> Option<Size> {
    let width = constraints.max_width();
    let height = constraints.max_height();
    (width.is_finite() && height.is_finite()).then(|| Size::new(width, height))
}

fn advanced_viewport_size(constraints: Constraints) -> Size {
    let width = if constraints.max_width().is_finite() {
        constraints.max_width()
    } else {
        constraints.min_width()
    };
    let height = if constraints.max_height().is_finite() {
        constraints.max_height()
    } else {
        constraints.min_height()
    };
    constraints.constrain(Size::new(width, height))
}

/// The aligned box has a fixed outer size under these constraints.
/// Unless aligned to the physical origin it still has to place its child.
fn fixed_alignment(node: &RenderNode) -> Option<Alignment> {
    let bounds = node.constraints?;
    match node.object.kind() {
        RenderKind::SizedOverflow { alignment, .. } => Some(*alignment),
        RenderKind::Align {
            alignment,
            width_factor: None,
            height_factor: None,
        }
        | RenderKind::Overflow {
            alignment,
            fit: OverflowBoxFit::Max,
            ..
        } if bounds.is_width_bounded() && bounds.is_height_bounded() => Some(*alignment),
        _ => None,
    }
}

enum ChildLayoutUse {
    Geometry,
    Baselines,
    Paint,
    Ignored,
}

/// Mirror layout/behavior for built-ins with a known child contract.
/// Unknown delegates, parent data and size-dependent placement stay on
/// the ordinary path. Re-evaluate on flush rather than caching an edge
/// across reconciliation or reparenting.
fn child_layout_use(parent: &RenderNode) -> ChildLayoutUse {
    match parent.object.kind() {
        RenderKind::CustomLayout {
            delegate: crate::custom_layout::CustomLayoutDelegate::Flow(_),
        } => ChildLayoutUse::Paint,
        RenderKind::Visibility {
            visible: false,
            maintain_size: false,
            skip_hidden_measure: false,
            ..
        } => ChildLayoutUse::Ignored,
        _ if fixed_alignment(parent) == Some(Alignment::TOP_LEFT) => ChildLayoutUse::Baselines,
        _ => ChildLayoutUse::Geometry,
    }
}

/// What a parent reads from a laid-out child under unchanged constraints.
fn parent_visible_layout(node: &RenderNode) -> (Size, (Option<f32>, Option<f32>)) {
    use incular_text::TextBaseline::{Alphabetic, Ideographic};
    (
        node.size,
        (
            node.selected_baseline(Alphabetic),
            node.selected_baseline(Ideographic),
        ),
    )
}

/// Whether a layout request from `node` may stop at the nearest relayout
/// boundary at or above it, as every request does in Flutter.
///
/// Any ancestor kind may lie on the way: the boundary keeps its size, and its
/// ancestors do no layout-time work that depends on what changed below it.
/// The request's origin is what is limited, to leaves (box, shape, custom
/// paint, text or image) and to layouts that shape only their own subtree,
/// whether their configuration or their child list changed. Parent data such
/// as `Positioned` or `Flexible` is read by the parent, and builders, stacks
/// and overlay hosts do layout-time work for other subtrees, so requests
/// from those still report to their parents.
fn stops_at_relayout_boundary(node: &RenderNode) -> bool {
    let kind = node.object.kind();
    if node.children.is_empty()
        && matches!(
            kind,
            RenderKind::Box { .. }
                | RenderKind::Shape { .. }
                | RenderKind::CustomPaint { .. }
                | RenderKind::Text { .. }
                | RenderKind::Image { .. }
        )
    {
        return true;
    }
    matches!(
        kind,
        RenderKind::CustomLayout {
            delegate: crate::custom_layout::CustomLayoutDelegate::RenderBox(_)
        } | RenderKind::Flex { .. }
            | RenderKind::Wrap { .. }
            | RenderKind::ListBody { .. }
            | RenderKind::AspectRatio { .. }
            | RenderKind::Fractional { .. }
            | RenderKind::Baseline { .. }
            | RenderKind::Limited { .. }
            | RenderKind::FittedBox { .. }
            | RenderKind::Translate { .. }
            | RenderKind::Transform { .. }
            | RenderKind::InlineScale { .. }
            | RenderKind::Scale { .. }
            | RenderKind::Rotation { .. }
            | RenderKind::ClipPath { .. }
            | RenderKind::Padding { .. }
            | RenderKind::Constrained { .. }
            | RenderKind::Align { .. }
            | RenderKind::Colored { .. }
            | RenderKind::CustomPaint { .. }
            | RenderKind::Decorated { .. }
            | RenderKind::ClipRect { .. }
            | RenderKind::ClipRRect { .. }
            | RenderKind::ClipOval { .. }
            | RenderKind::Opacity { .. }
            | RenderKind::RepaintBoundary
    )
}

/// The spaces that render objects place their children in, as far as the world
/// transforms of one pass have needed them. `None` is below a projection.
pub(super) struct ContentWorlds {
    known: FastHashMap<RenderObjectId, Option<CoreTransform>>,
    path: Vec<RenderObjectId>,
}

impl ContentWorlds {
    pub(super) fn new() -> Self {
        Self {
            known: FastHashMap::default(),
            // As deep as most pages are, so that it does not grow.
            path: Vec::with_capacity(64),
        }
    }
}

fn edge_has_projective_paint(
    parent: &RenderNode,
    child: RenderObjectId,
    include_wheels: bool,
) -> bool {
    matches!(
        parent.object.kind(),
        RenderKind::Transform {
            projection: Some(_),
            ..
        }
    ) || (include_wheels
        && parent
            .wheel_state()
            .is_some_and(|wheel| wheel.front_facing_children.contains(&child)))
}
