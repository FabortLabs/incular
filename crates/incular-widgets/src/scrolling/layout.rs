use super::sliver_descriptors::CrossAxisGroupRenderSliver;
use super::sliver_fade::AnimatedOpacityRenderSliver;
use super::*;
use incular_core::compact_sort::CompactSort as _;
use incular_core::finite_non_negative;
use incular_scroll::FixedExtentSliverMetrics;
use std::any::Any;

pub(super) struct BoxRenderSliver {
    pub(super) child: Widget,
    pub(super) extent: Cell<f32>,
    pub(super) explicit_extent: bool,
    pub(super) pinned: bool,
}

/// Geometry shared by the pinned persistent-header variants.
///
/// A pinned header has a normal scroll extent, but its paint extent continues
/// at the leading edge after its layout extent has collapsed.  Keeping that
/// distinction in the sliver geometry is what lets the viewport compute the
/// same obstruction/overlap values as Flutter's persistent-header render
/// objects instead of relying only on a post-layout position adjustment.
fn pinned_geometry(
    constraints: SliverConstraints,
    scroll_extent: f32,
    child_extent: f32,
    min_extent: f32,
) -> SliverGeometry {
    let scroll_extent = scroll_extent.max(0.);
    let child_extent = child_extent.max(0.);
    let effective_remaining_paint_extent =
        (constraints.remaining_paint_extent - constraints.overlap).max(0.);
    let paint_extent = child_extent.min(effective_remaining_paint_extent);
    let layout_extent =
        (scroll_extent - constraints.scroll_offset).clamp(0., effective_remaining_paint_extent);
    let cache_extent = if layout_extent > 0. {
        (-constraints.cache_origin + layout_extent).max(0.)
    } else {
        layout_extent
    };
    SliverGeometry {
        scroll_extent,
        paint_extent,
        layout_extent,
        max_paint_extent: scroll_extent,
        max_scroll_obstruction_extent: finite_non_negative(min_extent),
        hit_test_extent: paint_extent,
        paint_origin: constraints.overlap,
        cache_extent,
        visible: paint_extent > 0.,
        has_visual_overflow: true,
        scroll_offset_correction: None,
    }
}

/// Flutter's `RenderSliver.calculateCacheOffset`: the part of `[from, to]`
/// that lies inside the cache window, clamped to the remaining cache extent.
fn calculate_cache_offset(constraints: SliverConstraints, from: f32, to: f32) -> f32 {
    let start = constraints.scroll_offset + constraints.cache_origin;
    let end = constraints.scroll_offset + constraints.remaining_cache_extent;
    let clamp = |value: f32| value.max(start).min(end);
    (clamp(to) - clamp(from))
        .max(0.)
        .min(constraints.remaining_cache_extent)
}

impl BoxRenderSliver {
    pub(super) fn new(child: Widget) -> Self {
        Self {
            child,
            extent: Cell::new(DEFAULT_LAZY_ITEM_EXTENT),
            explicit_extent: false,
            pinned: false,
        }
    }

    pub(super) fn pinned(child: Widget) -> Self {
        Self {
            pinned: true,
            ..Self::new(sliver_header_semantic_parent(child))
        }
    }
}

/// Keeps the routing tags on a stable parent rather than rewriting a
/// header's spoken child when its paint first outlives its layout extent.
pub(super) fn sliver_header_semantic_parent(child: Widget) -> Widget {
    crate::Semantics::new(child)
        .container(true)
        .explicit_child_nodes(true)
        .into()
}

impl RenderSliver for BoxRenderSliver {
    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let extent = self.extent.get().max(0.);
        let geometry = if self.pinned {
            // Flutter's PinnedHeaderSliver reports cacheExtent from the
            // child extent, not from the pinned persistent-header formula.
            let mut geometry = pinned_geometry(constraints, extent, extent, extent);
            geometry.cache_extent = calculate_cache_offset(constraints, 0., extent);
            geometry
        } else {
            SliverGeometry::from_scroll_extent(constraints, extent)
        };
        SliverLayout {
            geometry,
            children: vec![SliverChildLayout {
                id: SliverChildId(0),
                widget: self
                    .child
                    .clone()
                    .with_sliver_scroll_exclusion(self.pinned && geometry.layout_extent < extent),
                semantic_index: None,
                offset: 0.,
                cross_offset: 0.,
                constraints: sliver_child_constraints(
                    constraints.axis,
                    constraints.cross_axis_extent,
                    None,
                ),
                extent,
                placement: if self.pinned {
                    SliverChildPlacement::Pinned
                } else {
                    SliverChildPlacement::Flow
                },
            }],
            absorbed_overlap: (geometry.paint_extent - geometry.layout_extent).max(0.),
        }
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        if child.0 != 0 || !extent.is_finite() || extent < 0. {
            return false;
        }
        let extent = extent.max(0.);
        if (self.extent.get() - extent).abs() <= f32::EPSILON {
            return false;
        }
        self.extent.set(extent);
        true
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

pub(super) fn fill_viewport_extent(available: f32, fallback: f32) -> f32 {
    if available.is_finite() {
        available.max(0.)
    } else {
        fallback
    }
}

pub(super) fn set_cached_keep_alive(
    widgets: &mut FastHashMap<usize, Widget>,
    index: usize,
    source: SliverKeepAliveSource,
    keep_alive: bool,
) -> bool {
    let Some(widget) = widgets.get_mut(&index) else {
        return false;
    };
    let old = match source {
        SliverKeepAliveSource::Explicit => widget.explicit_keep_alive_request(),
        SliverKeepAliveSource::Focus => widget.focus_keep_alive_request(),
        SliverKeepAliveSource::Automatic => widget.automatic_keep_alive_request(),
    };
    if old == keep_alive {
        return false;
    }
    *widget = match source {
        SliverKeepAliveSource::Explicit => widget.clone().with_keep_alive_request(keep_alive),
        SliverKeepAliveSource::Focus => widget.clone().with_focus_keep_alive_request(keep_alive),
        SliverKeepAliveSource::Automatic => {
            widget.clone().with_automatic_keep_alive_request(keep_alive)
        }
    };
    // Enabling explicit retention on a mounted row only changes what
    // happens when it next leaves the cache. Withdrawing it may need a
    // layout now to collect a parked row.
    source != SliverKeepAliveSource::Explicit || !keep_alive
}

/// Separates the live cache range from explicitly retained children. The
/// ordinary case allocates no parking buffer.
pub(super) fn retain_fixed_cache(
    widgets: &mut FastHashMap<usize, Widget>,
    range: &std::ops::Range<usize>,
    count: usize,
) -> Vec<usize> {
    let mut parked = Vec::new();
    widgets.retain(|index, widget| {
        if range.contains(index) {
            true
        } else if *index < count && widget.keep_alive_request() {
            parked.push(*index);
            true
        } else {
            false
        }
    });
    parked.sort_unstable();
    parked
}

pub(super) fn fixed_cache_slots(
    range: std::ops::Range<usize>,
    parked: &[usize],
) -> impl Iterator<Item = (usize, SliverChildPlacement)> + '_ {
    let split = parked.partition_point(|index| *index < range.start);
    // Preserve logical order on both sides of the active range.
    parked[..split]
        .iter()
        .map(|index| (*index, SliverChildPlacement::Parked))
        .chain(range.map(|index| (index, SliverChildPlacement::Flow)))
        .chain(
            parked[split..]
                .iter()
                .map(|index| (*index, SliverChildPlacement::Parked)),
        )
}

fn fixed_extent_geometry(
    constraints: SliverConstraints,
    total: f32,
    metrics: &FixedExtentSliverMetrics,
    range: &std::ops::Range<usize>,
    leading_padding: f32,
) -> SliverGeometry {
    let mut geometry = SliverGeometry::from_scroll_extent(constraints, total);
    let paint_end =
        constraints.scroll_offset + constraints.remaining_paint_extent - leading_padding;
    // Like Flutter's fixed-extent adaptor, keep the viewport clip when the
    // last laid-out child reaches the paint boundary exactly.
    if !range.is_empty() && paint_end.is_finite() {
        geometry.has_visual_overflow |= range.end > metrics.max_child_index(f64::from(paint_end));
    }
    geometry
}

/// The laid-out box used by a prototype extent list. Local ID zero is
/// reserved for the non-indexed box; list rows occupy IDs starting at one.
pub(super) struct PrototypeExtent {
    widget: Widget,
    measured: Option<f32>,
}

impl PrototypeExtent {
    pub(super) const ID: SliverChildId = SliverChildId(0);

    pub(super) fn new(widget: Widget) -> Self {
        // The prototype is not a sibling in the row delegate's key scope.
        // Keep its real key inside a static, constraint-transparent box so
        // local row keys do not conflict and global keys still get validated.
        let widget = if widget.key().is_some() {
            crate::ConstrainedBox::new(Constraints::unbounded(), widget).into()
        } else {
            widget
        };
        Self {
            widget,
            measured: None,
        }
    }

    pub(super) fn extent(&self, axis: Axis) -> f32 {
        self.measured.unwrap_or_else(|| {
            widget_main_extent_hint(&self.widget, axis).unwrap_or(DEFAULT_LAZY_ITEM_EXTENT)
        })
    }

    pub(super) fn is_measured(&self) -> bool {
        self.measured.is_some()
    }

    pub(super) fn record(&mut self, extent: f32) -> bool {
        let next = Some(finite_non_negative(extent));
        std::mem::replace(&mut self.measured, next) != next
    }

    pub(super) fn child(&self, constraints: SliverConstraints) -> SliverChildLayout {
        SliverChildLayout {
            id: Self::ID,
            widget: self.widget.clone(),
            semantic_index: None,
            offset: 0.,
            cross_offset: 0.,
            constraints: sliver_child_constraints(
                constraints.axis,
                constraints.cross_axis_extent,
                None,
            ),
            extent: self.extent(constraints.axis),
            placement: SliverChildPlacement::MeasureOnly,
        }
    }
}

/// Rebuild the last cache once when a ListView replaces its delegate.
#[derive(Default)]
pub(super) struct RequiredListCacheWindow {
    last: std::ops::Range<usize>,
    pending: std::ops::Range<usize>,
}

impl RequiredListCacheWindow {
    fn adopt(&mut self, retained: &Self) {
        self.pending = retained.last.clone();
    }

    fn rebuild(&mut self, builder: &LazyBoxBuilder, widgets: &mut FastHashMap<usize, Widget>) {
        // The new delegate runs the previous cached builders before
        // layout discards rows outside the updated scroll window.
        for index in std::mem::take(&mut self.pending) {
            widgets
                .entry(index)
                .or_insert_with(|| builder.required(index));
        }
    }
}

pub(super) struct FixedExtentRenderSliver {
    pub(super) item_count: usize,
    pub(super) item_extent: f32,
    pub(super) estimate_scroll_extent: Option<FixedSliverExtentEstimate>,
    /// Any successful index proves the contiguous list extends through it.
    pub(super) open_end_lower_bound: Option<usize>,
    dimensions: Option<incular_scroll::SliverLayoutDimensions>,
    pub(super) prototype: Option<PrototypeExtent>,
    pub(super) builder: LazyBoxBuilder,
    pub(super) widgets: FastHashMap<usize, Widget>,
    pub(super) find_child_index: Option<ListIndexLookup>,
    pub(super) required_cache_window: Option<RequiredListCacheWindow>,
    last_cache_range: std::ops::Range<usize>,
}

impl FixedExtentRenderSliver {
    pub(super) fn from_builder(
        item_count: usize,
        item_extent: f32,
        builder: LazyBoxBuilder,
    ) -> Self {
        Self {
            item_count,
            item_extent: finite_non_negative(item_extent),
            estimate_scroll_extent: None,
            open_end_lower_bound: None,
            dimensions: None,
            prototype: None,
            builder,
            widgets: FastHashMap::default(),
            find_child_index: None,
            required_cache_window: None,
            last_cache_range: 0..0,
        }
    }

    pub(super) fn from_prototype_builder(
        item_count: usize,
        prototype: Widget,
        builder: LazyBoxBuilder,
    ) -> Self {
        let mut sliver = Self::from_builder(item_count, 0., builder);
        sliver.prototype = Some(PrototypeExtent::new(prototype));
        sliver
    }

    fn child_widget(&mut self, index: usize) -> Widget {
        self.widgets
            .entry(index)
            .or_insert_with(|| self.builder.required(index))
            .clone()
    }

    fn leading_gap_correction(
        &mut self,
        range: &std::ops::Range<usize>,
        metrics: FixedExtentSliverMetrics,
    ) -> Option<f32> {
        let anchor = self.last_cache_range.start;
        if self.last_cache_range.is_empty()
            || range.start >= anchor
            || !range.contains(&anchor)
            || !matches!(self.builder, LazyBoxBuilder::Nullable(_))
        {
            return None;
        }
        // A retained initial child splits prepend from append. Flutter
        // attempts indices before that child in reverse order; a missing
        // leading child corrects the scroll offset rather than declaring
        // the whole list ended. Don't assume the saved anchor still builds
        // after replacing the delegate.
        if self
            .builder
            .materialize_until_end(anchor..anchor + 1, &mut self.widgets)
            .is_some()
        {
            return None;
        }
        for index in (range.start..anchor).rev() {
            if self
                .builder
                .materialize_until_end(index..index + 1, &mut self.widgets)
                .is_some()
            {
                // An absent slot at zero must still make progress.
                let correction = metrics.index_to_layout_offset(index.max(1)) as f32;
                return (correction.is_finite() && correction > 0.).then_some(correction);
            }
        }
        None
    }
}

impl RenderSliver for FixedExtentRenderSliver {
    fn item_extents(&mut self) -> Option<&mut dyn super::SliverItemExtents> {
        Some(self)
    }

    fn mounts_prepended_children_in_reverse(&self) -> bool {
        true
    }

    fn update_child_retention(
        &mut self,
        child: SliverChildId,
        grid_tile: Option<usize>,
        source: super::SliverKeepAliveSource,
        keep_alive: bool,
    ) -> bool {
        grid_tile.is_none()
            && child.item_index().is_some_and(|index| {
                set_cached_keep_alive(&mut self.widgets, index, source, keep_alive)
            })
    }

    fn has_open_trailing_extent(&self) -> bool {
        self.open_end_lower_bound.is_some()
    }

    fn child_count(&self) -> Option<usize> {
        self.open_end_lower_bound
            .is_none()
            .then_some(self.item_count)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        child == PrototypeExtent::ID
            && self
                .prototype
                .as_mut()
                .is_some_and(|prototype| prototype.record(extent))
    }

    fn layout_dimensions(&self) -> Option<incular_scroll::SliverLayoutDimensions> {
        self.dimensions
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        self.dimensions = Some(constraints.layout_dimensions());
        if let Some(window) = &mut self.required_cache_window {
            window.rebuild(&self.builder, &mut self.widgets);
        }
        let item_extent = self
            .prototype
            .as_ref()
            .map_or(self.item_extent, |p| p.extent(constraints.axis));
        let cache_start = (constraints.scroll_offset + constraints.cache_origin).max(0.);
        let cache_end = (cache_start + constraints.remaining_cache_extent).max(cache_start);
        let (metrics, range) = loop {
            let metrics = FixedExtentSliverMetrics::new(self.item_count, f64::from(item_extent));
            let range = if self.prototype.as_ref().is_some_and(|p| !p.is_measured()) {
                0..0
            } else {
                metrics.cache_range_with_exact_edges(cache_start, cache_end, || {
                    let start = (f64::from(constraints.scroll_offset)
                        + f64::from(constraints.cache_origin))
                    .max(0.);
                    let end = (start + f64::from(constraints.remaining_cache_extent)).max(start);
                    (start, end)
                })
            };
            if let Some(correction) = self.leading_gap_correction(&range, metrics) {
                return SliverLayout::empty(SliverGeometry {
                    scroll_offset_correction: Some(correction),
                    ..SliverGeometry::ZERO
                });
            }
            if let Some(end) = self
                .builder
                .materialize_until_end(range.clone(), &mut self.widgets)
            {
                self.item_count = match self.open_end_lower_bound.take() {
                    Some(known) if end == range.start => {
                        self.builder
                            .resolve_contiguous_end(known.min(end), end, &mut self.widgets)
                    }
                    _ => end,
                };
            } else {
                if let Some(known) = self.open_end_lower_bound.as_mut()
                    && !range.is_empty()
                {
                    *known = (*known).max(range.end);
                }
                break (metrics, range);
            }
        };
        let total = self.estimate_scroll_extent.as_ref().map_or_else(
            || metrics.max_scroll_extent(),
            |estimate| {
                let extent = estimate(metrics);
                debug_assert!(
                    metrics.accepts_estimated_scroll_extent(extent),
                    "estimated scroll extent {extent} is not an even multiple of its itemExtent {item_extent}",
                );
                if extent.is_finite() && extent >= 0. {
                    extent
                } else {
                    metrics.max_scroll_extent()
                }
            },
        );
        let total = total.min(f64::from(f32::MAX)) as f32;
        let geometry = fixed_extent_geometry(constraints, total, &metrics, &range, 0.);
        if let Some(window) = &mut self.required_cache_window {
            window.last = range.clone();
        }
        self.last_cache_range = range.clone();
        let parked = retain_fixed_cache(&mut self.widgets, &range, self.item_count);
        let mut children: Vec<_> = fixed_cache_slots(range, &parked)
            .map(|(index, placement)| {
                let widget = self.child_widget(index);
                SliverChildLayout {
                    id: SliverChildId::list_item(index),
                    widget,
                    semantic_index: Some(index),
                    offset: metrics.index_to_layout_offset(index),
                    cross_offset: 0.,
                    constraints: sliver_child_constraints(
                        constraints.axis,
                        constraints.cross_axis_extent,
                        Some(item_extent),
                    ),
                    extent: item_extent,
                    placement,
                }
            })
            .collect();
        if let Some(prototype) = &self.prototype {
            children.push(prototype.child(constraints));
        }
        SliverLayout {
            geometry,
            children,
            absorbed_overlap: 0.,
        }
    }
}

/// Exact prefix of callback-driven extents for one set of live dimensions.
/// An arbitrary extent callback needs a prefix scan to locate an offset,
/// but only the rows through the cache end are queried.
pub(super) struct LayoutExtentPrefix {
    extent_for_layout: ExtentForLayout,
    dimensions: Option<incular_scroll::SliverLayoutDimensions>,
    pub(super) prefix: Vec<f64>,
    complete: bool,
}

impl LayoutExtentPrefix {
    pub(super) fn new(extent_for_layout: ExtentForLayout) -> Self {
        Self {
            extent_for_layout,
            dimensions: None,
            prefix: vec![0.],
            complete: false,
        }
    }

    pub(super) fn invalidate(&mut self) {
        self.dimensions = None;
    }

    pub(super) fn child_count(&self, item_count: usize) -> usize {
        if self.complete {
            self.prefix.len() - 1
        } else {
            item_count
        }
    }

    fn truncate_at(&mut self, exclusive_end: usize) {
        self.prefix.truncate(exclusive_end + 1);
        self.complete = true;
    }

    pub(super) fn edge(&self, index: usize) -> f32 {
        self.prefix[index].min(f64::from(f32::MAX)) as f32
    }

    /// Queries the next extents while `wanted` asks for more, given the
    /// number of known items and the trailing edge of the last one.
    pub(super) fn extend_while(
        &mut self,
        item_count: usize,
        constraints: SliverConstraints,
        wanted: impl Fn(usize, f64) -> bool,
    ) {
        let dimensions = constraints.layout_dimensions();
        if self.dimensions != Some(dimensions) {
            self.dimensions = Some(dimensions);
            self.prefix.clear();
            self.prefix.push(0.);
            self.complete = false;
        }
        while !self.complete && wanted(self.prefix.len() - 1, *self.prefix.last().unwrap()) {
            let index = self.prefix.len() - 1;
            if index >= item_count {
                self.complete = true;
                break;
            }
            let Some(extent) = (self.extent_for_layout)(index, dimensions) else {
                self.complete = true;
                break;
            };
            let offset = *self.prefix.last().unwrap() + f64::from(finite_non_negative(extent));
            self.prefix.push(offset);
            self.complete = index + 1 == item_count;
        }
    }

    pub(super) fn resolve(
        &mut self,
        item_count: usize,
        constraints: SliverConstraints,
    ) -> (std::ops::Range<usize>, f32) {
        let start = (constraints.scroll_offset + constraints.cache_origin).max(0.);
        let end = (start + constraints.remaining_cache_extent).max(start);
        self.extend_while(item_count, constraints, |known, edge| {
            known == 0 || edge < f64::from(end)
        });
        let tails = &self.prefix[1..];
        let count = tails.len();
        // When the cache starts exactly at a nonzero item boundary,
        // Flutter's variable-extent search keeps the preceding item.
        let at = |offset: f32| {
            tails
                .partition_point(|&trailing| trailing < f64::from(offset))
                .min(count.saturating_sub(1))
        };
        let range = at(start)..(at(end) + 1).min(count);
        let last = self.prefix[range.end];
        let total = if self.complete || range.is_empty() {
            *self.prefix.last().unwrap()
        } else {
            // Estimate the unseen tail from the current window's exact average.
            let average = (last - self.prefix[range.start]) / range.len() as f64;
            last + (item_count - range.end) as f64 * average
        };
        (range, total.min(f64::from(f32::MAX)) as f32)
    }
}

pub(super) struct LayoutExtentRenderSliver {
    pub(super) item_count: usize,
    pub(super) extents: LayoutExtentPrefix,
    pub(super) builder: LazyBoxBuilder,
    pub(super) widgets: FastHashMap<usize, Widget>,
    pub(super) find_child_index: Option<ListIndexLookup>,
}

impl LayoutExtentRenderSliver {
    pub(super) fn new(
        item_count: usize,
        extent_for_layout: ExtentForLayout,
        builder: Rc<dyn Fn(usize) -> Widget>,
    ) -> Self {
        Self::from_builder(
            item_count,
            extent_for_layout,
            LazyBoxBuilder::Required(builder),
        )
    }

    pub(super) fn from_builder(
        item_count: usize,
        extent_for_layout: ExtentForLayout,
        builder: LazyBoxBuilder,
    ) -> Self {
        Self {
            item_count,
            extents: LayoutExtentPrefix::new(extent_for_layout),
            builder,
            widgets: FastHashMap::default(),
            find_child_index: None,
        }
    }
}

impl RenderSliver for LayoutExtentRenderSliver {
    fn item_extents(&mut self) -> Option<&mut dyn super::SliverItemExtents> {
        Some(self)
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let (range, total) = loop {
            let (range, total) = self.extents.resolve(self.item_count, constraints);
            if let Some(end) = self
                .builder
                .materialize_until_end(range.clone(), &mut self.widgets)
            {
                self.item_count = end;
                self.extents.truncate_at(end);
            } else {
                break (range, total);
            }
        };
        let total_count = self.extents.child_count(self.item_count);
        let paint_end = constraints.scroll_offset + constraints.remaining_paint_extent;
        // Flutter's callback-backed index search stops at the final
        // existing child, even when that child ends before the paint budget.
        let reaches_paint_index = !range.is_empty()
            && paint_end.is_finite()
            && (self.extents.prefix[range.end] >= f64::from(paint_end)
                || (self.extents.complete && range.end == total_count));
        let parked = retain_fixed_cache(&mut self.widgets, &range, total_count);
        let children = fixed_cache_slots(range, &parked)
            .map(|(index, placement)| {
                let widget = self
                    .widgets
                    .entry(index)
                    .or_insert_with(|| self.builder.required(index))
                    .clone();
                // Parked children outside this prefix keep their retained
                // layout and are not measured, painted or hit-tested.
                let leading = self.extents.prefix.get(index).copied().unwrap_or_default();
                let trailing = self
                    .extents
                    .prefix
                    .get(index + 1)
                    .copied()
                    .unwrap_or(leading);
                let extent = (trailing - leading) as f32;
                SliverChildLayout {
                    id: SliverChildId::list_item(index),
                    widget,
                    semantic_index: Some(index),
                    offset: leading.min(f64::from(f32::MAX)),
                    cross_offset: 0.,
                    constraints: sliver_child_constraints(
                        constraints.axis,
                        constraints.cross_axis_extent,
                        Some(extent),
                    ),
                    extent,
                    placement,
                }
            })
            .collect();
        let mut geometry = SliverGeometry::from_scroll_extent(constraints, total);
        geometry.has_visual_overflow |= reaches_paint_index || constraints.overlap != 0.;
        SliverLayout {
            geometry,
            children,
            absorbed_overlap: 0.,
        }
    }

    fn update_child_retention(
        &mut self,
        child: SliverChildId,
        grid_tile: Option<usize>,
        source: super::SliverKeepAliveSource,
        keep_alive: bool,
    ) -> bool {
        grid_tile.is_none()
            && child.item_index().is_some_and(|index| {
                set_cached_keep_alive(&mut self.widgets, index, source, keep_alive)
            })
    }

    fn child_count(&self) -> Option<usize> {
        Some(self.extents.child_count(self.item_count))
    }

    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        SliverScrollDependency::ScrollOffset
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// Retained grid layout driven by a [`SliverGridDelegate`]. The grid only
/// materializes rows/columns intersecting the paint and cache intervals, and
/// recomputes tile dimensions from the current sliver constraints.
pub(super) struct GridRenderSliver {
    pub(super) item_count: usize,
    pub(super) open_end_lower_bound: Option<usize>,
    pub(super) delegate: SliverGridDelegate,
    pub(super) builder: LazyBoxBuilder,
    pub(super) axis: Axis,
    pub(super) widgets: FastHashMap<usize, Widget>,
    pub(super) find_child_index: Option<ListIndexLookup>,
    pub(super) layout_keyed_tiles: bool,
    pub(super) explicit_children: Option<Rc<Vec<Widget>>>,
    pending_child_rebuilds: RefCell<Vec<(usize, Widget)>>,
    pending_child_moves: RefCell<Vec<(usize, usize)>>,
    packing_identity: u64,
    columns: usize,
}

impl GridRenderSliver {
    pub(super) fn from_builder(
        item_count: usize,
        delegate: SliverGridDelegate,
        builder: LazyBoxBuilder,
        axis: Axis,
    ) -> Self {
        Self {
            item_count,
            open_end_lower_bound: None,
            delegate,
            builder,
            axis,
            widgets: FastHashMap::default(),
            find_child_index: None,
            layout_keyed_tiles: false,
            explicit_children: None,
            pending_child_rebuilds: RefCell::new(Vec::new()),
            pending_child_moves: RefCell::new(Vec::new()),
            packing_identity: incular_core::UniqueKey::new().id(),
            columns: 0,
        }
    }

    fn child_widget(&mut self, index: usize) -> Widget {
        self.widgets
            .entry(index)
            .or_insert_with(|| self.builder.required(index))
            .clone()
    }
}

impl RenderSliver for GridRenderSliver {
    fn item_extents(&mut self) -> Option<&mut dyn super::SliverItemExtents> {
        Some(self)
    }

    fn packed_grids(&self, out: &mut Vec<super::PackedGridReport>) {
        if self.columns != 0 {
            let packed_columns = if self.layout_keyed_tiles {
                0
            } else {
                self.columns
            };
            out.push(super::PackedGridReport {
                path: SliverChildId(0),
                identity: self.packing_identity,
                columns: packed_columns,
                rebuilds: self.pending_child_rebuilds.take(),
                moves: self.pending_child_moves.take(),
            });
        }
    }

    fn has_open_trailing_extent(&self) -> bool {
        self.open_end_lower_bound.is_some()
    }

    fn update_child_retention(
        &mut self,
        child: SliverChildId,
        grid_tile: Option<usize>,
        source: super::SliverKeepAliveSource,
        keep_alive: bool,
    ) -> bool {
        let tile = if self.layout_keyed_tiles {
            child.item_index()
        } else {
            grid_tile
        };
        tile.is_some_and(|index| {
            set_cached_keep_alive(&mut self.widgets, index, source, keep_alive)
        })
    }

    fn child_count(&self) -> Option<usize> {
        self.open_end_lower_bound
            .is_none()
            .then_some(self.item_count)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let layout = self.delegate.get_layout(constraints);
        let columns = layout.cross_axis_count();
        self.columns = columns;
        let cross_spacing = self.delegate.resolved_cross_axis_spacing();
        let cell = layout.geometry_for_child_index(0);
        let main_extent = cell.main_axis_extent;
        let cell_cross_extent = cell.cross_axis_extent;
        let cache_start = (constraints.scroll_offset + constraints.cache_origin).max(0.);
        let cache_end = (cache_start + constraints.remaining_cache_extent).max(cache_start);
        let active = loop {
            let first = layout
                .min_child_index_for_scroll_offset(cache_start)
                .min(self.item_count);
            let last = layout
                .max_child_index_for_scroll_offset(cache_end)
                .saturating_add(1)
                .min(self.item_count)
                .max(first);
            let range = first..last;
            if let Some(end) = self
                .builder
                .materialize_until_end(range.clone(), &mut self.widgets)
            {
                self.item_count = match self.open_end_lower_bound.take() {
                    Some(known) if end == range.start => {
                        self.builder
                            .resolve_contiguous_end(known.min(end), end, &mut self.widgets)
                    }
                    _ => end,
                };
            } else {
                if let Some(known) = self.open_end_lower_bound.as_mut()
                    && !range.is_empty()
                {
                    *known = (*known).max(range.end);
                }
                break range;
            }
        };
        let total = layout.compute_max_scroll_offset(self.item_count);
        if self.layout_keyed_tiles {
            // The rows in the regular fast path own separate child lists.
            // Keyed tiles need a common parent so a move between rows does
            // not unmount the old element. The cache still selects the
            // same tile indices; only the materialized ownership differs.
            let parked = retain_fixed_cache(&mut self.widgets, &active, self.item_count);
            let children = fixed_cache_slots(active, &parked)
                .map(|(index, placement)| {
                    let tile = layout.geometry_for_child_index(index);
                    let widget = self.child_widget(index);
                    SliverChildLayout {
                        id: SliverChildId::list_item(index),
                        semantic_index: widget.semantic_index().or(Some(index)),
                        widget,
                        offset: f64::from(tile.scroll_offset),
                        cross_offset: tile.cross_axis_offset,
                        constraints: Constraints::tight(
                            constraints
                                .axis
                                .size(tile.main_axis_extent, tile.cross_axis_extent),
                        ),
                        extent: tile.main_axis_extent,
                        placement,
                    }
                })
                .collect();
            let mut geometry = SliverGeometry::from_scroll_extent(constraints, total);
            geometry.has_visual_overflow |= constraints.overlap != 0.;
            return SliverLayout {
                geometry,
                children,
                absorbed_overlap: 0.,
            };
        }
        let start_row = active.start / columns;
        let row_range = if active.is_empty() {
            start_row..start_row
        } else {
            start_row..active.end.div_ceil(columns)
        };
        let parked_tiles = retain_fixed_cache(&mut self.widgets, &active, self.item_count);
        let mut parked_rows: Vec<_> = parked_tiles
            .iter()
            .map(|index| index / columns)
            .filter(|row| !row_range.contains(row))
            .collect();
        parked_rows.dedup();

        let axis = self.axis;
        let children = fixed_cache_slots(row_range, &parked_rows)
            .map(|(row, placement)| {
                let start = row * columns;
                let end = (start + columns).min(self.item_count);
                let mut keep_row = false;
                let cells: Vec<_> = (start..end)
                    .filter_map(|index| {
                        if !active.contains(&index) && !self.widgets.contains_key(&index) {
                            return None;
                        }
                        let child = self.child_widget(index);
                        keep_row |= child.keep_alive_request();
                        let omits_index = child.omits_sliver_collection_index();
                        let (width, height) = if axis == Axis::Vertical {
                            (cell_cross_extent, main_extent)
                        } else {
                            (main_extent, cell_cross_extent)
                        };
                        // The selected tile keeps its child slot even when earlier
                        // siblings leave the row while it is parked.
                        let tile =
                            Widget::from(SizedBox::new().width(width).height(height).child(child))
                                .with_key(crate::tree::Key::GridCell(index));
                        Some(if omits_index {
                            tile.without_sliver_collection_index()
                        } else {
                            tile
                        })
                    })
                    .collect();
                // Retain logical child order in the fast path. Starting
                // from the physical cross-axis edge also anchors a short
                // final row to the same side as regular tile geometry.
                let reverse_cross = constraints.cross_axis_direction.is_reversed();
                let widget = if axis == Axis::Vertical {
                    let direction = if reverse_cross {
                        incular_config::TextDirection::Rtl
                    } else {
                        incular_config::TextDirection::Ltr
                    };
                    Widget::from(
                        Row::new(cells)
                            .spacing(cross_spacing)
                            .text_direction(direction),
                    )
                } else {
                    let direction = if reverse_cross {
                        incular_config::VerticalDirection::Up
                    } else {
                        incular_config::VerticalDirection::Down
                    };
                    Widget::from(
                        Column::new(cells)
                            .spacing(cross_spacing)
                            .vertical_direction(direction),
                    )
                }
                .with_keep_alive_request(keep_row);
                SliverChildLayout {
                    id: SliverChildId::list_item(row),
                    widget,
                    semantic_index: Some(row),
                    offset: f64::from(layout.geometry_for_child_index(start).scroll_offset),
                    cross_offset: 0.,
                    constraints: sliver_child_constraints(
                        constraints.axis,
                        constraints.cross_axis_extent,
                        Some(main_extent),
                    ),
                    extent: main_extent,
                    placement,
                }
            })
            .collect();

        let mut geometry = SliverGeometry::from_scroll_extent(constraints, total);
        geometry.has_visual_overflow |= constraints.overlap != 0.;
        SliverLayout {
            geometry,
            children,
            absorbed_overlap: 0.,
        }
    }
}

/// Arbitrary layouts keep independent tile positions; the regular-grid fast
/// path still packs equal tiles into rows and pays no per-tile dispatch.
pub(super) struct CustomGridRenderSliver {
    pub(super) item_count: usize,
    pub(super) open_end_lower_bound: Option<usize>,
    pub(super) layout: SliverGridLayoutFactory,
    pub(super) builder: LazyBoxBuilder,
    pub(super) widgets: FastHashMap<usize, Widget>,
    pub(super) find_child_index: Option<ListIndexLookup>,
}

impl RenderSliver for CustomGridRenderSliver {
    fn item_extents(&mut self) -> Option<&mut dyn super::SliverItemExtents> {
        Some(self)
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let layout = (self.layout)(constraints);
        let cache_start = (constraints.scroll_offset + constraints.cache_origin).max(0.);
        let cache_end = cache_start + constraints.remaining_cache_extent.max(0.);
        let active = loop {
            let first = layout
                .min_child_index_for_scroll_offset(cache_start)
                .min(self.item_count);
            let last = layout
                .max_child_index_for_scroll_offset(cache_end)
                .saturating_add(1)
                .min(self.item_count)
                .max(first);
            let range = first..last;
            if let Some(end) = self
                .builder
                .materialize_until_end(range.clone(), &mut self.widgets)
            {
                self.item_count = match self.open_end_lower_bound.take() {
                    Some(known) if end == range.start => {
                        self.builder
                            .resolve_contiguous_end(known.min(end), end, &mut self.widgets)
                    }
                    _ => end,
                };
            } else {
                if let Some(known) = self.open_end_lower_bound.as_mut()
                    && !range.is_empty()
                {
                    *known = (*known).max(range.end);
                }
                break range;
            }
        };
        let parked = retain_fixed_cache(&mut self.widgets, &active, self.item_count);
        let children = fixed_cache_slots(active, &parked)
            .map(|(index, placement)| {
                let tile = layout.geometry_for_child_index(index);
                let widget = self
                    .widgets
                    .entry(index)
                    .or_insert_with(|| self.builder.required(index))
                    .clone();
                let extent = finite_non_negative(tile.main_axis_extent);
                let cross = finite_non_negative(tile.cross_axis_extent);
                SliverChildLayout {
                    id: SliverChildId::list_item(index),
                    semantic_index: widget.semantic_index().or(Some(index)),
                    widget,
                    offset: if tile.scroll_offset.is_finite() {
                        f64::from(tile.scroll_offset)
                    } else {
                        0.
                    },
                    cross_offset: if tile.cross_axis_offset.is_finite() {
                        tile.cross_axis_offset
                    } else {
                        0.
                    },
                    constraints: Constraints::tight(constraints.axis.size(extent, cross)),
                    extent,
                    placement,
                }
            })
            .collect();
        let total = finite_non_negative(layout.compute_max_scroll_offset(self.item_count));
        SliverLayout {
            geometry: SliverGeometry::from_scroll_extent(constraints, total),
            children,
            absorbed_overlap: 0.,
        }
    }

    fn update_child_retention(
        &mut self,
        child: SliverChildId,
        _grid_tile: Option<usize>,
        source: super::SliverKeepAliveSource,
        keep_alive: bool,
    ) -> bool {
        child.item_index().is_some_and(|index| {
            set_cached_keep_alive(&mut self.widgets, index, source, keep_alive)
        })
    }

    fn has_open_trailing_extent(&self) -> bool {
        self.open_end_lower_bound.is_some()
    }

    fn child_count(&self) -> Option<usize> {
        self.open_end_lower_bound
            .is_none()
            .then_some(self.item_count)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// Extrapolates from a contiguous measured sample using Flutter's default
/// SliverMultiBoxAdaptorElement policy. The end of a counted list is exact.
pub(super) fn estimate_sliver_list_scroll_extent(
    count: Option<usize>,
    first: usize,
    last: usize,
    leading: f64,
    trailing: f64,
) -> Option<f64> {
    let Some(count) = count else {
        return Some(f64::INFINITY);
    };
    if first > last
        || last >= count
        || !leading.is_finite()
        || !trailing.is_finite()
        || trailing < leading
    {
        return None;
    }
    let remaining = count - last - 1;
    if remaining == 0 {
        return Some(trailing);
    }
    let average = (trailing - leading) / (last - first + 1) as f64;
    Some(trailing + average * remaining as f64)
}

pub(super) struct VariableExtentRenderSliver {
    pub(super) index: MeasuredExtentIndex,
    pub(super) open_end_lower_bound: Option<usize>,
    pub(super) builder: LazyBoxBuilder,
    pub(super) widgets: FastHashMap<usize, Widget>,
    pub(super) find_child_index: Option<ListIndexLookup>,
    /// Slots the last compatible-state transfer wrote without
    /// established identity. Reconciliation reads this set to tell
    /// transferred guesses apart from explicit seeds; entries belong
    /// to this delegate generation only.
    pub(super) transferred: Rc<RefCell<FastHashSet<usize>>>,
    /// Lays each row out at exactly its indexed extent on the main axis, as
    /// Flutter's `SliverVariedExtentList` does. Plain list rows keep
    /// their intrinsic main-axis size.
    pub(super) tight_main_extent: bool,
    /// A plain Flutter SliverList or ListView publishes an estimate derived
    /// from this layout's child sample. Explicit Incular ListView extent indexes
    /// retain their own estimates and reconciliation behavior.
    pub(super) sample_scroll_extent: bool,
    /// The measured leading sample can also seed coordinates for deep seeks
    /// when all currently measured rows share one extent.
    pub(super) seed_uniform_placement: bool,
    seeded_for_startup_seek: bool,
    /// Physical slots alternate items and separators, but accessibility
    /// collection positions enumerate only items.
    pub(super) separated: bool,
    pub(super) semantic_index_offset: usize,
    /// ListView owns semantic indexing separately, but its physical slots
    /// still alternate between item and separator.
    pub(super) alternating_slots: bool,
    pub(super) required_cache_window: Option<RequiredListCacheWindow>,
    group_placement_estimate: bool,
    last_sampled_extent: Option<f64>,
    last_sampled_scroll_extent: f32,
    pending_positive_leading_sample: bool,
    /// A fully seeded ListView can preserve the physical origin of its
    /// first retained row while newly declared extents change above it.
    /// The bias is retired when a leading layout reaches index zero.
    pub(super) known_static_bias: Option<f32>,
    /// Physical origin retained across a plain list rebuild. As the
    /// prefix is remeasured, the index may move this row in its provisional
    /// coordinates, but the viewport continues to see the retained origin.
    pub(super) rebuilt_prefix_anchor: Option<(usize, f32)>,
    /// The anchor above holds a row that an item request put in place, so
    /// the rows before it keep their estimates until they are measured.
    pub(super) item_anchored: bool,
    /// A retained window containing collapsed rows may grow on rebuild.
    /// Measure predecessors one at a time so we never move the origin
    /// around a provisional (possibly zero) predecessor.
    pub(super) reflow_prefix_first: Option<usize>,
    pub(super) reflow_prefix_probe: Option<usize>,
    /// Scratch list of kept-alive rows outside the window, reused per layout.
    kept: Vec<usize>,
    /// Scratch row edges of the materialized range and of one kept-alive
    /// row, reused per layout.
    edges: Vec<f32>,
    kept_edges: Vec<f32>,
    /// First child from the last materialized range, not a kept-alive child
    /// parked outside that range.
    pub(super) leading_anchor: Option<VariableLeadingAnchor>,
    /// An overlapping range has reached the beginning again. Wait for the
    /// newly inserted leading children to be measured before comparing
    /// their total extent with the old anchor.
    pub(super) reentered_leading_range: Option<ReenteredLeadingRange>,
}

#[derive(Clone)]
pub(super) struct VariableLeadingAnchor {
    index: usize,
    offset: f32,
    key: Option<crate::tree::Key>,
    kind: std::mem::Discriminant<crate::tree::WidgetKind>,
}

pub(super) struct ReenteredLeadingRange {
    anchor: VariableLeadingAnchor,
    measured: bool,
}

impl VariableExtentRenderSliver {
    pub(super) fn new(index: MeasuredExtentIndex, builder: Rc<dyn Fn(usize) -> Widget>) -> Self {
        Self::from_builder(index, LazyBoxBuilder::Required(builder))
    }

    pub(super) fn from_builder(index: MeasuredExtentIndex, builder: LazyBoxBuilder) -> Self {
        Self {
            index,
            open_end_lower_bound: None,
            builder,
            widgets: FastHashMap::default(),
            find_child_index: None,
            transferred: Rc::new(RefCell::new(FastHashSet::default())),
            tight_main_extent: false,
            sample_scroll_extent: false,
            seed_uniform_placement: false,
            seeded_for_startup_seek: false,
            separated: false,
            semantic_index_offset: 0,
            alternating_slots: false,
            required_cache_window: None,
            group_placement_estimate: false,
            last_sampled_extent: None,
            last_sampled_scroll_extent: 0.,
            pending_positive_leading_sample: false,
            known_static_bias: None,
            rebuilt_prefix_anchor: None,
            item_anchored: false,
            reflow_prefix_first: None,
            reflow_prefix_probe: None,
            kept: Vec::new(),
            edges: Vec::new(),
            kept_edges: Vec::new(),
            leading_anchor: None,
            reentered_leading_range: None,
        }
    }

    fn child_widget(&mut self, index: usize) -> Widget {
        self.widgets
            .entry(index)
            .or_insert_with(|| self.builder.required(index))
            .clone()
    }

    /// Gives unmeasured rows the extents that `other` assumes for them.
    fn copy_estimates(&self, other: &MeasuredExtentIndex) {
        if let Some((even, odd)) = other.alternating_unmeasured_estimate() {
            self.index.set_alternating_unmeasured_estimate(even, odd);
        } else {
            self.index.set_unmeasured_estimate(other.estimated_extent());
        }
    }

    pub(super) fn rebuilt_prefix_bias(&self) -> f32 {
        self.rebuilt_prefix_anchor.map_or(0., |(index, offset)| {
            offset - self.index.offset_for_index(index)
        })
    }

    fn variable_child_layout(
        &mut self,
        index: usize,
        start: f32,
        end: f32,
        constraints: SliverConstraints,
    ) -> SliverChildLayout {
        let extent = end - start;
        let widget = self.child_widget(index);
        SliverChildLayout {
            id: SliverChildId::list_item(index),
            widget,
            semantic_index: if self.separated {
                index.is_multiple_of(2).then_some(index / 2)
            } else {
                Some(index)
            }
            .and_then(|logical| logical.checked_add(self.semantic_index_offset)),
            offset: f64::from(start),
            cross_offset: 0.,
            // Varied-extent rows take their indexed extent on the main axis;
            // plain list rows keep their intrinsic size.
            constraints: sliver_child_constraints(
                constraints.axis,
                constraints.cross_axis_extent,
                self.tight_main_extent.then_some(extent),
            ),
            extent,
            placement: SliverChildPlacement::Flow,
        }
    }

    /// Flutter's RenderSliverList lays backwards from its first retained
    /// child. If inserting leading rows would push index zero before
    /// logical zero, it asks the viewport to correct by that distance.
    /// The extent index gives the same distance without walking all rows.
    fn leading_offset_correction(
        &mut self,
        range: &std::ops::Range<usize>,
        scroll_offset: f32,
    ) -> Option<f32> {
        if self.tight_main_extent || range.start != 0 || scroll_offset > f32::EPSILON {
            self.reentered_leading_range = None;
            return None;
        }
        if self
            .reentered_leading_range
            .as_ref()
            .is_some_and(|probe| probe.measured)
        {
            let probe = self
                .reentered_leading_range
                .take()
                .expect("measured leading range");
            if range.contains(&probe.anchor.index) {
                let delta = self.index.offset_for_index(probe.anchor.index) - probe.anchor.offset;
                if delta.is_finite() && delta > f32::EPSILON {
                    return Some(delta);
                }
            }
            return None;
        }
        if self.reentered_leading_range.is_none()
            && let Some(anchor) = self
                .leading_anchor
                .as_ref()
                .filter(|anchor| anchor.index != 0 && range.contains(&anchor.index))
                .cloned()
        {
            let current = self.child_widget(anchor.index);
            if anchor.key.as_ref() == current.key()
                && anchor.kind == std::mem::discriminant(current.kind())
            {
                self.reentered_leading_range = Some(ReenteredLeadingRange {
                    anchor,
                    measured: false,
                });
            }
        }
        None
    }
}

impl RenderSliver for VariableExtentRenderSliver {
    fn item_extents(&mut self) -> Option<&mut dyn super::SliverItemExtents> {
        Some(self)
    }

    fn use_group_placement_estimate(&mut self) {
        self.group_placement_estimate = true;
        self.seed_uniform_placement = true;
    }

    fn can_sample_startup_extents(&self) -> bool {
        self.sample_scroll_extent && self.known_static_bias.is_none()
    }

    fn seed_uniform_scroll_positions(&mut self) {
        self.seed_uniform_placement |= self.sample_scroll_extent;
        self.seeded_for_startup_seek |= self.sample_scroll_extent;
    }

    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        // An item request moves the origin of the rows, but its window leaves
        // the materialized rows before it can reach the leading edge.
        let far_from_start = self.item_anchored
            && self
                .leading_anchor
                .as_ref()
                .is_some_and(|anchor| anchor.offset > 0.);
        if self.reflow_prefix_first.is_some()
            || (!far_from_start && self.rebuilt_prefix_bias().abs() > f32::EPSILON)
        {
            // A cached window may still cover the visible rows but cannot
            // tell whether a prepend has reached the logical leading edge.
            SliverScrollDependency::ScrollOffset
        } else {
            SliverScrollDependency::CacheWindow
        }
    }

    fn update_child_retention(
        &mut self,
        child: SliverChildId,
        grid_tile: Option<usize>,
        source: super::SliverKeepAliveSource,
        keep_alive: bool,
    ) -> bool {
        grid_tile.is_none()
            && child.item_index().is_some_and(|index| {
                set_cached_keep_alive(&mut self.widgets, index, source, keep_alive)
            })
    }

    fn has_open_trailing_extent(&self) -> bool {
        self.open_end_lower_bound.is_some()
    }

    fn child_count(&self) -> Option<usize> {
        let slots = self.index.len();
        self.open_end_lower_bound
            .is_none()
            .then_some(if self.separated {
                slots.div_ceil(2)
            } else {
                slots
            })
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        if let Some(window) = &mut self.required_cache_window {
            window.rebuild(&self.builder, &mut self.widgets);
        }
        let cache_start = (constraints.scroll_offset + constraints.cache_origin).max(0.);
        let cache_end = (cache_start + constraints.remaining_cache_extent).max(cache_start);
        if let Some(bias) = self.known_static_bias
            && ((bias > f32::EPSILON && cache_start < bias)
                || (bias < -f32::EPSILON && cache_start <= f32::EPSILON))
        {
            // Reaching the start of a plain SliverList may leave no earlier
            // child to cover this cache offset, or prepend rows past zero.
            // Correct against the cache leading edge, not the visible edge.
            self.known_static_bias = Some(0.);
            let correction = if bias > 0. { -cache_start } else { -bias };
            if correction != 0. {
                return SliverLayout::empty(SliverGeometry {
                    scroll_offset_correction: Some(correction),
                    ..SliverGeometry::ZERO
                });
            }
        }
        let mut bias = self
            .known_static_bias
            .unwrap_or_else(|| self.rebuilt_prefix_bias());
        let materialized_range = |bias: f32| {
            let seek_start = (cache_start - bias).max(0.);
            let seek_end = (cache_end - bias).max(seek_start);
            self.index
                .flutter_child_range(seek_start, seek_end - seek_start, 0.)
        };
        if self.pending_positive_leading_sample
            && let Some(extent) = self.index.measured_extent(0)
        {
            self.pending_positive_leading_sample = false;
            if extent >= self.index.estimated_extent() {
                self.index.set_unmeasured_estimate(extent);
            }
        }
        let mut range = materialized_range(bias);
        if self.sample_scroll_extent
            && cache_end > cache_start
            && cache_start < self.last_sampled_scroll_extent
            && self.index.total_extent() + bias <= cache_start
            && let Some(estimate) = self.last_sampled_extent.map(|extent| extent as f32)
            && estimate > self.index.estimated_extent()
        {
            // The controller legitimately sought inside the last advertised
            // extent, but provisional slot positions ended far sooner.
            // Seek with the measured local size instead of publishing an
            // artificial end, which would clamp the active scroll position.
            self.index.set_unmeasured_estimate(estimate);
            range = materialized_range(bias);
        }
        if self.item_anchored
            && !range.is_empty()
            && (range.start == 0 || cache_start <= f32::EPSILON)
        {
            // An item request placed the rows by an estimate, and the start
            // of the list is near enough to tell how far off it was. Move
            // the rows and the scroll offset together, which nobody sees.
            if bias.abs() > (constraints.scroll_offset * f32::EPSILON * 2.).max(0.01) {
                if let Some((_, offset)) = &mut self.rebuilt_prefix_anchor {
                    *offset -= bias;
                }
                return SliverLayout::empty(SliverGeometry {
                    scroll_offset_correction: Some(-bias),
                    ..SliverGeometry::ZERO
                });
            }
            if range.start == 0
                && range
                    .clone()
                    .all(|index| self.index.measured_extent(index).is_some())
            {
                self.rebuilt_prefix_anchor = None;
                self.item_anchored = false;
                bias = 0.;
            }
        }
        if let Some(mut first) = self.reflow_prefix_first {
            loop {
                let first_offset = self.index.offset_for_index(first) + bias;
                if first_offset < -f32::EPSILON
                    && let Some((_, anchor_offset)) = &mut self.rebuilt_prefix_anchor
                {
                    *anchor_offset -= first_offset;
                    return SliverLayout::empty(SliverGeometry {
                        scroll_offset_correction: Some(-first_offset),
                        ..SliverGeometry::ZERO
                    });
                }
                if first > 0 && (first_offset > cache_start || cache_start <= f32::EPSILON) {
                    let candidate = first - 1;
                    if self.transferred.borrow().contains(&candidate)
                        || self.index.measured_extent(candidate).is_none()
                    {
                        self.reflow_prefix_probe = Some(candidate);
                        range.start = candidate;
                        range.end = range.end.max(first + 1);
                        break;
                    }
                    first = candidate;
                    self.reflow_prefix_first = Some(first);
                    continue;
                }
                self.reflow_prefix_probe = None;
                range.start = range.start.max(first);
                range.end = range.end.max(range.start);
                if first == 0 && bias.abs() <= f32::EPSILON {
                    self.rebuilt_prefix_anchor = None;
                    self.reflow_prefix_first = None;
                    bias = 0.;
                    range = materialized_range(bias);
                } else if !range.is_empty() {
                    self.reflow_prefix_first = Some(range.start);
                }
                break;
            }
        } else if !self.item_anchored
            && let Some((_, offset)) = &mut self.rebuilt_prefix_anchor
            && cache_start <= f32::EPSILON
            && !range.is_empty()
        {
            let leading = |index| self.index.offset_for_index(index) + bias;
            // A run of provisional zero-height rows can have no intersection
            // with the query. At logical zero the immediate predecessor must
            // still be laid out, like RenderSliverList's backwards prepend.
            if range.start > 0 && leading(range.start) >= -f32::EPSILON {
                range.start -= 1;
            }
            let leading = leading(range.start);
            if leading < -f32::EPSILON
                && self.index.measured_extent(range.start).is_some()
                && !self.transferred.borrow().contains(&range.start)
            {
                // A newly prepended row would start before zero. Rebase its
                // physical origin and apply the same correction to the
                // viewport so the retained content does not jump.
                *offset -= leading;
                return SliverLayout::empty(SliverGeometry {
                    scroll_offset_correction: Some(-leading),
                    ..SliverGeometry::ZERO
                });
            }
            if range.start == 0 && bias >= -f32::EPSILON {
                self.rebuilt_prefix_anchor = None;
                bias = 0.;
                range = materialized_range(bias);
            }
        }
        // An uncounted plain list at its start can measure one real row
        // before the global fallback size materializes an entire cache.
        // Keep the existing deep-seek estimate and separator handling.
        let sample_open_leading = self.open_end_lower_bound.is_some()
            && !self.separated
            && !self.alternating_slots
            && constraints.scroll_offset <= f32::EPSILON
            && range.start == 0
            && !range.is_empty();
        // A fresh list starting within one viewport can measure its
        // leading row before estimating the initial cache coordinates.
        // Do not walk the skipped prefix of a genuinely deep initial seek.
        let positive_leading_probe = self.open_end_lower_bound.is_some()
            && !self.separated
            && !self.alternating_slots
            && constraints.scroll_offset > f32::EPSILON
            && constraints.scroll_offset <= constraints.viewport_main_axis_extent
            // Initial pixels are published after a provisional layout at
            // zero. That layout may already have selected (but not measured)
            // index zero, so an anchor at zero is still a cold start.
            && self.leading_anchor.as_ref().is_none_or(|anchor| anchor.index == 0)
            && !range.is_empty();
        let leading_probe = self.sample_scroll_extent
            && !self.index.is_empty()
            && self.index.measured_extent(0).is_none()
            && (positive_leading_probe
                || ((self.group_placement_estimate || sample_open_leading)
                    && range.start == 0
                    && constraints.scroll_offset <= f32::EPSILON));
        let probe_offscreen = leading_probe && (range.is_empty() || range.start > 0);
        self.pending_positive_leading_sample = leading_probe && positive_leading_probe;
        if leading_probe {
            // Resolve the first item's extent before building the window
            // against the fallback estimate. Also take this one sample
            // for an offscreen list, so later siblings see its real extent.
            range = 0..1;
        }
        if (self.seed_uniform_placement || sample_open_leading)
            && self.sample_scroll_extent
            && constraints.scroll_offset <= f32::EPSILON
            && self.known_static_bias.is_none()
            && range.start == 0
            && self
                .leading_anchor
                .as_ref()
                .is_none_or(|anchor| anchor.index == 0)
        {
            // The same leading sample that forecasts the scroll range can
            // inform physical placement on a later deep seek. Only use it
            // when the measured rows agree (or each parity agrees for a
            // separated list) while the leading anchor is still at zero.
            // Mixed samples otherwise keep the established estimate.
            let transferred = self.transferred.borrow();
            let agreed_extent = |parity: Option<usize>| {
                let mut measured = range
                    .clone()
                    .filter(|index| parity.is_none_or(|parity| index % 2 == parity))
                    .filter(|index| !transferred.contains(index))
                    .filter_map(|index| self.index.measured_extent(index));
                let extent = measured.next()?;
                measured.all(|sample| sample == extent).then_some(extent)
            };
            let learned = if self.separated || self.alternating_slots {
                agreed_extent(Some(0))
                    .zip(agreed_extent(Some(1)))
                    .is_some_and(|(item, separator)| {
                        self.index
                            .set_alternating_unmeasured_estimate(item, separator)
                    })
            } else {
                agreed_extent(None).is_some_and(|extent| {
                    // A tiny first tile says nothing about subsequent rows.
                    // Keep the fallback until a second real row agrees
                    // before widening an uncounted list's cold window.
                    let confirmed =
                        !transferred.contains(&1) && self.index.measured_extent(1) == Some(extent);
                    (!sample_open_leading || extent >= self.index.estimated_extent() || confirmed)
                        && self.index.set_unmeasured_estimate(extent)
                })
            };
            if learned {
                range = materialized_range(bias);
            }
        }
        while let Some(end) = self
            .builder
            .materialize_until_end(range.clone(), &mut self.widgets)
        {
            let end = match self.open_end_lower_bound.take() {
                Some(known) if end == range.start => {
                    self.builder
                        .resolve_contiguous_end(known.min(end), end, &mut self.widgets)
                }
                _ => end,
            };
            self.index.set_len(end);
            range = materialized_range(bias);
        }
        if let Some(known) = self.open_end_lower_bound.as_mut()
            && !range.is_empty()
        {
            *known = (*known).max(range.end);
        }
        if self.known_static_bias.is_none()
            && self.rebuilt_prefix_anchor.is_none()
            && let Some(correction) =
                self.leading_offset_correction(&range, constraints.scroll_offset)
        {
            return SliverLayout::empty(SliverGeometry {
                scroll_offset_correction: Some(correction),
                ..SliverGeometry::ZERO
            });
        }
        // A row whose widget asks to be kept alive (Flutter's `KeepAlive`
        // parent data) stays materialized outside the window, so its state
        // survives scrolling away. Every other row leaves with the window.
        let count = self.index.len();
        if let Some(window) = &mut self.required_cache_window {
            window.last = range.clone();
        }
        self.widgets.retain(|index, widget| {
            *index < count && (range.contains(index) || widget.keep_alive_request())
        });
        let mut kept = std::mem::take(&mut self.kept);
        kept.clear();
        kept.extend(
            self.widgets
                .keys()
                .copied()
                .filter(|index| !range.contains(index)),
        );
        kept.sort_unstable();
        let split = kept.partition_point(|index| *index < range.start);
        let mut children = Vec::with_capacity(kept.len() + range.len());
        let mut kept_edges = std::mem::take(&mut self.kept_edges);
        for &index in &kept[..split] {
            self.index
                .offsets_for_range_into(index..index + 1, &mut kept_edges);
            let mut child = self.variable_child_layout(
                index,
                kept_edges[0] + bias,
                kept_edges[1] + bias,
                constraints,
            );
            child.placement = SliverChildPlacement::Parked;
            children.push(child);
        }
        // Both edges of every materialized row, from one walk of the index.
        let mut offsets = std::mem::take(&mut self.edges);
        self.index
            .offsets_for_range_into(range.clone(), &mut offsets);
        let first = range.start;
        if !range.is_empty() {
            let offset = offsets[0] + bias;
            if let Some(anchor) = &mut self.leading_anchor
                && anchor.index == first
            {
                anchor.offset = offset;
            } else {
                let widget = self.child_widget(first);
                self.leading_anchor = Some(VariableLeadingAnchor {
                    index: first,
                    offset,
                    key: widget.key().cloned(),
                    kind: std::mem::discriminant(widget.kind()),
                });
            }
        } else {
            self.leading_anchor = None;
        }
        let scroll_extent = if self.sample_scroll_extent && !range.is_empty() {
            // The viewport may publish this pass before its children have
            // been measured. Use the measured sample for its projection,
            // not the 48 px lookup seed for provisional rows. Otherwise
            // jumping to the last page can clamp to that provisional end
            // before the actual last rows have a chance to be measured.
            let transferred = self.transferred.borrow();
            let (sum, measured) = range
                .clone()
                .filter(|index| !transferred.contains(index))
                .filter_map(|index| self.index.measured_extent(index))
                .fold((0., 0usize), |(sum, count), extent| {
                    (sum + f64::from(extent), count + 1)
                });
            let sample = if measured != 0 {
                let average = sum / measured as f64;
                self.last_sampled_extent = Some(average);
                average
            } else {
                self.last_sampled_extent
                    .unwrap_or_else(|| f64::from(self.index.estimated_extent()))
            };
            let estimate = if measured == range.len() && self.open_end_lower_bound.is_none() {
                // A complete contiguous sample has real edges. In particular,
                // a measured final row closes the range at its trailing edge.
                estimate_sliver_list_scroll_extent(
                    Some(count),
                    range.start,
                    range.end - 1,
                    f64::from(offsets[0] + bias),
                    f64::from(offsets[range.len()] + bias),
                )
            } else {
                None
            }
            .unwrap_or_else(|| {
                f64::from(offsets[0] + bias)
                    + sum
                    + sample * (count - range.start - measured) as f64
            });
            let estimate = estimate.clamp(0., f64::from(f32::MAX)) as f32;
            self.last_sampled_scroll_extent = estimate;
            estimate
        } else if constraints.growth_direction == SliverGrowthDirection::Reverse
            && !self.tight_main_extent
            && !range.is_empty()
            && range.end < count
        {
            // For reverse-growth lists that use an Incular extent index,
            // preserve the current layout sample as the scroll estimate.
            let leading = f64::from(offsets[0]);
            let trailing = f64::from(offsets[range.len()]);
            (trailing + (trailing - leading) / range.len() as f64 * (count - range.end) as f64)
                as f32
        } else {
            (self.index.total_extent() + bias).max(0.)
        };
        for (index, edges) in range.zip(offsets.windows(2)) {
            let mut child =
                self.variable_child_layout(index, edges[0] + bias, edges[1] + bias, constraints);
            if probe_offscreen {
                child.placement = SliverChildPlacement::MeasureOnly;
            }
            children.push(child);
        }
        for &index in &kept[split..] {
            self.index
                .offsets_for_range_into(index..index + 1, &mut kept_edges);
            let mut child = self.variable_child_layout(
                index,
                kept_edges[0] + bias,
                kept_edges[1] + bias,
                constraints,
            );
            child.placement = SliverChildPlacement::Parked;
            children.push(child);
        }
        self.kept = kept;
        self.edges = offsets;
        self.kept_edges = kept_edges;
        SliverLayout {
            geometry: SliverGeometry::from_scroll_extent(constraints, scroll_extent),
            children,
            absorbed_overlap: 0.,
        }
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        if self.known_static_bias.is_some() {
            return false;
        }
        let Some(index) = child
            .0
            .checked_sub(1)
            .and_then(|index| usize::try_from(index).ok())
        else {
            return false;
        };
        if !extent.is_finite() || extent < 0. || index >= self.index.len() {
            return false;
        }
        // A valid child measurement consumes provisional provenance even when
        // its numeric value is unchanged, so later reconciliation cannot
        // overwrite established truth.
        self.transferred.borrow_mut().remove(&index);
        let changed = self.index.set_measured_extent(index, extent);
        // Even unchanged measurements get one retry to settle and retire
        // an outstanding leading probe; otherwise it could survive the
        // frame and react to an unrelated future edit of index zero.
        let first_probe_measurement = self.reentered_leading_range.as_mut().is_some_and(|probe| {
            if index < probe.anchor.index && !probe.measured {
                probe.measured = true;
                true
            } else {
                false
            }
        });
        let reflow_probe = self.reflow_prefix_probe == Some(index);
        if reflow_probe {
            self.reflow_prefix_first = Some(index);
            self.reflow_prefix_probe = None;
        }
        changed || first_probe_measurement || reflow_probe
    }

    fn revision(&self) -> u64 {
        self.index.revision()
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

pub(super) struct HeaderRenderSliver {
    pub(super) child: Widget,
    pub(super) extent: f32,
    pub(super) pinned: bool,
}

impl HeaderRenderSliver {
    pub(super) fn new(child: Widget, extent: f32, pinned: bool) -> Self {
        Self {
            child,
            extent: extent.max(0.),
            pinned,
        }
    }
}

/// Retained `SliverFloatingHeader` state, following Flutter's
/// `_RenderSliverFloatingHeader` (widgets/sliver_floating_header.dart). The
/// header reveals only while the user scrolls toward the leading edge
/// (`ScrollDirection.forward`); programmatic and idle moves only hide it.
/// When `snap` is set, the end of a scroll activity animates the effective
/// offset toward revealed (forward) or hidden (otherwise) presentation.
pub(super) struct FloatingHeaderRenderSliver {
    pub(super) child: Widget,
    pub(super) extent: Cell<f32>,
    pub(super) scroll_state: FloatingHeaderState,
    pub(super) snap: bool,
    /// Flutter's `snapMode`: whether the layout extent follows the visible
    /// paint extent while the header snaps (`Scroll`) or stays at its full
    /// scroll-driven extent (`Overlay`).
    pub(super) snap_mode: FloatingHeaderSnapMode,
    snap_style: incular_animation::AnimationStyle,
    /// Last reduced-motion policy stamped by the owning delegate. The tree
    /// pushes the retained environment value before every tick, so fresh
    /// render slivers observe the current policy on their first decision
    /// without any rebuild or replacement.
    pub(super) reduced_motion: Cell<bool>,
    /// Scroll activity and user direction observed on the controller.
    pub(super) signal: Rc<Cell<FloatingScrollSignal>>,
    /// Owns the controller listener. Never read: dropping the subscription
    /// unsubscribes, so disposal stops signals without further cleanup.
    pub(super) _subscription: ScrollNotificationSubscription,
}

impl FloatingHeaderRenderSliver {
    /// Creates the render sliver and subscribes it to the controller's
    /// scroll activity, which drives both the reveal direction and the snap.
    pub(super) fn new(
        controller: &ScrollController,
        child: Widget,
        extent: f32,
        snap: bool,
        snap_mode: FloatingHeaderSnapMode,
        snap_style: incular_animation::AnimationStyle,
    ) -> Self {
        let (signal, subscription) = floating_scroll_subscription(controller);
        Self {
            child,
            extent: Cell::new(extent),
            scroll_state: FloatingHeaderState::default(),
            snap,
            snap_mode,
            snap_style,
            reduced_motion: Cell::new(false),
            signal,
            _subscription: subscription,
        }
    }

    /// Consumes an unconsumed activity transition. Flutter makes the snap
    /// decision in the `isScrollingNotifier` listener, before the next
    /// layout, so it sees the effective offset of the previous layout.
    fn consume_activity(&mut self) -> bool {
        let mut signal = self.signal.get();
        let pending = std::mem::take(&mut signal.pending);
        self.signal.set(signal);
        match pending {
            HeaderSnapActivity::None => false,
            HeaderSnapActivity::Started => {
                // `snapController?.stop()`: presentation stays where it is.
                self.scroll_state.snap = FloatingSnap::Idle;
                false
            }
            HeaderSnapActivity::Ended | HeaderSnapActivity::EndedDirected(_) => {
                if !self.snap {
                    return false;
                }
                let (duration, curve) = if signal.ended_direction == UserScrollDirection::Forward {
                    (self.snap_style.duration, &self.snap_style.curve)
                } else {
                    (
                        self.snap_style.reverse_duration,
                        &self.snap_style.reverse_curve,
                    )
                };
                self.scroll_state.begin_snap(
                    signal.ended_direction,
                    self.extent.get().max(0.),
                    duration.unwrap_or(Duration::from_millis(300)),
                    curve.clone().unwrap_or(Curve::EaseInOut),
                    self.reduced_motion.get(),
                )
            }
        }
    }
}

/// Flutter's `ScrollDirection` as a scroll position reports it to slivers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum UserScrollDirection {
    /// No user scroll is in progress.
    #[default]
    Idle,
    /// The user moves toward the leading edge (offset decreasing).
    Forward,
    /// The user moves toward the trailing edge (offset increasing).
    Reverse,
}

impl UserScrollDirection {
    fn of_delta(delta: f32) -> Option<Self> {
        if delta < 0. {
            Some(Self::Forward)
        } else if delta > 0. {
            Some(Self::Reverse)
        } else {
            None
        }
    }
}

/// What a floating header has observed of its controller. Flutter's
/// position resets `userScrollDirection` to idle whenever its activity stops
/// scrolling, so the direction a layout sees is idle outside an activity;
/// the direction at the end of an activity decides the snap.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct FloatingScrollSignal {
    pending: HeaderSnapActivity,
    active: bool,
    direction: UserScrollDirection,
    /// A user-scroll sample set the direction during this activity.
    explicit: bool,
    /// Inside the notifications of a `jump_to`.
    jumping: bool,
    ended_direction: UserScrollDirection,
}

impl FloatingScrollSignal {
    fn layout_direction(self) -> UserScrollDirection {
        if self.active {
            self.direction
        } else {
            UserScrollDirection::Idle
        }
    }
}

fn floating_scroll_subscription(
    controller: &ScrollController,
) -> (
    Rc<Cell<FloatingScrollSignal>>,
    ScrollNotificationSubscription,
) {
    let signal = Rc::new(Cell::new(FloatingScrollSignal::default()));
    let subscription = controller.add_notification_listener({
        let signal = signal.clone();
        // The listener lives in the controller and the subscription removes
        // it, so this clone never outlives the render sliver.
        let observed = controller.clone();
        move |notification| {
            let mut state = signal.get();
            match notification.kind {
                // A `jump_to` reports Start and End without opening an
                // activity. Flutter's `jumpTo` leaves `isScrollingNotifier`
                // untouched and runs with an idle direction, so the header
                // neither snaps nor reveals for it.
                ScrollNotificationType::Start if observed.current_activity_id().is_none() => {
                    state.jumping = true;
                }
                ScrollNotificationType::End if state.jumping => {
                    state.jumping = false;
                }
                ScrollNotificationType::Start => {
                    state.active = true;
                    state.direction = UserScrollDirection::Idle;
                    state.explicit = false;
                    state.pending = HeaderSnapActivity::Started;
                }
                ScrollNotificationType::UserScroll => {
                    if let Some(direction) = UserScrollDirection::of_delta(notification.delta) {
                        state.direction = direction;
                        state.explicit = true;
                    }
                }
                // Drags report no user-scroll samples; their updates carry
                // the user's direction (Flutter `applyUserOffset`).
                ScrollNotificationType::Update if state.active && !state.explicit => {
                    if let Some(direction) = UserScrollDirection::of_delta(notification.delta) {
                        state.direction = direction;
                    }
                }
                ScrollNotificationType::End => {
                    state.active = false;
                    state.ended_direction = state.direction;
                    state.direction = UserScrollDirection::Idle;
                    state.pending = HeaderSnapActivity::Ended;
                }
                _ => {}
            }
            signal.set(state);
            false
        }
    });
    (signal, subscription)
}

/// Flutter `_RenderSliverFloatingHeader` presentation state.
#[derive(Clone, Debug, Default)]
pub(super) struct FloatingHeaderState {
    last_scroll_offset: Option<f32>,
    /// Distance from the header's start to the viewport's start: zero when
    /// fully revealed, the extent (or more) when hidden.
    effective_scroll_offset: f32,
    snap: FloatingSnap,
}

#[derive(Clone, Debug, Default, PartialEq)]
enum FloatingSnap {
    #[default]
    Idle,
    /// The ticker starts on the first tick after the decision, as an
    /// `AnimationController.forward` does.
    Running {
        from: f32,
        target: f32,
        started_at: Option<Instant>,
        duration: Duration,
        curve: Curve,
    },
    /// The endpoint was applied; one presenting frame stays scheduled.
    Settling,
}

impl FloatingHeaderState {
    /// Drops a running snap, keeping the current presentation.
    pub(super) fn cancel_snap(&mut self) {
        self.snap = FloatingSnap::Idle;
    }

    fn is_snapping(&self) -> bool {
        !matches!(self.snap, FloatingSnap::Idle)
    }

    /// Flutter `isScrollingUpdate` when scrolling stops.
    fn begin_snap(
        &mut self,
        direction: UserScrollDirection,
        extent: f32,
        duration: Duration,
        curve: Curve,
        reduced_motion: bool,
    ) -> bool {
        let effective = self.effective_scroll_offset;
        let partially_visible = match direction {
            UserScrollDirection::Forward => effective > 0.,
            UserScrollDirection::Reverse => effective < extent,
            UserScrollDirection::Idle => true,
        };
        if !partially_visible {
            return false;
        }
        let target = if direction == UserScrollDirection::Forward {
            0.
        } else {
            extent
        };
        if reduced_motion {
            let changed = target != effective;
            self.effective_scroll_offset = target;
            self.snap = FloatingSnap::Settling;
            return changed;
        }
        self.snap = FloatingSnap::Running {
            from: effective,
            target,
            started_at: None,
            duration,
            curve,
        };
        false
    }

    /// Advances a running snap; the animation value replaces the effective
    /// offset, as the snap controller's listener does.
    fn tick(&mut self, now: Instant) -> bool {
        match &mut self.snap {
            FloatingSnap::Idle => false,
            FloatingSnap::Settling => {
                self.snap = FloatingSnap::Idle;
                false
            }
            FloatingSnap::Running {
                from,
                target,
                started_at,
                duration,
                curve,
            } => {
                let started = *started_at.get_or_insert(now);
                let elapsed = now.saturating_duration_since(started).as_secs_f32();
                let total = duration.as_secs_f32();
                let progress = if total > 0. {
                    (elapsed / total).clamp(0., 1.)
                } else {
                    1.
                };
                let value = if progress >= 1. {
                    *target
                } else {
                    f32::interpolate(*from, *target, curve.apply(progress))
                };
                if progress >= 1. {
                    self.snap = FloatingSnap::Settling;
                }
                let changed = value != self.effective_scroll_offset;
                self.effective_scroll_offset = value;
                changed
            }
        }
    }

    /// Flutter `_RenderSliverFloatingHeader.performLayout` effective offset.
    fn update(&mut self, scroll_offset: f32, extent: f32, direction: UserScrollDirection) -> f32 {
        let scroll_offset = scroll_offset.max(0.);
        let needs_update = self
            .last_scroll_offset
            .is_some_and(|last| scroll_offset < last || self.effective_scroll_offset < extent);
        if needs_update {
            let last = self.last_scroll_offset.unwrap_or(scroll_offset);
            // Positive while the header grows.
            let mut delta = last - scroll_offset;
            if direction == UserScrollDirection::Forward {
                if self.effective_scroll_offset > extent {
                    self.effective_scroll_offset = extent;
                }
            } else {
                delta = delta.min(0.);
            }
            self.effective_scroll_offset =
                (self.effective_scroll_offset - delta).clamp(0., scroll_offset);
        } else {
            self.effective_scroll_offset = scroll_offset;
        }
        self.last_scroll_offset = Some(scroll_offset);
        self.effective_scroll_offset
    }
}

#[derive(Clone, Default)]
pub(super) struct HeaderScrollState {
    last_scroll_offset: Option<f32>,
    effective_scroll_offset: f32,
    snap: HeaderSnapProgress,
}

impl HeaderScrollState {
    fn update(&mut self, scroll_offset: f32, extent: f32) -> f32 {
        self.update_with_floating_expansion(scroll_offset, extent, true)
    }

    fn update_with_floating_expansion(
        &mut self,
        scroll_offset: f32,
        extent: f32,
        allow_floating_expansion: bool,
    ) -> f32 {
        if let Some(previous) = self.last_scroll_offset {
            if scroll_offset != previous {
                // New scroll movement interrupts a running snap; the
                // animation's current presentation becomes the baseline the
                // delta continues from, so interruption never jumps.
                self.snap = HeaderSnapProgress::Idle;
            }
            // Hidden distance stops at the header extent. Accumulating the
            // rest of the document would delay revealing it on reversal.
            let delta = scroll_offset - previous;
            let delta = if allow_floating_expansion {
                delta
            } else {
                delta.max(0.)
            };
            self.effective_scroll_offset = (self.effective_scroll_offset + delta)
                .clamp(0., extent)
                .min(scroll_offset);
        } else {
            self.effective_scroll_offset = scroll_offset.min(extent);
        }
        self.last_scroll_offset = Some(scroll_offset);
        self.effective_scroll_offset
    }

    /// Flutter's persistent delegate keeps its full hidden scroll distance.
    /// A user reversal starts at the fully hidden edge, but an explicit
    /// show-on-screen tween begins at the stored distance, even far past it.
    fn update_persistent_offset(
        &mut self,
        scroll_offset: f32,
        max_extent: f32,
        allow_floating_expansion: bool,
    ) -> f32 {
        let previous = self.last_scroll_offset.replace(scroll_offset);
        if previous.is_some_and(|previous| scroll_offset != previous) {
            self.snap = HeaderSnapProgress::Idle;
        }
        if let Some(previous) = previous
            && (scroll_offset < previous || self.effective_scroll_offset < max_extent)
        {
            let mut delta = previous - scroll_offset;
            if allow_floating_expansion {
                self.effective_scroll_offset = self.effective_scroll_offset.min(max_extent);
            } else {
                delta = delta.min(0.);
            }
            self.effective_scroll_offset =
                (self.effective_scroll_offset - delta).clamp(0., scroll_offset);
        } else {
            self.effective_scroll_offset = scroll_offset;
        }
        self.effective_scroll_offset
    }

    /// Drops a running snap without touching the effective offset, so
    /// presentation falls back to whatever the scroll offset determines.
    pub(super) fn cancel_snap(&mut self) {
        self.snap = HeaderSnapProgress::Idle;
    }

    /// Applies the running snap's own target immediately and schedules the
    /// single presenting frame through the shared completion path. Used when
    /// reduced motion is enabled mid-flight; the endpoint selection is
    /// unchanged, only the interpolation is skipped.
    fn resolve_snap_immediately(&mut self, range: f32) -> bool {
        let HeaderSnapProgress::Running(run) = &self.snap else {
            return false;
        };
        let target = run.target.clamp(0., range);
        let changed = target != self.effective_scroll_offset;
        self.effective_scroll_offset = target;
        self.snap = HeaderSnapProgress::Settling;
        changed
    }

    /// Whether snap work remains: a running animation, or a completed one
    /// whose exact endpoint still needs one presenting frame.
    pub(super) fn is_snapping(&self) -> bool {
        matches!(
            self.snap,
            HeaderSnapProgress::Running(_) | HeaderSnapProgress::Settling
        )
    }

    /// Expands a floating header toward a reveal target. Flutter uses the
    /// same presentation animation for snapping and revealing; an in-flight
    /// animation is not retargeted by another show-on-screen request.
    fn request_reveal(&mut self, target: f32, options: &ShowOnScreen) -> bool {
        if target >= self.effective_scroll_offset
            || matches!(self.snap, HeaderSnapProgress::Running(_))
        {
            return false;
        }
        self.snap = HeaderSnapProgress::Running(HeaderSnapRun {
            from: self.effective_scroll_offset,
            target,
            started_at: None,
            duration: options.duration,
            curve: options.curve.clone(),
        });
        true
    }

    /// Consumes pending scroll activity and advances snap presentation.
    ///
    /// `spec` carries the header's snap configuration and live snap range;
    /// `frame` is the last layout's paint/overlap/scroll snapshot. A new
    /// activity cancels running and settling work first — even when the
    /// offset has not moved — while preserving the current presentation as
    /// the baseline later movement continues from. A run starts only from an
    /// actual scroll-end signal while the header is partially revealed and
    /// free of leading overscroll — never from an unchanged offset. The
    /// revealed half (or more) animates to fully revealed; the hidden half
    /// animates to fully hidden, clamped to the scrolled distance the scroll
    /// state itself enforces. Under reduced motion the same endpoint
    /// resolves immediately through the shared completion path instead of
    /// interpolating: no animation runs, but the endpoint is still presented
    /// exactly before scheduling goes idle. The logical scroll extent and
    /// controller offset are untouched: only the effective (presentation)
    /// offset moves, and on completion it equals the endpoint exactly so
    /// later scrolls continue coherently. Returns whether the effective
    /// offset moved.
    pub(super) fn advance_snap(
        &mut self,
        now: Instant,
        activity: HeaderSnapActivity,
        spec: HeaderSnapSpec,
        frame: HeaderSnapFrame,
        reduced_motion: bool,
    ) -> bool {
        if activity == HeaderSnapActivity::Started {
            self.snap = HeaderSnapProgress::Idle;
            return false;
        }
        let range = spec.range.max(0.);
        // Enabling reduced motion mid-flight resolves the run's own target
        // on this tick instead of interpolating toward it.
        if reduced_motion && matches!(self.snap, HeaderSnapProgress::Running(_)) {
            return self.resolve_snap_immediately(range);
        }
        if matches!(
            activity,
            HeaderSnapActivity::Ended | HeaderSnapActivity::EndedDirected(_)
        ) && spec.enabled
            && spec.floating
            && range > 0.
            && frame.overlap >= 0.
            && frame.scroll.is_finite()
        {
            let visible = (frame.paint - spec.pinned).clamp(0., range);
            // The hidden edge can never lie past the scrolled distance:
            // scroll-driven presentation clamps hidden distance to it, so a
            // target past it would fight every layout back. When the header
            // is already maximally hidden for its offset, the target equals
            // the current presentation and no run starts.
            let opening = match activity {
                HeaderSnapActivity::EndedDirected(direction) => direction < 0,
                _ => visible >= range / 2.,
            };
            let target = if opening {
                0.
            } else {
                range.min(frame.scroll).max(0.)
            };
            let from = self.effective_scroll_offset.clamp(0., range);
            if target == from {
                self.snap = HeaderSnapProgress::Idle;
            } else if reduced_motion {
                self.effective_scroll_offset = target;
                self.snap = HeaderSnapProgress::Settling;
                return true;
            } else {
                self.snap = HeaderSnapProgress::Running(HeaderSnapRun {
                    from,
                    target,
                    started_at: Some(now),
                    duration: spec.duration,
                    curve: spec.curve,
                });
            }
        }
        let HeaderSnapProgress::Running(run) = &mut self.snap else {
            if matches!(self.snap, HeaderSnapProgress::Settling) {
                self.snap = HeaderSnapProgress::Idle;
            }
            return false;
        };
        let target = run.target.clamp(0., range);
        let started_at = *run.started_at.get_or_insert(now);
        let elapsed = now.saturating_duration_since(started_at);
        let progress = if run.duration.is_zero() {
            1.
        } else {
            (elapsed.as_secs_f32() / run.duration.as_secs_f32()).clamp(0., 1.)
        };
        let value = if progress >= 1. {
            target
        } else {
            f32::interpolate(run.from, target, run.curve.apply(progress))
        };
        let changed = value != self.effective_scroll_offset;
        self.effective_scroll_offset = value;
        if progress >= 1. {
            self.snap = HeaderSnapProgress::Settling;
        }
        changed
    }
}

/// Neutral snap timing: one fixed duration and curve shared by every floating
/// header, so snapping stays a presentation policy rather than per-header
/// configuration.
const HEADER_SNAP_DURATION: Duration = Duration::from_millis(300);

/// Unconsumed scroll-activity signal for snap decisions. Each event
/// overwrites the previous one, which preserves ordering across frames: End
/// followed by Start leaves `Started` (no snap may begin inside the new
/// activity), while Start followed by End leaves `Ended` (a fresh endpoint
/// decision runs).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum HeaderSnapActivity {
    /// No unconsumed activity transition.
    #[default]
    None,
    /// A scroll activity began: cancel snap work, start nothing.
    Started,
    /// A scroll activity ended: a partially revealed header may snap.
    Ended,
    /// Persistent headers choose the last user direction, not the
    /// midpoint of the visible range. Negative is toward the leading edge.
    EndedDirected(i8),
}

/// Mutually exclusive snap presentation states. A running animation carries
/// its start presentation, resolved target, and timing together; there are no
/// partially valid flag combinations.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) enum HeaderSnapProgress {
    /// No snap animation; presentation follows scroll deltas.
    #[default]
    Idle,
    /// A snap animation is driving the effective offset.
    Running(HeaderSnapRun),
    /// The animation reached its endpoint exactly on the last tick. One more
    /// frame stays scheduled so the exact endpoint is laid out and presented
    /// before the state returns to idle; without it the completing tick would
    /// mark layout dirty while reporting no active animation, and no frame
    /// would present the endpoint.
    Settling,
}

/// One snap animation: where presentation started, the resolved absolute
/// effective target, and when/how fast it gets there. The target is resolved
/// against the live range every tick, so geometry changes retarget the run
/// instead of stranding it past a new edge.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct HeaderSnapRun {
    from: f32,
    target: f32,
    started_at: Option<Instant>,
    duration: Duration,
    curve: Curve,
}

/// A header's snap configuration plus its live snap range for one tick.
#[derive(Clone, Debug)]
pub(super) struct HeaderSnapSpec {
    /// Snap animation timing for this header.
    pub(super) duration: Duration,
    /// Snap animation curve for this header.
    pub(super) curve: Curve,
    /// The descriptor enabled snapping.
    pub(super) enabled: bool,
    /// The behavior presents a floating range (Floating or FloatingPinned).
    pub(super) floating: bool,
    /// Snap travel: the full extent for Floating, the collapse range for
    /// FloatingPinned.
    pub(super) range: f32,
    /// The minimum that stays visible and is excluded from snap travel (the
    /// pinned minimum for FloatingPinned, zero for Floating).
    pub(super) pinned: f32,
}

/// The last layout's paint/overlap snapshot a snap tick decides from.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct HeaderSnapFrame {
    /// Painted extent of the last layout.
    pub(super) paint: f32,
    /// Constraint overlap of the last layout; negative means leading
    /// overscroll is presenting instead.
    pub(super) overlap: f32,
    /// Scroll offset the last layout ran under; hidden targets can never
    /// exceed it, since scroll-driven presentation clamps hidden distance to
    /// the scrolled distance.
    pub(super) scroll: f32,
}

/// Creates the shared scroll-activity signal and its controller subscription
/// for a header that can snap. The listener records actual scroll-activity
/// `Start` and `End` transitions, each overwriting the previous one, so an
/// `End` stranded inside a newer activity can never start a snap; starting
/// from unchanged offsets is never inferred. Pass `false` unless snapping
/// can engage, so inert headers keep their existing behavior exactly. The
/// returned subscription must be retained by the render sliver: dropping it
/// unsubscribes, so disposal stops snap signals without further cleanup.
pub(super) fn snap_activity_subscription(
    controller: &ScrollController,
    enabled: bool,
    use_user_direction: bool,
) -> (
    Rc<Cell<HeaderSnapActivity>>,
    Option<ScrollNotificationSubscription>,
) {
    let activity = Rc::new(Cell::new(HeaderSnapActivity::None));
    let subscription = enabled.then(|| {
        let activity = activity.clone();
        let directed = use_user_direction || controller.nested_outer_coordinator().is_some();
        let direction = Cell::new(0);
        controller.add_notification_listener(move |notification| {
            match notification.kind {
                ScrollNotificationType::Start => {
                    direction.set(0);
                    activity.set(HeaderSnapActivity::Started);
                }
                ScrollNotificationType::UserScroll if directed && notification.delta != 0. => {
                    direction.set(if notification.delta < 0. { -1 } else { 1 });
                }
                ScrollNotificationType::End => {
                    activity.set(match direction.get() {
                        direction if directed && direction != 0 => {
                            HeaderSnapActivity::EndedDirected(direction)
                        }
                        _ => HeaderSnapActivity::Ended,
                    });
                }
                _ => {}
            }
            false
        })
    });
    (activity, subscription)
}

fn floating_geometry(
    constraints: SliverConstraints,
    extent: f32,
    effective_offset: f32,
    layout_follows_paint: bool,
) -> SliverGeometry {
    let scroll_offset = constraints.scroll_offset;
    let effective_remaining_paint_extent =
        (constraints.remaining_paint_extent - constraints.overlap).max(0.);
    let paint_extent = (extent - effective_offset)
        .max(0.)
        .min(effective_remaining_paint_extent);
    // Flutter: `Overlay` keeps the scroll-driven layout extent, `Scroll` lays
    // out the header at its visible paint extent (widgets/sliver_floating_header.dart:209-249).
    let layout_extent = if layout_follows_paint {
        paint_extent
    } else {
        (extent - scroll_offset)
            .clamp(0., effective_remaining_paint_extent)
            .min(paint_extent)
    };
    SliverGeometry {
        scroll_extent: extent,
        paint_extent,
        layout_extent,
        max_paint_extent: extent,
        max_scroll_obstruction_extent: 0.,
        hit_test_extent: paint_extent,
        paint_origin: constraints.overlap.min(0.),
        cache_extent: if layout_extent > 0. {
            (-constraints.cache_origin + layout_extent).max(0.)
        } else {
            0.
        },
        visible: paint_extent > 0.,
        has_visual_overflow: true,
        scroll_offset_correction: None,
    }
}

impl RenderSliver for FloatingHeaderRenderSliver {
    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        SliverScrollDependency::ScrollOffset
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let extent = self.extent.get().max(0.);
        let scroll_offset = constraints.scroll_offset;
        // A scroll end observed since the last frame decides its snap from
        // the previous layout's presentation, as Flutter's listener does.
        self.consume_activity();
        let direction = self.signal.get().layout_direction();
        let effective_offset = self.scroll_state.update(scroll_offset, extent, direction);
        let geometry = floating_geometry(
            constraints,
            extent,
            effective_offset,
            self.snap_mode == FloatingHeaderSnapMode::Scroll,
        );
        // Flutter places the child at `min(0, paintExtent - childExtent)`.
        let effective_offset = effective_offset.clamp(0., extent);
        SliverLayout {
            geometry,
            // The sequence converts this back through the viewport transform.
            // `extent - effective` is not a normal flow offset: it exposes
            // the child at the leading edge while the header is floating.
            children: vec![SliverChildLayout {
                id: SliverChildId(0),
                widget: self.child.clone(),
                semantic_index: None,
                offset: f64::from(scroll_offset) - f64::from(effective_offset),
                cross_offset: 0.,
                constraints: sliver_child_constraints(
                    constraints.axis,
                    constraints.cross_axis_extent,
                    None,
                ),
                extent,
                placement: SliverChildPlacement::Floating,
            }],
            absorbed_overlap: (geometry.paint_extent - geometry.layout_extent).max(0.),
        }
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        if child.0 != 0 || !extent.is_finite() || extent < 0. {
            return false;
        }
        let extent = extent.max(0.);
        if (self.extent.get() - extent).abs() <= f32::EPSILON {
            return false;
        }
        self.extent.set(extent);
        true
    }

    fn tick(&mut self, now: Instant) -> bool {
        let decided = self.consume_activity();
        self.scroll_state.tick(now) || decided
    }

    fn is_animating(&self) -> bool {
        self.scroll_state.is_snapping() || self.signal.get().pending != HeaderSnapActivity::None
    }

    fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion.set(reduced);
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

impl RenderSliver for HeaderRenderSliver {
    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let geometry = if self.pinned {
            pinned_geometry(constraints, self.extent, self.extent, self.extent)
        } else {
            // Flutter's scrolling persistent header always reports visual
            // overflow ("conservatively say we do have overflow").
            SliverGeometry {
                has_visual_overflow: true,
                ..SliverGeometry::from_scroll_extent(constraints, self.extent)
            }
        };
        SliverLayout {
            geometry,
            children: vec![SliverChildLayout {
                id: SliverChildId(0),
                widget: self.child.clone().with_sliver_scroll_exclusion(self.pinned),
                semantic_index: None,
                offset: 0.,
                cross_offset: 0.,
                constraints: sliver_child_constraints(
                    constraints.axis,
                    constraints.cross_axis_extent,
                    Some(self.extent),
                ),
                extent: self.extent,
                placement: if self.pinned {
                    SliverChildPlacement::Pinned
                } else {
                    SliverChildPlacement::Flow
                },
            }],
            absorbed_overlap: (geometry.paint_extent - geometry.layout_extent).max(0.),
        }
    }
}

/// Last mounted child size and orientation at the header's paint edge.
#[derive(Clone, Copy, Debug)]
pub(super) struct HeaderRevealFrame {
    axis: Axis,
    reverse: bool,
    extent: f32,
}

/// Flutter resizing headers measure prototypes and give the visible child
/// a range, rather than forcing the full range used by explicit extents.
pub(super) struct ResizingHeaderPrototypes {
    minimum: Option<PrototypeExtent>,
    maximum: Option<PrototypeExtent>,
    dimensions: Option<(Axis, f32)>,
    dry_maximum: Option<f32>,
    dry_maximum_stale: bool,
    measuring_dry_maximum: bool,
    requested: Option<Constraints>,
    presented: Option<(Constraints, f32)>,
    estimated_presentation: f32,
}

impl ResizingHeaderPrototypes {
    const MINIMUM: SliverChildId = SliverChildId::HEADER_MINIMUM;
    const MAXIMUM: SliverChildId = SliverChildId::HEADER_MAXIMUM;
    const CHILD: SliverChildId = SliverChildId(0);

    pub(super) fn new(minimum: Option<Widget>, maximum: Option<Widget>) -> Self {
        Self {
            minimum: minimum.map(PrototypeExtent::new),
            maximum: maximum.map(PrototypeExtent::new),
            dimensions: None,
            dry_maximum: None,
            dry_maximum_stale: true,
            measuring_dry_maximum: false,
            requested: None,
            presented: None,
            estimated_presentation: 0.,
        }
    }

    fn prepare(&mut self, constraints: SliverConstraints, child: &Widget) -> (f32, f32) {
        let dimensions = Some((constraints.axis, constraints.cross_axis_extent));
        if self.dimensions != dimensions {
            self.dimensions = dimensions;
            self.dry_maximum_stale = true;
            self.presented = None;
        }
        self.measuring_dry_maximum = self.maximum.is_none() && self.dry_maximum_stale;
        let minimum = self
            .minimum
            .as_ref()
            .map_or(0., |p| p.extent(constraints.axis));
        let maximum = self.maximum.as_ref().map_or_else(
            || {
                self.dry_maximum
                    .or_else(|| widget_main_extent_hint(child, constraints.axis))
                    .unwrap_or(0.)
            },
            |p| p.extent(constraints.axis),
        );
        (minimum, maximum)
    }

    fn visible_child_layout(
        &mut self,
        axis: Axis,
        cross: f32,
        minimum: f32,
        maximum: f32,
    ) -> (Constraints, f32) {
        let loose = self.measuring_dry_maximum;
        let (min, max) = if loose {
            (0., f32::INFINITY)
        } else {
            (minimum, maximum)
        };
        let constraints = match axis {
            Axis::Vertical => Constraints::new(cross, cross, min, max),
            Axis::Horizontal => Constraints::new(min, max, cross, cross),
        };
        self.requested = Some(constraints);
        let extent = self
            .presented
            .filter(|(last, _)| *last == constraints)
            .map_or(maximum, |(_, extent)| extent);
        self.estimated_presentation = extent;
        (constraints, extent)
    }

    fn record(&mut self, child: SliverChildId, extent: f32) -> bool {
        match child {
            Self::MINIMUM => self.minimum.as_mut().is_some_and(|p| p.record(extent)),
            Self::MAXIMUM => self.maximum.as_mut().is_some_and(|p| p.record(extent)),
            Self::CHILD if self.measuring_dry_maximum => {
                self.dry_maximum = Some(finite_non_negative(extent));
                self.dry_maximum_stale = false;
                // Even an unchanged size must transition out of dry-only
                // measurement and restore the real child's placement.
                true
            }
            Self::CHILD => {
                let Some(requested) = self.requested else {
                    return false;
                };
                let extent = finite_non_negative(extent);
                self.presented = Some((requested, extent));
                // A local rebuild can invalidate the natural size while
                // this old bound still clamps the child's new size. Do not
                // mistake that unchanged presentation for settled geometry.
                self.estimated_presentation != extent
                    || (self.maximum.is_none() && self.dry_maximum_stale)
            }
            _ => false,
        }
    }

    fn append_prototypes(
        &self,
        layout: &mut Vec<SliverChildLayout>,
        constraints: SliverConstraints,
    ) {
        for (id, prototype) in [
            (Self::MINIMUM, &self.minimum),
            (Self::MAXIMUM, &self.maximum),
        ] {
            if let Some(prototype) = prototype {
                let mut child = prototype.child(constraints);
                child.id = id;
                layout.push(child);
            }
        }
    }
}

/// Measured presentation of a persistent delegate with a loose
/// main-axis cap. Its scroll extent is still independent of the child's size.
#[derive(Clone, Copy)]
pub(super) struct PersistentDelegatePresentation {
    constraints: Constraints,
    extent: f32,
    measured: bool,
}

pub(super) struct ResizingHeaderRenderSliver {
    pub(super) child: Widget,
    pub(super) delegate: Option<crate::scrolling::PersistentHeaderBuilder>,
    // The retained child descriptor already holds the result of this sample.
    pub(super) delegate_sample: Option<(f32, bool)>,
    pub(super) delegate_presentation: Option<PersistentDelegatePresentation>,
    pub(super) min_extent: f32,
    pub(super) max_extent: f32,
    pub(super) prototypes: Option<Box<ResizingHeaderPrototypes>>,
    pub(super) scroll_behavior: SliverHeaderScrollBehavior,
    pub(super) overscroll_behavior: SliverHeaderOverscrollBehavior,
    pub(super) scroll_state: HeaderScrollState,
    pub(super) snap: bool,
    pub(super) snap_duration: Duration,
    pub(super) snap_curve: Curve,
    /// Flutter persistent headers float during user scrolling, not just
    /// because a programmatic jump moves closer to the header.
    pub(super) persistent_controller: Option<ScrollController>,
    pub(super) reveal_configuration: Option<PersistentHeaderShowOnScreenConfiguration>,
    pub(super) stretch_configuration: Option<OverScrollHeaderStretchConfiguration>,
    pub(super) last_configured_stretch: f32,
    pub(super) reveal_frame: Option<HeaderRevealFrame>,
    /// Last reduced-motion policy stamped by the owning delegate. The tree
    /// pushes the retained environment value before every tick, so fresh
    /// render slivers observe the current policy on their first decision
    /// without any rebuild or replacement.
    pub(super) reduced_motion: Cell<bool>,
    pub(super) snap_frame: Cell<HeaderSnapFrame>,
    pub(super) snap_activity: Rc<Cell<HeaderSnapActivity>>,
    /// Owns the scroll-activity listener while snapping can engage. Never read:
    /// dropping the subscription unsubscribes, so disposal stops snap
    /// triggers without further cleanup. `None` when snapping cannot engage.
    pub(super) _snap_subscription: Option<ScrollNotificationSubscription>,
}

/// Lifecycle of a naturally measured header's logical extent.
///
/// Validity depends on the actual measurement inputs, not on position or
/// type correspondence:
///
/// - An unverified estimate seeds the first frame so a new header has
///   geometry before its child is measured. It never authorizes stretched
///   presentation: estimates always measure unbounded first, so a header
///   created during overscroll establishes its true natural size instead of
///   mistaking stretched visuals (or a blind default) for logical extent.
/// - A validated measurement is tied to the cross-axis extent it was recorded
///   under (wrapping content re-flows when the viewport width changes). A
///   cross change demotes it back to an estimate for unbounded revalidation,
///   including mid-overscroll; any genuine range change then settles through
///   Scroll's documented extent policy.
/// - Transferred measurements arrive as estimate seeds, never as validity:
///   matching positions and types prove nothing about current content, so
///   every seed revalidates unbounded before stretched presentation applies.
///   Seeding with the predecessor's validated value (rather than a blind
///   hint) keeps equivalent replacements range-stable through validation,
///   while changed content authoritatively re-establishes itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum NaturalHeaderExtent {
    /// Unverified first estimate: a transferred predecessor value or a child
    /// hint / lazy default. Always measures unbounded next.
    Estimate(f32),
    /// Validated by retained child measurement under the recorded cross-axis
    /// extent.
    Measured { natural: f32, cross: f32 },
}

/// Whether the most recent layout presented stretched visuals.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum HeaderPresentation {
    /// Normal presentation; child measurements describe logical extent.
    #[default]
    Settled,
    /// Leading overscroll presentation; child measurements are transient.
    Stretched,
}

/// Retained naturally measured header with optional leading stretch.
///
/// Only unbounded child measurements may establish or update the measured
/// extent. Stretched (tight) samples are presentation-only and can never
/// accumulate into the logical scroll range: tight totals conflate natural
/// size with transient overscroll, so they carry no validity signal. A
/// revision-driven descendant rebuild demotes back to an estimate instead,
/// so in-place content changes revalidate unbounded even mid-overscroll;
/// the tight presentation still resolves the live-measured bottom with the
/// toolbar taking the remainder every pass.
pub(super) struct NaturalHeaderRenderSliver {
    pub(super) child: Widget,
    pub(super) scroll_behavior: SliverHeaderScrollBehavior,
    pub(super) overscroll_behavior: SliverHeaderOverscrollBehavior,
    pub(super) extent: Cell<NaturalHeaderExtent>,
    pub(super) presentation: Cell<HeaderPresentation>,
    pub(super) last_cross: Cell<f32>,
    pub(super) sample_unbounded: Cell<bool>,
    pub(super) scroll_state: HeaderScrollState,
    pub(super) snap: bool,
    /// Last reduced-motion policy stamped by the owning delegate. The tree
    /// pushes the retained environment value before every tick, so fresh
    /// render slivers observe the current policy on their first decision
    /// without any rebuild or replacement.
    pub(super) reduced_motion: Cell<bool>,
    pub(super) snap_frame: Cell<HeaderSnapFrame>,
    pub(super) snap_activity: Rc<Cell<HeaderSnapActivity>>,
    /// Owns the scroll-activity listener while snapping can engage. Never read:
    /// dropping the subscription unsubscribes, so disposal stops snap
    /// triggers without further cleanup. `None` when snapping cannot engage.
    pub(super) _snap_subscription: Option<ScrollNotificationSubscription>,
}

impl NaturalHeaderRenderSliver {
    /// Compatibility and invalidation rules for transfer across descriptor
    /// updates (applied pairwise by sliver position). Returns whether any
    /// state was adopted.
    ///
    /// - A predecessor's latest number is adopted only as an unverified
    ///   estimate seed, never as validity — even for identical positions and
    ///   types. The seed revalidates unbounded, so equivalent replacements
    ///   stay range-stable while changed content cannot retain a stale
    ///   measurement. Seeding from the predecessor (rather than a blind
    ///   hint) also survives a drain demotion that ran moments earlier on
    ///   the old delegate during the same update.
    /// - Reversal tracking transfers only when `scroll_behavior` is identical,
    ///   since it defines the effective-offset range semantics.
    /// - Stretched presentation is never inherited; it recomputes from live
    ///   overlap on the next layout.
    pub(super) fn adopt_compatible_state(&mut self, previous: &Self) -> bool {
        let mut adopted = false;
        let seed = match previous.extent.get() {
            NaturalHeaderExtent::Estimate(estimate) => estimate,
            NaturalHeaderExtent::Measured { natural, .. } => natural,
        }
        .max(0.);
        // A never-measured predecessor carries no information beyond the
        // fresh hint seed unless invalidation demoted it — but a demoted
        // seed is exactly as good, so adopt uniformly and revalidate.
        if !matches!(self.extent.get(), NaturalHeaderExtent::Estimate(current) if (current - seed).abs() <= f32::EPSILON)
        {
            self.extent.set(NaturalHeaderExtent::Estimate(seed));
            adopted = true;
        }
        if self.scroll_behavior == previous.scroll_behavior {
            self.scroll_state = previous.scroll_state.clone();
            adopted = true;
        }
        // A running snap never transfers: replacement always re-seeds the
        // extent to an unverified estimate, so the snap range basis is
        // uncertain until revalidation. Presentation falls back to whatever
        // the scroll offset determines, which is always coherent.
        self.scroll_state.cancel_snap();
        adopted
    }
}

pub(super) struct FillRemainingRenderSliver {
    pub(super) child: Widget,
    pub(super) has_scroll_body: bool,
    pub(super) fill_overscroll: bool,
}

impl FillRemainingRenderSliver {
    /// Flutter's `RenderSliverFillRemainingAndOverscroll`: the child fills the
    /// remaining space plus any overscroll area, with a minimum of the
    /// remaining extent and a maximum that includes overscroll.
    fn overscroll_layout(&self, constraints: SliverConstraints, extent: f32) -> SliverLayout {
        // The viewport caps the paint budget at its own extent; past this
        // sliver's leading edge, the clipped part of the child is carried in
        // scroll_offset. Keep that part in the child's layout budget so its
        // visible trailing edge can still reach the end of the viewport.
        let max_extent = (constraints.remaining_paint_extent - constraints.overlap.min(0.)
            + constraints.scroll_offset)
            .max(extent);
        let paint_extent = max_extent.min(constraints.remaining_paint_extent).max(0.);
        let mut geometry = SliverGeometry::from_scroll_extent(constraints, extent);
        geometry.paint_extent = paint_extent;
        geometry.layout_extent = paint_extent;
        geometry.hit_test_extent = paint_extent;
        geometry.max_paint_extent = max_extent;
        geometry.visible = paint_extent > 0.;
        let cross = constraints.cross_axis_extent.max(0.);
        let child_constraints = match constraints.axis {
            Axis::Vertical => Constraints::new(cross, cross, extent, max_extent),
            Axis::Horizontal => Constraints::new(extent, max_extent, cross, cross),
        };
        SliverLayout {
            geometry,
            children: vec![SliverChildLayout {
                id: SliverChildId(0),
                widget: self.child.clone(),
                semantic_index: None,
                offset: 0.,
                cross_offset: 0.,
                constraints: child_constraints,
                extent: max_extent,
                placement: SliverChildPlacement::Flow,
            }],
            absorbed_overlap: 0.,
        }
    }
}

impl RenderSliver for FillRemainingRenderSliver {
    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let child_hint = widget_main_extent_hint(&self.child, constraints.axis).unwrap_or(0.);
        let remaining_extent =
            (constraints.viewport_main_axis_extent - constraints.preceding_scroll_extent).max(0.);
        if !self.has_scroll_body && self.fill_overscroll {
            return self.overscroll_layout(constraints, remaining_extent.max(child_hint));
        }
        let extent = if self.has_scroll_body {
            (constraints.remaining_paint_extent - constraints.overlap.min(0.)).max(0.)
        } else {
            // Flutter's RenderSliverFillRemaining recomputes the extent from the
            // current remaining space and the child's intrinsic size on every
            // layout (rendering/sliver_fill.dart:154-166). Carrying the previous
            // extent forward would keep a stale maximum after content above shrinks.
            remaining_extent.max(child_hint)
        };
        let (geometry, child_constraints) = if self.has_scroll_body {
            // A scroll body claims one viewport of scroll range, independently
            // of the part that can paint in this frame. At the trailing cache
            // boundary, lay out the hidden child loosely in the cache budget
            // rather than collapsing it until it is on screen.
            let scroll_extent = constraints.viewport_main_axis_extent;
            let cache_extent = calculate_cache_offset(constraints, 0., scroll_extent);
            let (start, end) = constraints.visible_interval(extent);
            let paint_extent = end - start;
            let max_extent = if extent == 0. { cache_extent } else { extent };
            let cross = constraints.cross_axis_extent;
            let child_constraints = match constraints.axis {
                Axis::Vertical => Constraints::new(cross, cross, extent, max_extent),
                Axis::Horizontal => Constraints::new(extent, max_extent, cross, cross),
            };
            let geometry = SliverGeometry {
                scroll_extent,
                paint_extent,
                layout_extent: paint_extent,
                max_paint_extent: paint_extent,
                hit_test_extent: paint_extent,
                cache_extent,
                visible: paint_extent > 0.,
                has_visual_overflow: extent > constraints.remaining_paint_extent
                    || constraints.scroll_offset > 0.,
                ..SliverGeometry::ZERO
            };
            (geometry, child_constraints)
        } else {
            (
                SliverGeometry::from_scroll_extent(constraints, extent),
                sliver_child_constraints(
                    constraints.axis,
                    constraints.cross_axis_extent,
                    Some(extent),
                ),
            )
        };
        SliverLayout {
            geometry,
            children: vec![SliverChildLayout {
                id: SliverChildId(0),
                widget: self.child.clone(),
                semantic_index: None,
                // The parent sequence contributes the preceding scroll
                // extent; a sliver child is always positioned in this
                // sliver's local coordinate space.
                offset: 0.,
                cross_offset: 0.,
                constraints: child_constraints,
                extent,
                placement: SliverChildPlacement::Flow,
            }],
            absorbed_overlap: 0.,
        }
    }

    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        // A scroll body consumes the current paint budget, and a stretching
        // child follows that budget through overscroll. Rematerializing the
        // cache is not required for either size to change. Ordinary static
        // fill depends on the preceding scroll extent, not the current offset.
        if self.has_scroll_body || self.fill_overscroll {
            SliverScrollDependency::ScrollOffset
        } else {
            SliverScrollDependency::CacheWindow
        }
    }
}

pub(super) struct ViewportExtentRenderSliver {
    pub(super) item_count: usize,
    pub(super) open_end_lower_bound: Option<usize>,
    pub(super) children: Option<Rc<Vec<Widget>>>,
    pub(super) builder: Option<LazyBoxBuilder>,
    pub(super) find_child_index: Option<FindChildIndex>,
    pub(super) widgets: FastHashMap<usize, Widget>,
    pub(super) viewport_fraction: f32,
    pub(super) fallback_extent: f32,
    /// Flutter `SliverFillViewport.padEnds`.
    pub(super) pad_ends: bool,
    pub(super) allow_implicit_scrolling: bool,
}

impl ViewportExtentRenderSliver {
    fn build_child(&self, index: usize) -> Option<Widget> {
        self.children
            .as_ref()
            .and_then(|children| children.get(index).cloned())
            .or_else(|| {
                self.builder
                    .as_ref()
                    .and_then(|builder| builder.build(index))
            })
    }

    fn child_widget(&mut self, index: usize) -> Widget {
        if let Some(widget) = self.widgets.get(&index) {
            return widget.clone();
        }
        let widget = self
            .build_child(index)
            .expect("page index covered by the active range");
        self.widgets.insert(index, widget.clone());
        widget
    }

    fn adopt_keyed_keep_alives(&mut self, previous: &Self, probes: &mut u64) {
        let find_index = self.find_child_index.clone();
        let children = self.children.clone();
        let static_indices = std::cell::OnceCell::<HashMap<WidgetKey, usize>>::new();
        // An app callback observes the previous cache in original index
        // order. For static children only parked-state candidates need a
        // lookup; construct the key map once, and only if one has a key.
        let mut indices: Vec<_> = previous
            .widgets
            .iter()
            .filter_map(|(&index, widget)| {
                (find_index.is_some() || widget.keep_alive_request()).then_some(index)
            })
            .collect();
        indices.sort_unstable();
        for index in indices {
            let old = &previous.widgets[&index];
            let destination = old
                .key()
                .and_then(|key| {
                    if let Some(find) = &find_index {
                        return super::child_delegates::lookup_child_index(find, key);
                    }
                    let children = children.as_ref()?;
                    static_indices
                        .get_or_init(|| {
                            children
                                .iter()
                                .enumerate()
                                .filter_map(|(i, child)| Some((child.key()?.clone(), i)))
                                .collect()
                        })
                        .get(key)
                        .copied()
                })
                .unwrap_or(index);
            if !old.keep_alive_request()
                || destination >= self.item_count
                || self.widgets.contains_key(&destination)
            {
                continue;
            }
            *probes += 1;
            let Some(widget) = self.build_child(destination) else {
                continue;
            };
            if widget.key() == old.key()
                && std::mem::discriminant(widget.kind()) == std::mem::discriminant(old.kind())
            {
                self.widgets.insert(
                    destination,
                    transfer_retained_keep_alive_sources(widget, old, true),
                );
            }
        }
    }
}

impl RenderSliver for ViewportExtentRenderSliver {
    fn update_child_retention(
        &mut self,
        child: SliverChildId,
        grid_tile: Option<usize>,
        source: super::SliverKeepAliveSource,
        keep_alive: bool,
    ) -> bool {
        grid_tile.is_none()
            && child.item_index().is_some_and(|index| {
                set_cached_keep_alive(&mut self.widgets, index, source, keep_alive)
            })
    }

    fn has_open_trailing_extent(&self) -> bool {
        self.open_end_lower_bound.is_some()
    }

    fn child_count(&self) -> Option<usize> {
        self.open_end_lower_bound
            .is_none()
            .then_some(self.item_count)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        if self.allow_implicit_scrolling {
            SliverScrollDependency::CacheWindow
        } else {
            // The visiting interval can cross a page boundary without
            // invalidating the cached materialization range.
            SliverScrollDependency::ScrollOffset
        }
    }

    fn viewport_pads_ends(&self) -> Option<bool> {
        Some(self.pad_ends)
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let viewport_extent =
            fill_viewport_extent(constraints.viewport_main_axis_extent, self.fallback_extent);
        let extent = (viewport_extent * self.viewport_fraction).max(0.);
        // Flutter `_SliverFractionalPadding`: with `padEnds`, the first and
        // last pages are inset by half the space a page leaves unused, so
        // they can be centered.
        let pad = if self.pad_ends {
            viewport_extent * ((1. - self.viewport_fraction).clamp(0., 1.) / 2.)
        } else {
            0.
        };
        let visible_start = (constraints.scroll_offset - pad).max(0.);
        let visible_end = visible_start + viewport_extent;
        let cache_start = (constraints.scroll_offset + constraints.cache_origin - pad).max(0.);
        let cache_end = (constraints.scroll_offset
            + constraints.cache_origin
            + constraints.remaining_cache_extent
            - pad)
            .max(cache_start);
        let (metrics, range) = loop {
            let metrics = FixedExtentSliverMetrics::new(self.item_count, f64::from(extent));
            let range = metrics.cache_range_with_exact_edges(cache_start, cache_end, || {
                let raw_start = f64::from(constraints.scroll_offset)
                    + f64::from(constraints.cache_origin)
                    - f64::from(pad);
                let start = raw_start.max(0.);
                let end = (raw_start + f64::from(constraints.remaining_cache_extent)).max(start);
                (start, end)
            });
            if let Some(builder) = self.builder.as_ref()
                && let Some(end) = builder.materialize_until_end(range.clone(), &mut self.widgets)
            {
                self.item_count = match self.open_end_lower_bound.take() {
                    Some(known) if end == range.start => {
                        builder.resolve_contiguous_end(known.min(end), end, &mut self.widgets)
                    }
                    _ => end,
                };
            } else {
                if let Some(known) = self.open_end_lower_bound.as_mut()
                    && !range.is_empty()
                {
                    *known = (*known).max(range.end);
                }
                break (metrics, range);
            }
        };
        let total = metrics.max_scroll_extent() as f32 + 2. * pad;
        let geometry = fixed_extent_geometry(constraints, total, &metrics, &range, pad);
        let parked = retain_fixed_cache(&mut self.widgets, &range, self.item_count);
        let children = fixed_cache_slots(range, &parked)
            .map(|(index, placement)| {
                let start = metrics.index_to_layout_offset(index);
                let mut widget = self.child_widget(index);
                if !self.allow_implicit_scrolling
                    && (start >= f64::from(visible_end)
                        || start + f64::from(extent) <= f64::from(visible_start))
                {
                    // Do not park or replace the page: its identity, paint,
                    // focus and retained cache membership stay unchanged.
                    widget = widget.exclude_semantics();
                }
                SliverChildLayout {
                    id: SliverChildId::list_item(index),
                    widget,
                    semantic_index: Some(index),
                    offset: f64::from(pad) + start,
                    cross_offset: 0.,
                    constraints: sliver_child_constraints(
                        constraints.axis,
                        constraints.cross_axis_extent,
                        Some(extent),
                    ),
                    extent,
                    placement,
                }
            })
            .collect();
        SliverLayout {
            geometry,
            children,
            absorbed_overlap: 0.,
        }
    }
}

impl RenderSliver for ResizingHeaderRenderSliver {
    fn persistent_header_settings(&self) -> Option<PersistentHeaderLayoutSettings> {
        Some(PersistentHeaderLayoutSettings {
            stretch_trigger_offset: self
                .stretch_configuration
                .as_ref()
                .map(OverScrollHeaderStretchConfiguration::stretch_trigger_offset),
            show_on_screen: self.reveal_configuration,
        })
    }

    fn reveal_child(
        &mut self,
        child: SliverChildId,
        rect: Rect,
        options: &ShowOnScreen,
    ) -> Option<Rect> {
        let frame = self.reveal_frame?;
        if child != SliverChildId(0) {
            return None;
        }
        let (start, cross) = match frame.axis {
            Axis::Vertical => (rect.origin.y, rect.origin.x),
            Axis::Horizontal => (rect.origin.x, rect.origin.y),
        };
        let end = start + frame.axis.main_extent(rect.size);
        if !start.is_finite() || !end.is_finite() || !cross.is_finite() {
            return None;
        }
        // Ignore the portion outside the header's growth-leading edge.
        // An explicit rectangle may still extend further into the header
        // than it currently measures; that is what requests its expansion.
        let (start, end, requested) = if frame.reverse {
            (start, end.min(frame.extent), frame.extent - start)
        } else {
            (start.max(0.), end, end)
        };
        if let Some(config) = self.reveal_configuration
            && matches!(
                self.scroll_behavior,
                SliverHeaderScrollBehavior::Floating | SliverHeaderScrollBehavior::FloatingPinned
            )
        {
            let extent = config
                .limit(requested)
                .clamp(frame.extent, self.max_extent.max(frame.extent));
            let target_offset = self.max_extent - extent;
            if extent > frame.extent && self.scroll_state.request_reveal(target_offset, options) {
                // An activity notification already queued before this request
                // must not overwrite the newer reveal.
                let _ = self.snap_activity.take();
                incular_animation::schedule_frame();
            }
        }
        Some(Rect::from_origin_size(
            frame.axis.offset(start, cross),
            frame
                .axis
                .size((end - start).max(0.), frame.axis.cross_extent(rect.size)),
        ))
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        if child == SliverChildId(0)
            && let Some(presentation) = &mut self.delegate_presentation
        {
            presentation.measured = true;
            return std::mem::replace(&mut presentation.extent, extent) != extent;
        }
        self.prototypes
            .as_mut()
            .is_some_and(|model| model.record(child, extent))
    }

    fn invalidate_child_measurement(&mut self, child: SliverChildId) {
        if child == SliverChildId(0) {
            self.delegate_sample = None;
            if let Some(presentation) = &mut self.delegate_presentation {
                presentation.measured = false;
            }
        }
        if let Some(model) = self.prototypes.as_mut() {
            match child {
                ResizingHeaderPrototypes::CHILD => {
                    model.presented = None;
                    model.dry_maximum_stale = true;
                }
                ResizingHeaderPrototypes::MINIMUM => {
                    if let Some(minimum) = model.minimum.as_mut() {
                        minimum.measured = None;
                    }
                }
                ResizingHeaderPrototypes::MAXIMUM => {
                    if let Some(maximum) = model.maximum.as_mut() {
                        maximum.measured = None;
                    }
                }
                _ => {}
            }
        }
    }

    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        SliverScrollDependency::ScrollOffset
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        if let Some(model) = self.prototypes.as_mut() {
            (self.min_extent, self.max_extent) = model.prepare(constraints, &self.child);
        }
        let range = (self.max_extent - self.min_extent).max(0.);
        let scroll_offset = constraints.scroll_offset;
        let allow_floating_expansion =
            self.persistent_controller
                .as_ref()
                .is_none_or(|controller| {
                    let leading = if constraints.growth_direction == SliverGrowthDirection::Reverse
                    {
                        1
                    } else {
                        -1
                    };
                    controller.layout_user_scroll_direction_sign() == leading
                });
        let effective_offset = match self.scroll_behavior {
            SliverHeaderScrollBehavior::Floating | SliverHeaderScrollBehavior::FloatingPinned
                if self.delegate.is_some() =>
            {
                self.scroll_state.update_persistent_offset(
                    scroll_offset,
                    self.max_extent,
                    allow_floating_expansion,
                )
            }
            SliverHeaderScrollBehavior::Floating | SliverHeaderScrollBehavior::FloatingPinned => {
                let extent = if self.scroll_behavior == SliverHeaderScrollBehavior::Floating {
                    self.max_extent
                } else {
                    range
                };
                self.scroll_state.update_with_floating_expansion(
                    scroll_offset,
                    extent,
                    allow_floating_expansion,
                )
            }
            _ => scroll_offset,
        };
        let configured_stretch = if self.stretch_configuration.is_some() && scroll_offset == 0. {
            constraints.overlap.abs()
        } else {
            0.
        };
        let translated_stretch = match self.overscroll_behavior {
            SliverHeaderOverscrollBehavior::Stretch
                if scroll_offset == 0. && constraints.preceding_scroll_extent == 0. =>
            {
                -constraints.overlap.min(0.)
            }
            _ => 0.,
        };
        let stretch = configured_stretch.max(translated_stretch);
        let requested_extent = ((self.max_extent - effective_offset)
            .clamp(self.min_extent, self.max_extent.max(self.min_extent))
            + stretch)
            .min(f32::MAX);
        let persistent_delegate = self.delegate.is_some();
        let (child_constraints, current) = if persistent_delegate {
            let cross = constraints.cross_axis_extent.max(0.);
            let bounds = match constraints.axis {
                Axis::Vertical => Constraints::new(cross, cross, 0., requested_extent),
                Axis::Horizontal => Constraints::new(0., requested_extent, cross, cross),
            };
            let presentation = self
                .delegate_presentation
                .filter(|previous| previous.measured && previous.constraints == bounds)
                .unwrap_or(PersistentDelegatePresentation {
                    constraints: bounds,
                    extent: requested_extent,
                    measured: false,
                });
            self.delegate_presentation = Some(presentation);
            (bounds, presentation.extent)
        } else {
            self.prototypes.as_mut().map_or_else(
                || {
                    (
                        sliver_child_constraints(
                            constraints.axis,
                            constraints.cross_axis_extent,
                            Some(requested_extent),
                        ),
                        requested_extent,
                    )
                },
                |model| {
                    model.visible_child_layout(
                        constraints.axis,
                        constraints.cross_axis_extent,
                        self.min_extent,
                        requested_extent,
                    )
                },
            )
        };
        // Pinned persistent headers trim their leading edge even without
        // a floating expansion configuration or an animation provider.
        if self.reveal_configuration.is_some()
            || self.scroll_behavior == SliverHeaderScrollBehavior::Pinned
        {
            self.reveal_frame = Some(HeaderRevealFrame {
                axis: constraints.axis,
                reverse: constraints.reverse
                    ^ (constraints.growth_direction == SliverGrowthDirection::Reverse),
                extent: current,
            });
        }
        if stretch > 0. {
            // Stretch owns presentation during leading overscroll; a running
            // snap yields to it and the next scroll end decides again.
            self.scroll_state.cancel_snap();
        }
        // For a delegate, keep a short child at the leading edge until
        // its actual size exceeds the remaining header, not until its cap does.
        let child_leading_limit = if persistent_delegate {
            (self.max_extent - current).max(0.)
        } else {
            range
        };
        let (mut geometry, offset, mut placement) = match self.scroll_behavior {
            SliverHeaderScrollBehavior::Pinned if self.prototypes.is_some() => {
                let remaining = constraints.remaining_paint_extent;
                let paint_extent = current.min(remaining);
                let layout_extent = current
                    .min(self.max_extent - scroll_offset)
                    .clamp(0., remaining);
                (
                    SliverGeometry {
                        scroll_extent: self.max_extent,
                        paint_origin: constraints.overlap,
                        paint_extent,
                        layout_extent,
                        max_paint_extent: current,
                        max_scroll_obstruction_extent: self.min_extent,
                        hit_test_extent: paint_extent,
                        cache_extent: calculate_cache_offset(constraints, 0., current),
                        visible: paint_extent > 0.,
                        has_visual_overflow: true,
                        scroll_offset_correction: None,
                    },
                    0.,
                    if paint_extent > 0. {
                        SliverChildPlacement::Pinned
                    } else {
                        SliverChildPlacement::CacheOnly
                    },
                )
            }
            SliverHeaderScrollBehavior::Pinned | SliverHeaderScrollBehavior::FloatingPinned => (
                // Flutter's SliverResizingHeader reports the cache covered by its
                // current extent, `calculateCacheOffset(0..childExtent)`
                // (widgets/sliver_resizing_header.dart:223), not the pinned
                // persistent-header formula.
                {
                    // A floating-pinned delegate advertises a minimum
                    // sliver paint extent independently of its child's size.
                    let paint_size = if persistent_delegate
                        && self.scroll_behavior == SliverHeaderScrollBehavior::FloatingPinned
                    {
                        requested_extent
                    } else {
                        current
                    };
                    SliverGeometry {
                        cache_extent: calculate_cache_offset(constraints, 0., paint_size),
                        ..pinned_geometry(constraints, self.max_extent, paint_size, self.min_extent)
                    }
                },
                0.,
                SliverChildPlacement::Pinned,
            ),
            SliverHeaderScrollBehavior::Scroll => (
                SliverGeometry {
                    // The Flutter persistent delegate cancels leading
                    // overscroll in paint, but the Incular resizing
                    // header retains its explicit translate/stretch policy.
                    paint_origin: if self.delegate.is_some() {
                        constraints.overlap.min(0.)
                    } else {
                        0.
                    },
                    has_visual_overflow: true,
                    ..SliverGeometry::from_scroll_extent(constraints, self.max_extent)
                },
                scroll_offset.min(child_leading_limit),
                SliverChildPlacement::Flow,
            ),
            SliverHeaderScrollBehavior::Floating => (
                floating_geometry(constraints, self.max_extent, effective_offset, false),
                scroll_offset - effective_offset + effective_offset.min(child_leading_limit),
                SliverChildPlacement::Floating,
            ),
        };
        if translated_stretch > 0. {
            let available = (constraints.remaining_paint_extent + stretch).min(f32::MAX);
            geometry.paint_extent = current.min(available);
            geometry.hit_test_extent = geometry.paint_extent;
            // A persistent delegate can keep its child shorter than the
            // stretched constraints. Its decoration still uses the full
            // stretched header envelope, not the measured child's height.
            geometry.max_paint_extent = if persistent_delegate {
                (self.max_extent + stretch).min(f32::MAX)
            } else {
                current
            };
            geometry.paint_origin = -stretch;
            geometry.visible = geometry.paint_extent > 0.;
            // This placement cancels the viewport's overscroll translation.
            // Automatic pinning would move it back down and leave a gap.
            placement = SliverChildPlacement::Floating;
        }
        let last = std::mem::replace(&mut self.last_configured_stretch, configured_stretch);
        if let Some(settings) = &self.stretch_configuration {
            let max_stretched_extent = (self.max_extent + constraints.overlap.abs()).min(f32::MAX);
            geometry.max_paint_extent = geometry.max_paint_extent.max(max_stretched_extent);
            let threshold = settings.stretch_trigger_offset();
            // The viewport may lay out the identical sample again while
            // it reconciles children. Do not repeat application callbacks.
            if configured_stretch != last && configured_stretch >= threshold && last <= threshold {
                settings.notify();
            }
        }
        if (self.delegate.is_some() || self.prototypes.is_some())
            && placement == SliverChildPlacement::Pinned
            && geometry.paint_origin < 0.
        {
            // The sliver has already pinned against the viewport's actual
            // paint edge. The generic pinned stack would remove the
            // negative origin and translate it into the overscroll gap.
            placement = SliverChildPlacement::Floating;
        }
        self.snap_frame.set(HeaderSnapFrame {
            paint: geometry.paint_extent,
            overlap: constraints.overlap,
            scroll: constraints.scroll_offset,
        });
        // Flutter `RenderSliverPersistentHeader.layoutChild`: the delegate
        // builds with `min(scrollOffset, maxExtent)`, and a pinned header
        // overlaps content once something scrolls under it.
        if let Some(build) = &self.delegate {
            let shrink = match self.scroll_behavior {
                SliverHeaderScrollBehavior::Floating
                | SliverHeaderScrollBehavior::FloatingPinned => effective_offset,
                _ => scroll_offset,
            }
            .clamp(0., self.max_extent);
            let overlaps = matches!(
                self.scroll_behavior,
                SliverHeaderScrollBehavior::Pinned | SliverHeaderScrollBehavior::FloatingPinned
            ) && constraints.overlap > 0.;
            let sample = (shrink, overlaps);
            if self.delegate_sample != Some(sample) {
                self.child = build(shrink, overlaps);
                self.delegate_sample = Some(sample);
            }
        }
        // A pinned persistent delegate is always outside the scroll pane.
        // SliverResizingHeader itself is excluded only once pinned paint
        // outlives its scrolling layout extent.
        let excluded = self.scroll_behavior == SliverHeaderScrollBehavior::Pinned
            && (self.delegate.is_some() || geometry.layout_extent < current);
        let widget = self.child.clone().with_sliver_scroll_exclusion(excluded);
        let mut children = vec![SliverChildLayout {
            id: SliverChildId(0),
            widget,
            semantic_index: None,
            offset: f64::from(offset),
            cross_offset: 0.,
            constraints: child_constraints,
            extent: current,
            placement,
        }];
        if let Some(model) = self.prototypes.as_ref() {
            if model.measuring_dry_maximum {
                children[0].placement = SliverChildPlacement::DryMeasureOnly;
            }
            model.append_prototypes(&mut children, constraints);
        }
        SliverLayout {
            geometry,
            children,
            absorbed_overlap: if stretch > 0. {
                0.
            } else {
                (geometry.paint_extent - geometry.layout_extent).max(0.)
            },
        }
    }

    fn tick(&mut self, now: Instant) -> bool {
        // Consuming here (before advancing) applies the ordering rule: a
        // newer Start already overwrote any stranded End.
        let activity = self.snap_activity.take();
        let (range, pinned) = match self.scroll_behavior {
            SliverHeaderScrollBehavior::Floating => (self.max_extent, 0.),
            SliverHeaderScrollBehavior::FloatingPinned => {
                ((self.max_extent - self.min_extent).max(0.), self.min_extent)
            }
            _ => (0., 0.),
        };
        self.scroll_state.advance_snap(
            now,
            activity,
            HeaderSnapSpec {
                enabled: self.snap,
                floating: matches!(
                    self.scroll_behavior,
                    SliverHeaderScrollBehavior::Floating
                        | SliverHeaderScrollBehavior::FloatingPinned
                ),
                range,
                pinned,
                duration: self.snap_duration,
                curve: self.snap_curve.clone(),
            },
            self.snap_frame.get(),
            self.reduced_motion.get(),
        )
    }

    fn is_animating(&self) -> bool {
        self.scroll_state.is_snapping()
    }

    fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion.set(reduced);
    }
}

impl RenderSliver for NaturalHeaderRenderSliver {
    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        SliverScrollDependency::ScrollOffset
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let cross = constraints.cross_axis_extent.max(0.);
        self.last_cross.set(cross);
        // A validated measurement only covers the cross extent recorded with
        // it: wrapping content re-flows when the viewport width changes, so a
        // cross change demotes back to an estimate for unbounded revalidation
        // — including mid-overscroll, where any genuine range change then
        // settles through Scroll's documented extent policy.
        if let NaturalHeaderExtent::Measured {
            natural,
            cross: validated,
        } = self.extent.get()
            && (validated - cross).abs() > f32::EPSILON
        {
            self.extent
                .set(NaturalHeaderExtent::Estimate(natural.max(0.)));
        }
        let (natural, unverified) = match self.extent.get() {
            NaturalHeaderExtent::Estimate(estimate) => (estimate.max(0.), true),
            NaturalHeaderExtent::Measured { natural, .. } => (natural.max(0.), false),
        };
        let scroll_offset = constraints.scroll_offset;
        let effective_offset = match self.scroll_behavior {
            SliverHeaderScrollBehavior::Floating => {
                self.scroll_state.update(scroll_offset, natural)
            }
            SliverHeaderScrollBehavior::FloatingPinned => {
                // A fixed natural header has no collapse range; keep the
                // collapsed-equivalent extent pinned while still tracking the
                // reversal state for a consistent lifecycle.
                self.scroll_state.update(scroll_offset, 0.)
            }
            _ => scroll_offset,
        };
        let stretch = match self.overscroll_behavior {
            SliverHeaderOverscrollBehavior::Stretch
                if scroll_offset == 0. && constraints.preceding_scroll_extent == 0. =>
            {
                -constraints.overlap.min(0.)
            }
            _ => 0.,
        };
        let stretched_now = stretch > 0.;
        self.presentation.set(if stretched_now {
            HeaderPresentation::Stretched
        } else {
            HeaderPresentation::Settled
        });
        if stretched_now {
            // Stretch owns presentation during leading overscroll; a running
            // snap yields to it and the next scroll end decides again.
            self.scroll_state.cancel_snap();
        }
        let current = (natural + stretch).min(f32::MAX);
        let (mut geometry, offset, mut placement) = match self.scroll_behavior {
            SliverHeaderScrollBehavior::Pinned | SliverHeaderScrollBehavior::FloatingPinned => (
                pinned_geometry(constraints, natural, current, natural),
                0.,
                SliverChildPlacement::Pinned,
            ),
            SliverHeaderScrollBehavior::Scroll => (
                SliverGeometry::from_scroll_extent(constraints, natural),
                0.,
                SliverChildPlacement::Flow,
            ),
            SliverHeaderScrollBehavior::Floating => (
                floating_geometry(constraints, natural, effective_offset, false),
                scroll_offset - effective_offset,
                SliverChildPlacement::Floating,
            ),
        };
        if stretch > 0. {
            let available = (constraints.remaining_paint_extent + stretch).min(f32::MAX);
            geometry.paint_extent = current.min(available);
            geometry.hit_test_extent = geometry.paint_extent;
            geometry.max_paint_extent = current;
            geometry.paint_origin = -stretch;
            geometry.visible = geometry.paint_extent > 0.;
            // This placement cancels the viewport's overscroll translation.
            // Automatic pinning would move it back down and leave a gap.
            placement = SliverChildPlacement::Floating;
        }
        // Stretched presentation uses tight constraints so a toolbar can fill
        // the extra extent. Settled layouts stay unbounded on the main axis
        // so later content changes are measured instead of being clamped to
        // a previously cached extent. Unverified estimates always measure
        // unbounded first, even while stretched, so a header created during
        // overscroll learns its true size; the estimate only seeds one
        // transient presentation frame, which the viewport's bounded
        // re-layout pass then corrects.
        let unbounded_sample = unverified || !stretched_now;
        self.sample_unbounded.set(unbounded_sample);
        let child_constraints = if unbounded_sample {
            sliver_child_constraints(constraints.axis, constraints.cross_axis_extent, None)
        } else {
            sliver_child_constraints(
                constraints.axis,
                constraints.cross_axis_extent,
                Some(current),
            )
        };
        self.snap_frame.set(HeaderSnapFrame {
            paint: geometry.paint_extent,
            overlap: constraints.overlap,
            scroll: constraints.scroll_offset,
        });
        SliverLayout {
            geometry,
            children: vec![SliverChildLayout {
                id: SliverChildId(0),
                widget: self.child.clone(),
                semantic_index: None,
                offset: f64::from(offset),
                cross_offset: 0.,
                constraints: child_constraints,
                extent: current,
                placement,
            }],
            absorbed_overlap: if stretch > 0. {
                0.
            } else {
                (geometry.paint_extent - geometry.layout_extent).max(0.)
            },
        }
    }

    fn tick(&mut self, now: Instant) -> bool {
        // Consuming here (before advancing) applies the ordering rule: a
        // newer Start already overwrote any stranded End.
        let activity = self.snap_activity.take();
        let natural = match self.extent.get() {
            NaturalHeaderExtent::Estimate(estimate) => estimate.max(0.),
            NaturalHeaderExtent::Measured { natural, .. } => natural.max(0.),
        };
        // A floating-pinned natural header has no collapse range, so its snap
        // endpoints coincide and the run below stays inert by construction.
        let (range, pinned) = match self.scroll_behavior {
            SliverHeaderScrollBehavior::Floating => (natural, 0.),
            SliverHeaderScrollBehavior::FloatingPinned => (0., natural),
            _ => (0., 0.),
        };
        self.scroll_state.advance_snap(
            now,
            activity,
            HeaderSnapSpec {
                enabled: self.snap,
                floating: matches!(
                    self.scroll_behavior,
                    SliverHeaderScrollBehavior::Floating
                        | SliverHeaderScrollBehavior::FloatingPinned
                ),
                range,
                pinned,
                duration: HEADER_SNAP_DURATION,
                curve: Curve::EaseInOut,
            },
            self.snap_frame.get(),
            self.reduced_motion.get(),
        )
    }

    fn is_animating(&self) -> bool {
        self.scroll_state.is_snapping()
    }

    fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion.set(reduced);
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        if child.0 != 0 || !extent.is_finite() || extent < 0. {
            return false;
        }
        let extent = extent.max(0.);
        match self.extent.get() {
            // Unbounded learning samples are the true natural size by
            // construction. Adopting one can never mistake stretched visuals
            // for logical extent. The transition always requests another
            // layout — even when the value equals the estimate — because
            // presentation constraints must still switch (unbounded learning
            // to settled or tight stretch). A tight sample against an
            // estimate only happens when content was invalidated mid-pass
            // after tight constraints went out; it carries no validity, so
            // the estimate stands while the follow-up pass revalidates.
            NaturalHeaderExtent::Estimate(_) if self.sample_unbounded.get() => {
                self.extent.set(NaturalHeaderExtent::Measured {
                    natural: extent,
                    cross: self.last_cross.get(),
                });
                true
            }
            NaturalHeaderExtent::Estimate(_) => true,
            // Tight samples conflate natural size with transient overscroll
            // and carry no validity signal, so they are ignored: ignoring
            // them keeps overscroll from drifting the range across repeated
            // stretch/recovery cycles.
            NaturalHeaderExtent::Measured { .. }
                if self.presentation.get() == HeaderPresentation::Stretched =>
            {
                false
            }
            NaturalHeaderExtent::Measured { natural, cross } => {
                if (natural - extent).abs() <= f32::EPSILON {
                    return false;
                }
                self.extent.set(NaturalHeaderExtent::Measured {
                    natural: extent,
                    cross,
                });
                true
            }
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn invalidate_child_measurement(&mut self, _child: SliverChildId) {
        // A rebuilt descendant means new content: drop validity back to an
        // estimate seeded with the last validated value. The next layout
        // revalidates unbounded (even mid-overscroll), so equivalent content
        // reconverges without range movement while changed content cannot
        // retain staleness.
        if let NaturalHeaderExtent::Measured { natural, .. } = self.extent.get() {
            self.extent
                .set(NaturalHeaderExtent::Estimate(natural.max(0.)));
        }
    }
}

pub(super) struct EmptyRenderSliver;

impl RenderSliver for EmptyRenderSliver {
    fn perform_layout(&mut self, _: SliverConstraints) -> SliverLayout {
        SliverLayout::empty(SliverGeometry::ZERO)
    }

    fn child_count(&self) -> Option<usize> {
        Some(0)
    }
}

#[derive(Clone, Copy)]
pub(super) struct SliverSafePadding {
    pub(super) minimum: EdgeInsets,
    pub(super) edges: incular_config::MediaQueryEdges,
    pub(super) preserve_view_padding: bool,
    pub(super) geometry_only: bool,
}

pub(super) struct PaddingRenderSliver {
    pub(super) inner: RefCell<Box<dyn RenderSliver>>,
    pub(super) padding: crate::EdgeInsetsGeometry,
    pub(super) safe_padding: Option<SliverSafePadding>,
    pub(super) resolved_main_axis: Option<SliverPaddingExtents>,
    #[cfg(debug_assertions)]
    pub(super) debug_padding: Option<(Rect, Option<Rect>)>,
}

impl RenderSliver for PaddingRenderSliver {
    fn visit_item_slivers(
        &self,
        place: super::ItemSliverPlace,
        visit: &mut dyn FnMut(&Rc<super::ItemSliver>, super::ItemSliverPlace),
    ) {
        self.inner.borrow().visit_item_slivers(place, visit);
    }

    fn packed_grids(&self, out: &mut Vec<super::PackedGridReport>) {
        self.inner.borrow().packed_grids(out);
    }

    fn mounts_prepended_children_in_reverse(&self) -> bool {
        self.inner.borrow().mounts_prepended_children_in_reverse()
    }

    fn has_open_trailing_extent(&self) -> bool {
        self.inner.borrow().has_open_trailing_extent()
    }

    fn append_padding_hit_path(
        &self,
        child: SliverChildId,
        path: &mut Vec<super::SliverPaddingExtents>,
    ) {
        if let Ok(inner) = self.inner.try_borrow() {
            inner.append_padding_hit_path(child, path);
            if let Some(padding) = self.resolved_main_axis {
                path.push(padding);
            }
        }
    }

    fn padding_extents(&self) -> Option<SliverPaddingExtents> {
        self.resolved_main_axis
    }

    fn reveal_child(
        &mut self,
        child: SliverChildId,
        rect: Rect,
        options: &ShowOnScreen,
    ) -> Option<Rect> {
        self.inner.get_mut().reveal_child(child, rect, options)
    }

    fn update_child_retention(
        &mut self,
        child: SliverChildId,
        grid_tile: Option<usize>,
        source: super::SliverKeepAliveSource,
        keep_alive: bool,
    ) -> bool {
        self.inner
            .borrow_mut()
            .update_child_retention(child, grid_tile, source, keep_alive)
    }

    fn can_sample_startup_extents(&self) -> bool {
        self.inner.borrow().can_sample_startup_extents()
    }

    fn seed_uniform_scroll_positions(&mut self) {
        self.inner.borrow_mut().seed_uniform_scroll_positions();
    }

    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        self.inner.borrow().scroll_layout_dependency()
    }

    fn child_count(&self) -> Option<usize> {
        self.inner.borrow().child_count()
    }

    #[cfg(debug_assertions)]
    fn debug_padding_region(&self) -> Option<(Rect, Option<Rect>)> {
        self.debug_padding
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        #[cfg(debug_assertions)]
        {
            self.debug_padding = None;
        }
        let padding = if let Some(SliverSafePadding { minimum, edges, .. }) = self.safe_padding {
            let safe = constraints.safe_insets.normalized();
            EdgeInsets::only(
                if edges.left { safe.left } else { 0. }.max(minimum.left),
                if edges.top { safe.top } else { 0. }.max(minimum.top),
                if edges.right { safe.right } else { 0. }.max(minimum.right),
                if edges.bottom { safe.bottom } else { 0. }.max(minimum.bottom),
            )
        } else {
            self.padding
                .try_resolve(constraints.text_direction)
                .expect("directional SliverPadding requires Directionality")
        };
        if padding == EdgeInsets::ZERO && self.safe_padding.is_some_and(|safe| safe.geometry_only) {
            self.resolved_main_axis = None;
            return self.inner.get_mut().perform_layout(constraints);
        }
        debug_assert!(
            [padding.left, padding.top, padding.right, padding.bottom]
                .into_iter()
                .all(|inset| inset >= 0.),
            "SliverPadding requires nonnegative padding",
        );
        let physical_start = main_before(constraints.axis, padding);
        let physical_end = main_after(constraints.axis, padding);
        // Flutter's applyGrowthDirectionToAxisDirection composes the
        // viewport direction with the side of the center this sliver grows on.
        let reverse_growth = constraints.growth_direction == SliverGrowthDirection::Reverse;
        let (before, after) = if constraints.reverse ^ reverse_growth {
            (physical_end, physical_start)
        } else {
            (physical_start, physical_end)
        };
        self.resolved_main_axis = Some(SliverPaddingExtents { before, after });
        let total_padding = before + after;
        let paint_offset = |from: f32, to: f32| {
            let start = from.max(constraints.scroll_offset);
            let end = to.min(constraints.scroll_offset + constraints.remaining_paint_extent);
            (end - start).max(0.)
        };
        let cache_offset = |from: f32, to: f32| {
            let cache_start = (constraints.scroll_offset + constraints.cache_origin).max(0.);
            let start = from.max(cache_start);
            let end = to.min(cache_start + constraints.remaining_cache_extent);
            (end - start).max(0.)
        };
        let reduced_cross = (constraints.cross_axis_extent
            - cross_before(constraints.axis, padding)
            - cross_after(constraints.axis, padding))
        .max(0.);
        let before_paint_extent = paint_offset(0., before);
        let before_cache_extent = cache_offset(0., before);
        let inner_scroll = (constraints.scroll_offset - before).max(0.);
        let mut inner_constraints = SliverConstraints::new(
            constraints.axis,
            constraints.reverse,
            inner_scroll,
            constraints.preceding_scroll_extent + before,
            if constraints.overlap > 0. {
                (constraints.overlap - before_paint_extent).max(0.)
            } else {
                constraints.overlap
            },
            (constraints.remaining_paint_extent - before_paint_extent).max(0.),
            reduced_cross,
            constraints.viewport_main_axis_extent,
            (constraints.remaining_cache_extent - before_cache_extent).max(0.),
            (constraints.cache_origin + before).min(0.),
        );
        inner_constraints.text_direction = constraints.text_direction;
        inner_constraints.cross_axis_direction = constraints.cross_axis_direction;
        inner_constraints.user_scroll_direction = constraints.user_scroll_direction;
        inner_constraints.growth_direction = constraints.growth_direction;
        let safe = constraints.safe_insets;
        inner_constraints.safe_insets = match self.safe_padding {
            Some(SliverSafePadding { edges, .. }) => EdgeInsets::only(
                if edges.left { 0. } else { safe.left },
                if edges.top { 0. } else { safe.top },
                if edges.right { 0. } else { safe.right },
                if edges.bottom { 0. } else { safe.bottom },
            ),
            None => safe,
        };
        let mut layout = self.inner.borrow_mut().perform_layout(inner_constraints);
        let inner_geometry = layout.geometry.normalized();
        if let Some(correction) = inner_geometry.scroll_offset_correction {
            let mut geometry = SliverGeometry::ZERO;
            geometry.scroll_offset_correction = Some(correction);
            return SliverLayout::empty(geometry);
        }
        for child in &mut layout.children {
            child.offset += f64::from(before);
            child.cross_offset += cross_before(constraints.axis, padding);
            if let Some(SliverSafePadding {
                edges,
                preserve_view_padding,
                geometry_only: false,
                ..
            }) = self.safe_padding
            {
                child.widget = if preserve_view_padding {
                    crate::MediaQuery::remove_only_padding(child.widget.clone(), edges)
                } else {
                    crate::MediaQuery::remove_padding(child.widget.clone(), edges)
                };
            }
        }
        let scroll_extent = total_padding + inner_geometry.scroll_extent;
        let after_paint_extent = paint_offset(
            before + inner_geometry.scroll_extent,
            total_padding + inner_geometry.scroll_extent,
        );
        let after_cache_extent = cache_offset(
            before + inner_geometry.scroll_extent,
            total_padding + inner_geometry.scroll_extent,
        );
        let paint_extent = (before_paint_extent
            + inner_geometry
                .paint_extent
                .max(inner_geometry.layout_extent + after_paint_extent))
        .min(constraints.remaining_paint_extent)
        .max(0.);
        let layout_extent =
            (before_paint_extent + after_paint_extent + inner_geometry.layout_extent)
                .min(paint_extent)
                .max(0.);
        layout.geometry = SliverGeometry {
            paint_origin: inner_geometry.paint_origin,
            scroll_extent,
            paint_extent,
            layout_extent,
            cache_extent: (before_cache_extent + after_cache_extent + inner_geometry.cache_extent)
                .min(constraints.remaining_cache_extent)
                .max(0.),
            max_paint_extent: total_padding + inner_geometry.max_paint_extent,
            // Flutter's SliverPadding reports padding/layout of the child,
            // not the child's pinned obstruction as its own.
            max_scroll_obstruction_extent: 0.,
            hit_test_extent: (before_paint_extent
                + after_paint_extent
                + inner_geometry.paint_extent)
                .max(before_paint_extent + inner_geometry.hit_test_extent),
            visible: paint_extent > 0.,
            has_visual_overflow: inner_geometry.has_visual_overflow,
            scroll_offset_correction: None,
        };
        #[cfg(debug_assertions)]
        {
            let axis = constraints.axis;
            let outer = Rect::from_origin_size(
                incular_core::Offset::ZERO,
                axis.size(paint_extent, constraints.cross_axis_extent),
            );
            let inner = (inner_geometry.paint_extent > 0. && reduced_cross > 0.).then(|| {
                let before_physical = if super::sliver_paint_geometry::is_reversed(constraints) {
                    after_paint_extent
                } else {
                    before_paint_extent
                };
                Rect::from_origin_size(
                    axis.offset(before_physical, cross_before(axis, padding)),
                    axis.size(inner_geometry.paint_extent, reduced_cross),
                )
            });
            self.debug_padding = Some((outer, inner));
        }
        layout
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        self.inner.borrow_mut().set_child_extent(child, extent)
    }

    fn revision(&self) -> u64 {
        self.inner.borrow().revision()
    }

    fn tick(&mut self, now: Instant) -> bool {
        self.inner.borrow_mut().tick(now)
    }

    fn is_animating(&self) -> bool {
        self.inner.borrow().is_animating()
    }

    fn set_reduced_motion(&mut self, reduced: bool) {
        self.inner.borrow_mut().set_reduced_motion(reduced);
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn invalidate_child_measurement(&mut self, child: SliverChildId) {
        self.inner.borrow_mut().invalidate_child_measurement(child);
    }
}

/// Changes the sliver constraints themselves, before tight box children
/// receive cross-axis constraints. A box wrapper after layout is too late.
pub(super) struct ConstrainedCrossAxisRenderSliver {
    pub(super) inner: RefCell<Box<dyn RenderSliver>>,
    max_extent: f32,
    last_extent: Option<f32>,
}

impl ConstrainedCrossAxisRenderSliver {
    pub(super) fn new(inner: Box<dyn RenderSliver>, max_extent: f32) -> Self {
        Self {
            inner: RefCell::new(inner),
            max_extent,
            last_extent: None,
        }
    }
}

impl RenderSliver for ConstrainedCrossAxisRenderSliver {
    fn visit_item_slivers(
        &self,
        place: super::ItemSliverPlace,
        visit: &mut dyn FnMut(&Rc<super::ItemSliver>, super::ItemSliverPlace),
    ) {
        self.inner.borrow().visit_item_slivers(place, visit);
    }

    fn packed_grids(&self, out: &mut Vec<super::PackedGridReport>) {
        self.inner.borrow().packed_grids(out);
    }

    fn has_open_trailing_extent(&self) -> bool {
        self.inner.borrow().has_open_trailing_extent()
    }

    fn append_padding_hit_path(
        &self,
        child: SliverChildId,
        path: &mut Vec<super::SliverPaddingExtents>,
    ) {
        if let Ok(inner) = self.inner.try_borrow() {
            inner.append_padding_hit_path(child, path);
        }
    }

    fn perform_layout(&mut self, mut constraints: SliverConstraints) -> SliverLayout {
        constraints.cross_axis_extent = constraints.cross_axis_extent.min(self.max_extent);
        self.last_extent = Some(constraints.cross_axis_extent);
        self.inner.get_mut().perform_layout(constraints)
    }

    fn reported_cross_axis_extent(&self) -> Option<f32> {
        self.last_extent
    }

    fn semantic_annotation_metadata(
        &self,
    ) -> Option<incular_semantics::SemanticAnnotationMetadata> {
        self.inner.borrow().semantic_annotation_metadata()
    }

    fn reveal_child(
        &mut self,
        child: SliverChildId,
        rect: Rect,
        options: &ShowOnScreen,
    ) -> Option<Rect> {
        self.inner.get_mut().reveal_child(child, rect, options)
    }

    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        self.inner.borrow().scroll_layout_dependency()
    }

    fn child_count(&self) -> Option<usize> {
        self.inner.borrow().child_count()
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        self.inner.get_mut().set_child_extent(child, extent)
    }

    fn invalidate_child_measurement(&mut self, child: SliverChildId) {
        self.inner.get_mut().invalidate_child_measurement(child);
    }

    fn update_child_retention(
        &mut self,
        child: SliverChildId,
        tile: Option<usize>,
        source: super::SliverKeepAliveSource,
        keep: bool,
    ) -> bool {
        self.inner
            .get_mut()
            .update_child_retention(child, tile, source, keep)
    }

    fn revision(&self) -> u64 {
        self.inner.borrow().revision()
    }
    fn tick(&mut self, now: Instant) -> bool {
        self.inner.get_mut().tick(now)
    }
    fn is_animating(&self) -> bool {
        self.inner.borrow().is_animating()
    }
    fn set_reduced_motion(&mut self, reduced: bool) {
        self.inner.get_mut().set_reduced_motion(reduced);
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

pub(super) struct WidgetWrapRenderSliver {
    pub(super) inner: RefCell<Box<dyn RenderSliver>>,
    pub(super) wrap: Rc<dyn Fn(Widget) -> Widget>,
    /// Hidden wrappers keep the inner children laid out but take no scroll
    /// or paint extent, matching Flutter's offstage and hidden slivers.
    pub(super) hidden: bool,
}

pub(super) struct LayoutBuilderRenderSliver {
    pub(super) builder: SliverLayoutBuilderFn,
    pub(super) child: Widget,
    pub(super) extent: Cell<f32>,
    pub(super) last_constraints: Option<SliverConstraints>,
    pub(super) revision: u64,
}

impl RenderSliver for LayoutBuilderRenderSliver {
    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        // The closure can read scrollOffset, overlap and remaining extents.
        // A covered cache window alone cannot make its constraints current.
        SliverScrollDependency::ScrollOffset
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        if self.last_constraints != Some(constraints) {
            self.child = (self.builder)(constraints);
            self.last_constraints = Some(constraints);
            self.revision = self.revision.checked_add(1).expect("revision exhausted");
        }
        let extent = self.extent.get().max(0.);
        SliverLayout {
            geometry: SliverGeometry::from_scroll_extent(constraints, extent),
            children: vec![SliverChildLayout {
                id: SliverChildId(0),
                widget: self.child.clone(),
                semantic_index: None,
                offset: 0.,
                cross_offset: 0.,
                constraints: sliver_child_constraints(
                    constraints.axis,
                    constraints.cross_axis_extent,
                    None,
                ),
                extent,
                placement: SliverChildPlacement::Flow,
            }],
            absorbed_overlap: 0.,
        }
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        if child.0 != 0 || !extent.is_finite() || extent < 0. {
            return false;
        }
        let changed = (self.extent.get() - extent).abs() > f32::EPSILON;
        self.extent.set(extent.max(0.));
        changed
    }

    fn revision(&self) -> u64 {
        self.revision
    }
}

/// A layout builder returning an actual sliver. It has no box of its own,
/// so paint, cache, hit, and scroll geometry all come from the child.
pub(super) struct NestedLayoutBuilderRenderSliver {
    builder: NestedSliverLayoutBuilderFn,
    controller: ScrollController,
    axis: Axis,
    reverse: bool,
    inner: Box<dyn RenderSliver>,
    inner_key: Option<WidgetKey>,
    last_constraints: Option<SliverConstraints>,
    revision: u64,
    reactive: Option<Box<ReactiveSliverBuild>>,
    reduced_motion: bool,
    preserve_anchor_on_rebuild: bool,
}

#[derive(Default)]
struct ReactiveSliverBuild {
    generation: Rc<Cell<u64>>,
    observed: u64,
    sources: Rc<RefCell<Vec<incular_core::reactivity::DependencySource>>>,
    subscriptions: Vec<(u64, incular_core::reactivity::Subscription)>,
}

impl ReactiveSliverBuild {
    fn is_dirty(&self) -> bool {
        self.generation.get() != self.observed
    }

    fn build(&mut self, build: impl FnOnce() -> Box<dyn Sliver>) -> Box<dyn Sliver> {
        use incular_core::reactivity::{ReadOnlyGuard, TrackingGuard};

        self.observed = self.generation.get();
        self.sources.borrow_mut().clear();
        let collect = self.sources.clone();
        let child = {
            let _read_only = ReadOnlyGuard::enter();
            let _tracking = TrackingGuard::enter(move |source| {
                let mut sources = collect.borrow_mut();
                if !sources.iter().any(|known| known.id() == source.id()) {
                    sources.push(source);
                }
            });
            build()
        };
        let mut sources = self.sources.borrow_mut();
        self.subscriptions
            .retain(|(id, _)| sources.iter().any(|source| source.id() == *id));
        for source in sources.drain(..) {
            if self.subscriptions.iter().any(|(id, _)| *id == source.id()) {
                continue;
            }
            let generation = Rc::downgrade(&self.generation);
            let subscription = source.subscribe((), move || {
                if let Some(generation) = generation.upgrade() {
                    generation.set(generation.get().wrapping_add(1));
                    incular_animation::schedule_frame();
                }
            });
            self.subscriptions.push((source.id(), subscription));
        }
        child
    }
}

impl NestedLayoutBuilderRenderSliver {
    pub(super) fn new(
        builder: NestedSliverLayoutBuilderFn,
        controller: ScrollController,
        axis: Axis,
        reverse: bool,
        track_dependencies: bool,
    ) -> Self {
        Self {
            builder,
            controller,
            axis,
            reverse,
            inner: Box::new(EmptyRenderSliver),
            inner_key: None,
            last_constraints: None,
            revision: 0,
            reactive: track_dependencies.then(Box::<ReactiveSliverBuild>::default),
            reduced_motion: false,
            preserve_anchor_on_rebuild: false,
        }
    }

    fn adopt(&mut self, previous: &mut Self, preserve_anchor: bool) {
        if self.axis != previous.axis || self.reverse != previous.reverse {
            return;
        }
        self.inner = std::mem::replace(&mut previous.inner, Box::new(EmptyRenderSliver));
        self.inner_key = previous.inner_key.take();
        self.revision = previous.revision;
        if self.controller == previous.controller
            && Rc::ptr_eq(&self.builder, &previous.builder)
            && self.reactive.is_some() == previous.reactive.is_some()
        {
            self.last_constraints = previous.last_constraints;
            self.reactive = previous.reactive.take();
            self.preserve_anchor_on_rebuild = previous.preserve_anchor_on_rebuild;
        } else {
            self.preserve_anchor_on_rebuild = preserve_anchor;
        }
    }

    fn take_inner(&mut self) -> Box<dyn RenderSliver> {
        self.inner_key = None;
        self.last_constraints = None;
        std::mem::replace(&mut self.inner, Box::new(EmptyRenderSliver))
    }

    fn layout_with_handoff(
        &mut self,
        constraints: SliverConstraints,
        mut handoff: Option<&mut SliverBuilderHandoff<'_>>,
    ) -> SliverLayout {
        if self.last_constraints != Some(constraints)
            || self.reactive.as_ref().is_some_and(|build| build.is_dirty())
        {
            let build = || (self.builder)(constraints);
            let descriptor = if let Some(reactive) = &mut self.reactive {
                reactive.build(build)
            } else {
                build()
            };
            let next_key = descriptor.sliver_key().cloned();
            let mut next =
                descriptor.create_render_sliver(&self.controller, self.axis, self.reverse);
            let preserve_anchor = std::mem::take(&mut self.preserve_anchor_on_rebuild);
            if next_key == self.inner_key {
                transfer_retained_sliver_state(
                    &mut *next,
                    &mut *self.inner,
                    &mut 0,
                    preserve_anchor,
                );
            } else if let Some(handoff) = handoff.as_deref_mut() {
                if let Some(key) = self.inner_key.as_ref().and_then(WidgetKey::global_identity) {
                    let previous = self.take_inner();
                    handoff.release(key, previous);
                }
                if let Some(key) = next_key.as_ref().and_then(WidgetKey::global_identity)
                    && let Some(mut previous) = handoff.take(key)
                {
                    // Geometry in the old slot is not an anchor for the new slot.
                    transfer_retained_sliver_state(&mut *next, &mut *previous, &mut 0, false);
                }
            }
            next.set_reduced_motion(self.reduced_motion);
            self.inner = next;
            self.inner_key = next_key;
            self.last_constraints = Some(constraints);
            self.revision = self.revision.checked_add(1).expect("revision exhausted");
        }
        if let Some(handoff) = handoff
            && let Some(key) = self.inner_key.as_ref().and_then(WidgetKey::global_identity)
        {
            handoff.claimed.insert(key);
        }
        self.inner.perform_layout(constraints)
    }
}

impl RenderSliver for NestedLayoutBuilderRenderSliver {
    fn visit_item_slivers(
        &self,
        place: super::ItemSliverPlace,
        visit: &mut dyn FnMut(&Rc<super::ItemSliver>, super::ItemSliverPlace),
    ) {
        self.inner.visit_item_slivers(place, visit);
    }

    fn packed_grids(&self, out: &mut Vec<super::PackedGridReport>) {
        self.inner.packed_grids(out);
    }

    fn has_open_trailing_extent(&self) -> bool {
        self.inner.has_open_trailing_extent()
    }

    fn append_padding_hit_path(
        &self,
        child: SliverChildId,
        path: &mut Vec<super::SliverPaddingExtents>,
    ) {
        self.inner.append_padding_hit_path(child, path);
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        self.layout_with_handoff(constraints, None)
    }

    fn reported_cross_axis_extent(&self) -> Option<f32> {
        self.inner.reported_cross_axis_extent()
    }

    fn semantic_annotation_metadata(
        &self,
    ) -> Option<incular_semantics::SemanticAnnotationMetadata> {
        self.inner.semantic_annotation_metadata()
    }

    fn reveal_child(
        &mut self,
        child: SliverChildId,
        rect: Rect,
        options: &ShowOnScreen,
    ) -> Option<Rect> {
        self.inner.reveal_child(child, rect, options)
    }

    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        SliverScrollDependency::ScrollOffset
    }

    fn child_count(&self) -> Option<usize> {
        self.inner.child_count()
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        self.inner.set_child_extent(child, extent)
    }

    fn invalidate_child_measurement(&mut self, child: SliverChildId) {
        self.inner.invalidate_child_measurement(child);
    }

    fn update_child_retention(
        &mut self,
        child: SliverChildId,
        tile: Option<usize>,
        source: super::SliverKeepAliveSource,
        keep_alive: bool,
    ) -> bool {
        self.inner
            .update_child_retention(child, tile, source, keep_alive)
    }

    fn revision(&self) -> u64 {
        let inputs = self
            .reactive
            .as_ref()
            .map_or(0, |build| build.generation.get());
        self.revision
            .wrapping_add(inputs)
            .wrapping_add(self.inner.revision())
    }

    fn tick(&mut self, now: Instant) -> bool {
        self.inner.tick(now)
    }

    fn is_animating(&self) -> bool {
        self.inner.is_animating()
    }

    fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
        self.inner.set_reduced_motion(reduced);
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

thread_local! {
    static OVERLAP_LAYOUT_EPOCH: Cell<u64> = const { Cell::new(0) };
}

pub(crate) fn overlap_layout_epoch() -> u64 {
    OVERLAP_LAYOUT_EPOCH.with(Cell::get)
}

/// Shared overlap state between an outer absorber and an inner injector.
#[derive(Clone)]
pub struct SliverOverlapHandle {
    state: Rc<SliverOverlapState>,
}

struct SliverOverlapState {
    extent: Cell<Option<f32>>,
    revision: Cell<u64>,
    #[cfg(debug_assertions)]
    _allocation: Option<incular_core::memory::allocations::ObjectLifetime>,
}

impl Default for SliverOverlapHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl SliverOverlapHandle {
    #[must_use]
    pub fn new() -> Self {
        #[cfg(debug_assertions)]
        let allocation = {
            use incular_core::memory::allocations::{MemoryAllocations, ObjectLifetime};
            MemoryAllocations::current()
                .has_listeners()
                .then(|| ObjectLifetime::new("widgets", "SliverOverlapAbsorberHandle"))
        };
        Self {
            state: Rc::new(SliverOverlapState {
                extent: Cell::new(None),
                revision: Cell::new(0),
                #[cfg(debug_assertions)]
                _allocation: allocation,
            }),
        }
    }

    #[must_use]
    pub fn extent(&self) -> f32 {
        self.state.extent.get().unwrap_or(0.)
    }

    pub(super) fn set_extent(&self, extent: f32) {
        let next = Some(extent.max(0.));
        if self.state.extent.replace(next) != next {
            let revision = OVERLAP_LAYOUT_EPOCH.with(|epoch| {
                let next = epoch
                    .get()
                    .checked_add(1)
                    .expect("overlap layout epoch exhausted");
                epoch.set(next);
                next
            });
            self.state.revision.set(revision);
        }
    }
}

pub(super) struct OverlapAbsorberRenderSliver {
    pub(super) inner: RefCell<Box<dyn RenderSliver>>,
    pub(super) handle: SliverOverlapHandle,
}

impl RenderSliver for OverlapAbsorberRenderSliver {
    fn visit_item_slivers(
        &self,
        place: super::ItemSliverPlace,
        visit: &mut dyn FnMut(&Rc<super::ItemSliver>, super::ItemSliverPlace),
    ) {
        self.inner.borrow().visit_item_slivers(place, visit);
    }

    fn packed_grids(&self, out: &mut Vec<super::PackedGridReport>) {
        self.inner.borrow().packed_grids(out);
    }

    fn has_open_trailing_extent(&self) -> bool {
        self.inner.borrow().has_open_trailing_extent()
    }

    fn append_padding_hit_path(
        &self,
        child: SliverChildId,
        path: &mut Vec<super::SliverPaddingExtents>,
    ) {
        if let Ok(inner) = self.inner.try_borrow() {
            inner.append_padding_hit_path(child, path);
        }
    }

    fn reveal_child(
        &mut self,
        child: SliverChildId,
        rect: Rect,
        options: &ShowOnScreen,
    ) -> Option<Rect> {
        self.inner.get_mut().reveal_child(child, rect, options)
    }

    fn update_child_retention(
        &mut self,
        child: SliverChildId,
        grid_tile: Option<usize>,
        source: super::SliverKeepAliveSource,
        keep_alive: bool,
    ) -> bool {
        self.inner
            .borrow_mut()
            .update_child_retention(child, grid_tile, source, keep_alive)
    }

    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        self.inner.borrow().scroll_layout_dependency()
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let mut layout = self.inner.borrow_mut().perform_layout(constraints);
        // The handle owns the permanently pinned obstruction, not a
        // per-frame difference that grows as the header scrolls away.
        let geometry = &mut layout.geometry;
        let obstruction = geometry.max_scroll_obstruction_extent;
        self.handle.set_extent(obstruction);
        geometry.scroll_extent = (geometry.scroll_extent - obstruction).max(0.);
        geometry.layout_extent = (geometry.paint_extent - obstruction).max(0.);
        layout.absorbed_overlap = geometry.paint_extent - geometry.layout_extent;
        layout
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        self.inner.borrow_mut().set_child_extent(child, extent)
    }

    fn revision(&self) -> u64 {
        self.inner.borrow().revision()
    }

    fn tick(&mut self, now: Instant) -> bool {
        self.inner.borrow_mut().tick(now)
    }

    fn is_animating(&self) -> bool {
        self.inner.borrow().is_animating()
    }

    fn set_reduced_motion(&mut self, reduced: bool) {
        self.inner.borrow_mut().set_reduced_motion(reduced);
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn invalidate_child_measurement(&mut self, child: SliverChildId) {
        self.inner.borrow_mut().invalidate_child_measurement(child);
    }
}

pub(super) struct OverlapInjectorRenderSliver {
    pub(super) handle: SliverOverlapHandle,
}

impl RenderSliver for OverlapInjectorRenderSliver {
    fn revision(&self) -> u64 {
        self.handle.state.revision.get()
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let extent = self.handle.state.extent.get().expect(
            "SliverOverlapInjector has found no absorbed extent to inject. The SliverOverlapAbsorber must be laid out before its matching injector.",
        );
        let remaining = constraints.remaining_paint_extent.max(0.);
        let paint = extent.min(remaining);
        let layout = (extent - constraints.scroll_offset).clamp(0., remaining);
        // An injector occupies no layout space once scrolled past, but
        // still reports the outer pinned strip as painted. Later inner
        // pinned headers see that overlap and remain below the strip.
        SliverLayout::empty(SliverGeometry {
            scroll_extent: extent,
            paint_extent: paint,
            layout_extent: layout,
            max_paint_extent: extent,
            hit_test_extent: paint,
            cache_extent: layout,
            visible: paint > 0.,
            ..SliverGeometry::ZERO
        })
    }
}

impl RenderSliver for WidgetWrapRenderSliver {
    fn visit_item_slivers(
        &self,
        place: super::ItemSliverPlace,
        visit: &mut dyn FnMut(&Rc<super::ItemSliver>, super::ItemSliverPlace),
    ) {
        self.inner.borrow().visit_item_slivers(place, visit);
    }

    fn has_open_trailing_extent(&self) -> bool {
        !self.hidden && self.inner.borrow().has_open_trailing_extent()
    }

    fn append_padding_hit_path(
        &self,
        child: SliverChildId,
        path: &mut Vec<super::SliverPaddingExtents>,
    ) {
        if let Ok(inner) = self.inner.try_borrow() {
            inner.append_padding_hit_path(child, path);
        }
    }

    fn reported_cross_axis_extent(&self) -> Option<f32> {
        (!self.hidden)
            .then(|| self.inner.borrow().reported_cross_axis_extent())
            .flatten()
    }

    fn reveal_child(
        &mut self,
        child: SliverChildId,
        rect: Rect,
        options: &ShowOnScreen,
    ) -> Option<Rect> {
        self.inner.get_mut().reveal_child(child, rect, options)
    }

    fn update_child_retention(
        &mut self,
        child: SliverChildId,
        grid_tile: Option<usize>,
        source: super::SliverKeepAliveSource,
        keep_alive: bool,
    ) -> bool {
        self.inner
            .borrow_mut()
            .update_child_retention(child, grid_tile, source, keep_alive)
    }

    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        self.inner.borrow().scroll_layout_dependency()
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let mut layout = self.inner.borrow_mut().perform_layout(constraints);
        if self.hidden {
            layout.geometry = SliverGeometry::ZERO;
            layout.absorbed_overlap = 0.;
        }
        for child in &mut layout.children {
            let mut inner = child.widget.clone();
            let clips = inner.take_sliver_layers();
            child.widget = (self.wrap)(inner).restore_sliver_layers(clips);
        }
        layout
    }

    fn invalidate_child_measurement(&mut self, child: SliverChildId) {
        self.inner.borrow_mut().invalidate_child_measurement(child);
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        self.inner.borrow_mut().set_child_extent(child, extent)
    }

    fn revision(&self) -> u64 {
        self.inner.borrow().revision()
    }

    fn tick(&mut self, now: Instant) -> bool {
        self.inner.borrow_mut().tick(now)
    }

    fn is_animating(&self) -> bool {
        self.inner.borrow().is_animating()
    }

    fn set_reduced_motion(&mut self, reduced: bool) {
        self.inner.borrow_mut().set_reduced_motion(reduced);
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// Temporary ownership for globally keyed children returned by sibling
/// layout builders. A child can be claimed before or after its old slot
/// lays out, without running a builder before its constraints are known.
type ReleasedSliverBuilders =
    std::collections::HashMap<crate::GlobalKey, Option<Box<dyn RenderSliver>>>;

#[derive(Clone, Copy)]
enum SliverBuilderDonor {
    Released,
    Sibling(usize),
    Ambiguous,
}

struct SliverBuilderHandoff<'a> {
    siblings: &'a SequenceRenderSliver,
    released: ReleasedSliverBuilders,
    claimed: std::collections::HashSet<crate::GlobalKey>,
    // Initialize only when a key actually crosses slots. An ambiguous old
    // key is never used to pick a donor, even if one slot later releases it.
    donors: Option<std::collections::HashMap<crate::GlobalKey, SliverBuilderDonor>>,
}

impl<'a> SliverBuilderHandoff<'a> {
    fn new(siblings: &'a SequenceRenderSliver) -> Self {
        Self {
            siblings,
            released: std::mem::take(&mut *siblings.pending_builder_handoff.borrow_mut()),
            claimed: Default::default(),
            donors: None,
        }
    }

    fn release(&mut self, key: crate::GlobalKey, previous: Box<dyn RenderSliver>) {
        if !self.claimed.contains(&key) {
            self.released
                .entry(key)
                .and_modify(|previous| *previous = None)
                .or_insert(Some(previous));
        }
    }

    fn take(&mut self, key: crate::GlobalKey) -> Option<Box<dyn RenderSliver>> {
        if self.claimed.contains(&key) {
            return None;
        }
        let donors = self.donors.get_or_insert_with(|| {
            let mut index = std::collections::HashMap::new();
            for (&key, previous) in &self.released {
                index.insert(
                    key,
                    if previous.is_some() {
                        SliverBuilderDonor::Released
                    } else {
                        SliverBuilderDonor::Ambiguous
                    },
                );
            }
            for &slot in &self.siblings.layout_builders {
                // The currently executing builder already lent its old key
                // to this scope, and is the only borrowed sibling.
                let Ok(mut sibling) = self.siblings.children[slot].try_borrow_mut() else {
                    continue;
                };
                let Some(key) = sibling
                    .as_any_mut()
                    .and_then(|any| any.downcast_mut::<NestedLayoutBuilderRenderSliver>())
                    .and_then(|builder| builder.inner_key.as_ref())
                    .and_then(WidgetKey::global_identity)
                else {
                    continue;
                };
                index
                    .entry(key)
                    .and_modify(|donor| *donor = SliverBuilderDonor::Ambiguous)
                    .or_insert(SliverBuilderDonor::Sibling(slot));
            }
            index
        });
        let donor = donors.get(&key).copied();
        if matches!(donor, Some(SliverBuilderDonor::Ambiguous)) {
            return None;
        }
        if let Some(previous) = self.released.remove(&key) {
            return previous;
        }
        let SliverBuilderDonor::Sibling(slot) = donor? else {
            return None;
        };
        let mut sibling = self.siblings.children.get(slot)?.try_borrow_mut().ok()?;
        let builder = sibling
            .as_any_mut()?
            .downcast_mut::<NestedLayoutBuilderRenderSliver>()?;
        (builder
            .inner_key
            .as_ref()
            .and_then(WidgetKey::global_identity)
            == Some(key))
        .then(|| builder.take_inner())
    }

    fn finish(self, retry: bool) {
        if retry {
            // A scroll-offset correction can stop layout before a later
            // claimant is reached. Keep released children for its retry.
            *self.siblings.pending_builder_handoff.borrow_mut() = self.released;
        }
    }
}

/// Sequential viewport implementation shared by `CustomScrollView` and
/// sliver groups. It computes the same per-sliver constraint fields used by a
/// real viewport and scopes child identity at each boundary.
pub(super) struct SequenceRenderSliver {
    pub(super) children: Vec<RefCell<Box<dyn RenderSliver>>>,
    layout_builders: Vec<usize>,
    pending_builder_handoff: RefCell<ReleasedSliverBuilders>,
    reveal_geometry: RefCell<Vec<SliverRevealGeometry>>,
    main_axis_group: bool,
}

impl SequenceRenderSliver {
    pub(super) fn new(mut children: Vec<Box<dyn RenderSliver>>) -> Self {
        let layout_builders = children
            .iter_mut()
            .enumerate()
            .filter_map(|(slot, child)| {
                child
                    .as_any_mut()?
                    .is::<NestedLayoutBuilderRenderSliver>()
                    .then_some(slot)
            })
            .collect();
        let reveal_geometry = RefCell::new(vec![SliverRevealGeometry::default(); children.len()]);
        Self {
            children: children.into_iter().map(RefCell::new).collect(),
            layout_builders,
            pending_builder_handoff: RefCell::default(),
            reveal_geometry,
            main_axis_group: false,
        }
    }

    pub(super) fn main_axis_group(mut children: Vec<Box<dyn RenderSliver>>) -> Self {
        for child in &mut children {
            child.use_group_placement_estimate();
        }
        Self {
            main_axis_group: true,
            ..Self::new(children)
        }
    }

    fn child_reveal_geometry(&self, child: SliverChildId) -> SliverRevealGeometry {
        let index = child.scope();
        let mut geometry = self
            .reveal_geometry
            .borrow()
            .get(index)
            .copied()
            .unwrap_or_default();
        if let Some(mut sliver) = self
            .children
            .get(index)
            .and_then(|s| s.try_borrow_mut().ok())
            && let Some(group) = sliver
                .as_any_mut()
                .and_then(|sliver| sliver.downcast_mut::<Self>())
        {
            // A group's header does not obstruct its siblings in the outer
            // sequence, but it still reserves space for a target inside it.
            let nested = group.child_reveal_geometry(child.local());
            geometry.obstruction_before =
                (geometry.obstruction_before + nested.obstruction_before).min(f32::MAX);
            geometry.pins_at_edge |= nested.pins_at_edge;
        }
        geometry
    }

    fn layout_sequence(&self, constraints: SliverConstraints) -> SliverLayout {
        let children = 0..self.children.len();
        let mut handoff = (self.layout_builders.len() > 1).then(|| SliverBuilderHandoff::new(self));
        let result = if self.main_axis_group
            && constraints.growth_direction == SliverGrowthDirection::Reverse
        {
            self.layout_run(constraints, children.rev(), 0., handoff.as_mut())
        } else {
            self.layout_run(constraints, children, 0., handoff.as_mut())
        };
        if let Some(handoff) = handoff {
            handoff.finish(result.geometry.scroll_offset_correction.is_some());
        }
        result
    }

    /// Lays out `slivers` (indices into the children) one after another in
    /// that order, as Flutter `RenderViewportBase.layoutChildSequence` walks
    /// from one child with `advance`. Child identities stay scoped by each
    /// sliver's own index, whatever the walking order.
    ///
    /// `parked` shifts where slivers that are not visible and not scrolled
    /// past are placed, for a run whose Flutter `initialLayoutOffset` is
    /// clamped to the viewport while its start lies beyond it.
    fn layout_run(
        &self,
        constraints: SliverConstraints,
        slivers: impl Iterator<Item = usize>,
        parked: f32,
        mut handoff: Option<&mut SliverBuilderHandoff<'_>>,
    ) -> SliverLayout {
        // These are the same independent cursors used by Flutter's
        // RenderViewport.layoutChildSequence. `preceding_scroll_extent` is
        // the logical scroll range consumed by previous slivers, while
        // `layout_offset` is the paint/layout cursor. They intentionally
        // diverge when a sliver is pinned, overlaps content, or has already
        // moved past the trailing edge of the viewport.
        let initial_layout_offset = 0.;
        let mut layout_offset = initial_layout_offset;
        let mut remaining_cache_extent = constraints.remaining_cache_extent;
        let mut cache_origin = constraints.cache_origin;
        let mut scroll_offset = constraints.scroll_offset;
        let mut max_paint_offset = layout_offset + constraints.overlap;
        let mut preceding = 0.;
        let mut preceding_is_open = false;
        let mut preceding_obstruction = 0.;
        let mut children = Vec::new();
        let mut total_correction = None;
        let mut visual_overflow = false;
        let mut group_max_paint_extent = 0.;
        for sliver_index in slivers {
            let sliver = &self.children[sliver_index];
            let sliver_scroll_offset = scroll_offset.max(0.);
            // A sliver must not be asked to cache content before its local
            // scroll offset. This is the same corrected cache-origin rule
            // used by Flutter's viewport and is important when a viewport is
            // partially scrolled into a preceding sliver.
            let corrected_cache_origin = cache_origin.max(-sliver_scroll_offset);
            let cache_extent_correction = cache_origin - corrected_cache_origin;
            // A group consumes physical paint space according to its
            // preceding scroll extent, not the layout extent of any
            // pinned or floating children which may overlap that space.
            let (prior_paint_extent, preceding_scroll_extent) = if self.main_axis_group {
                (
                    (preceding - constraints.scroll_offset)
                        .clamp(0., constraints.remaining_paint_extent),
                    preceding + constraints.preceding_scroll_extent,
                )
            } else {
                (layout_offset - initial_layout_offset, preceding)
            };
            let overlap = max_paint_offset - prior_paint_extent - initial_layout_offset;
            let mut sliver_constraints = SliverConstraints::new(
                constraints.axis,
                constraints.reverse,
                sliver_scroll_offset,
                if preceding_is_open {
                    f32::INFINITY
                } else {
                    preceding_scroll_extent
                },
                if self.main_axis_group {
                    overlap.max(0.)
                } else {
                    overlap
                },
                (constraints.remaining_paint_extent - prior_paint_extent).max(0.),
                constraints.cross_axis_extent,
                constraints.viewport_main_axis_extent,
                (remaining_cache_extent + cache_extent_correction).max(0.),
                corrected_cache_origin,
            );
            sliver_constraints.text_direction = constraints.text_direction;
            sliver_constraints.cross_axis_direction = constraints.cross_axis_direction;
            sliver_constraints.user_scroll_direction = constraints.user_scroll_direction;
            sliver_constraints.growth_direction = constraints.growth_direction;
            sliver_constraints.safe_insets = constraints.safe_insets;
            let layout = {
                let mut render = sliver.borrow_mut();
                let layout = if handoff.is_some()
                    && self.layout_builders.binary_search(&sliver_index).is_ok()
                {
                    let builder = render
                        .as_any_mut()
                        .and_then(|any| any.downcast_mut::<NestedLayoutBuilderRenderSliver>())
                        .expect("layout builder slots keep their render type");
                    builder.layout_with_handoff(sliver_constraints, handoff.as_deref_mut())
                } else {
                    render.perform_layout(sliver_constraints)
                };
                // Preserve a finite estimate for seeking and placement,
                // but don't expose that estimate as a resolved prefix.
                preceding_is_open |= render.has_open_trailing_extent();
                layout
            };
            let geometry = layout.geometry.normalized();
            if total_correction.is_none() {
                total_correction = geometry.scroll_offset_correction;
            }

            // Flutter restarts the sequence at the first correction. Keep the
            // already laid out prefix so the retained tree remains coherent;
            // the viewport will apply the correction and run this sequence
            // again before painting.
            if geometry.scroll_offset_correction.is_some() {
                break;
            }

            // Flutter's describeApproximatePaintClip adjusts each sliver's
            // leading edge by its own overlap, not by the viewport-wide
            // obstruction total. The cache still includes the clipped rows.
            let semantic_clip_inset = if sliver_constraints.overlap != 0.
                && sliver_constraints.viewport_main_axis_extent.is_finite()
            {
                sliver_constraints.viewport_main_axis_extent
                    - sliver_constraints.remaining_paint_extent
                    + sliver_constraints.overlap
            } else {
                0.
            };
            self.reveal_geometry.borrow_mut()[sliver_index] = SliverRevealGeometry {
                pins_at_edge: geometry.max_scroll_obstruction_extent > 0.,
                obstruction_before: preceding_obstruction,
                reverse_growth: constraints.growth_direction == SliverGrowthDirection::Reverse,
                semantic_clip_inset,
                outside_paint_and_cache: !geometry.visible && geometry.cache_extent <= 0.,
                #[cfg(debug_assertions)]
                debug_region: None,
            };
            preceding_obstruction =
                (preceding_obstruction + geometry.max_scroll_obstruction_extent).min(f32::MAX);
            if self.main_axis_group {
                group_max_paint_extent += geometry.max_paint_extent;
            }
            visual_overflow |= geometry.has_visual_overflow;
            let effective_layout_offset = layout_offset + geometry.paint_origin;
            // Once a sliver is past the trailing edge its effective paint
            // offset is no longer meaningful. Its increasing scroll cursor is
            // still useful for retaining a stable content ordering, matching
            // RenderViewport's fallback placement for invisible slivers.
            let sliver_paint_offset = if geometry.visible || scroll_offset > 0. {
                effective_layout_offset
            } else {
                -scroll_offset + initial_layout_offset + parked
            };
            #[cfg(debug_assertions)]
            if geometry.visible {
                let axis = constraints.axis;
                let reversed = super::sliver_paint_geometry::is_reversed(sliver_constraints);
                let main = if reversed {
                    constraints.viewport_main_axis_extent
                        - sliver_paint_offset
                        - geometry.paint_extent
                } else {
                    sliver_paint_offset
                };
                let offset = axis.offset(main, 0.);
                let size = axis.size(geometry.paint_extent, constraints.cross_axis_extent);
                if main.is_finite() && size.width.is_finite() && size.height.is_finite() {
                    let place =
                        |rect: Rect| Rect::from_origin_size(rect.origin + offset, rect.size);
                    self.reveal_geometry.borrow_mut()[sliver_index].debug_region =
                        Some(super::geometry::DebugSliverRegion {
                            bounds: Rect::from_origin_size(offset, size),
                            axis,
                            reversed,
                            padding: sliver
                                .borrow()
                                .debug_padding_region()
                                .map(|(_, inner)| inner.map(place)),
                        });
                }
            }
            let mut sliver_children = layout.children;
            for child in &mut sliver_children {
                child.id = SliverChildId::scoped(sliver_index, child.id);
                if self.main_axis_group
                    && !geometry.visible
                    && child.placement == SliverChildPlacement::Flow
                {
                    // The Flutter group skips the paint call on an
                    // invisible sliver; keep its layout and cache intact.
                    child.placement = SliverChildPlacement::CacheOnly;
                }
                // The retained tree applies one viewport-level transform.
                // Convert Flutter's paint-space child position back into the
                // sequence's content space so that transform produces the
                // same result for normal, overlapping, and pinned slivers.
                // A pinned render sliver lays its child in its own paint
                // coordinates. Applying the local scroll offset again loses
                // the positive paint origin supplied by preceding overlap.
                let local_scroll = if child.placement == SliverChildPlacement::Pinned {
                    0.
                } else {
                    sliver_scroll_offset
                };
                child.offset = f64::from(sliver_paint_offset) + child.offset
                    - f64::from(local_scroll)
                    + f64::from(constraints.scroll_offset);
            }
            if children.is_empty() {
                // Adopt the first sliver's list: a viewport over one sliver
                // keeps its rows where that sliver laid them out.
                children = sliver_children;
            } else {
                children.append(&mut sliver_children);
            }

            max_paint_offset =
                max_paint_offset.max(effective_layout_offset + geometry.paint_extent);
            preceding += geometry.scroll_extent;
            scroll_offset -= geometry.scroll_extent;
            layout_offset += geometry.layout_extent;
            if geometry.cache_extent != 0. {
                remaining_cache_extent -= geometry.cache_extent - cache_extent_correction;
                cache_origin = (corrected_cache_origin + geometry.cache_extent).min(0.);
            }
            // Custom slivers may expose an overlap that is not represented by
            // their paint extent. Preserve it as an explicit obstruction;
            // built-in pinned headers report exactly paintExtent-layoutExtent
            // here, so this does not double-count them.
            max_paint_offset =
                max_paint_offset.max(layout_offset + layout.absorbed_overlap.max(0.));
        }
        apply_pinned_offsets(
            &mut children,
            constraints.scroll_offset,
            constraints.viewport_main_axis_extent,
        );
        let mut geometry = SliverGeometry::from_scroll_extent(constraints, preceding);
        if self.main_axis_group {
            let remaining = (preceding - constraints.scroll_offset).max(0.);
            let correction = (max_paint_offset - remaining).max(0.);
            let pinned_overflow = preceding_obstruction > remaining - constraints.overlap;
            for child in &mut children {
                if matches!(
                    child.placement,
                    SliverChildPlacement::Pinned | SliverChildPlacement::Floating
                ) {
                    let end = child.offset - f64::from(constraints.scroll_offset)
                        + f64::from(child.extent);
                    if correction > 0.
                        && (end > f64::from(remaining)
                            || (pinned_overflow && child.placement == SliverChildPlacement::Pinned))
                    {
                        child.offset -= f64::from(correction);
                    }
                    // Pinning was resolved in this group's space. The
                    // parent retains overlay order, but transforms the
                    // resulting offset instead of pinning it a second time.
                    child.placement = SliverChildPlacement::Floating;
                }
            }
            max_paint_offset -= correction;
            let paint_extent = max_paint_offset.clamp(0., constraints.remaining_paint_extent);
            geometry.paint_extent = paint_extent;
            geometry.layout_extent = paint_extent;
            geometry.hit_test_extent = paint_extent;
            geometry.max_paint_extent = group_max_paint_extent.max(paint_extent);
            geometry.cache_extent =
                calculate_cache_offset(constraints, constraints.scroll_offset.min(0.), preceding);
            geometry.visible = paint_extent > 0.;
        }
        geometry.has_visual_overflow |= visual_overflow;
        geometry.scroll_offset_correction = total_correction;
        SliverLayout {
            geometry,
            children,
            absorbed_overlap: (max_paint_offset - layout_offset).max(0.),
        }
    }
}

impl RenderSliver for SequenceRenderSliver {
    fn visit_item_slivers(
        &self,
        place: super::ItemSliverPlace,
        visit: &mut dyn FnMut(&Rc<super::ItemSliver>, super::ItemSliverPlace),
    ) {
        let reveal = self.reveal_geometry.borrow();
        for (index, (child, reveal)) in self.children.iter().zip(reveal.iter()).enumerate() {
            child
                .borrow()
                .visit_item_slivers(place.scoped(index).behind(reveal.obstruction_before), visit);
        }
    }

    fn packed_grids(&self, out: &mut Vec<super::PackedGridReport>) {
        for (scope, child) in self.children.iter().enumerate() {
            super::geometry::append_scoped_packed_grids(&**child.borrow(), scope, out);
        }
    }

    fn has_open_trailing_extent(&self) -> bool {
        self.children
            .iter()
            .any(|child| child.borrow().has_open_trailing_extent())
    }

    fn append_padding_hit_path(
        &self,
        child: SliverChildId,
        path: &mut Vec<super::SliverPaddingExtents>,
    ) {
        if let Some(sliver) = self.children.get(child.scope())
            && let Ok(sliver) = sliver.try_borrow()
        {
            sliver.append_padding_hit_path(child.local(), path);
        }
    }

    fn reveal_child(
        &mut self,
        child: SliverChildId,
        rect: Rect,
        options: &ShowOnScreen,
    ) -> Option<Rect> {
        self.children
            .get_mut(child.scope())?
            .get_mut()
            .reveal_child(child.local(), rect, options)
    }

    fn update_child_retention(
        &mut self,
        child: SliverChildId,
        grid_tile: Option<usize>,
        source: super::SliverKeepAliveSource,
        keep_alive: bool,
    ) -> bool {
        self.children.get(child.scope()).is_some_and(|sliver| {
            sliver
                .borrow_mut()
                .update_child_retention(child.local(), grid_tile, source, keep_alive)
        })
    }

    fn can_sample_startup_extents(&self) -> bool {
        self.children
            .iter()
            .any(|child| child.borrow().can_sample_startup_extents())
    }

    fn seed_uniform_scroll_positions(&mut self) {
        for child in &self.children {
            child.borrow_mut().seed_uniform_scroll_positions();
        }
    }

    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        self.children
            .iter()
            .map(|child| child.borrow().scroll_layout_dependency())
            .max()
            .unwrap_or(SliverScrollDependency::CacheWindow)
    }

    fn child_count(&self) -> Option<usize> {
        self.children.iter().try_fold(0usize, |count, child| {
            child
                .borrow()
                .child_count()
                .map(|child_count| count + child_count)
        })
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        self.layout_sequence(constraints)
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        let index = child.scope();
        self.children
            .get(index)
            .is_some_and(|sliver| sliver.borrow_mut().set_child_extent(child.local(), extent))
    }

    fn revision(&self) -> u64 {
        self.children
            .iter()
            .map(|child| child.borrow().revision())
            .fold(0, u64::wrapping_add)
    }

    fn tick(&mut self, now: Instant) -> bool {
        // Every sibling observes this frame, even when an earlier sliver
        // has already changed. A short-circuiting any() starves later tickers.
        self.children.iter().fold(false, |changed, child| {
            child.borrow_mut().tick(now) | changed
        })
    }

    fn is_animating(&self) -> bool {
        self.children
            .iter()
            .any(|child| child.borrow().is_animating())
    }

    fn set_reduced_motion(&mut self, reduced: bool) {
        for child in &self.children {
            child.borrow_mut().set_reduced_motion(reduced);
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn invalidate_child_measurement(&mut self, child: SliverChildId) {
        // Route exactly like set_child_extent so invalidation reaches the
        // sliver that owns the rebuilt descendant and no other.
        let index = child.scope();
        if let Some(sliver) = self.children.get(index) {
            sliver
                .borrow_mut()
                .invalidate_child_measurement(child.local());
        }
    }
}

/// Transfers compatible header state and provisional variable-row extents,
/// recursing by position through sequences and transparent wrappers.
pub(crate) fn transfer_retained_sliver_state(
    fresh: &mut dyn RenderSliver,
    retained: &mut dyn RenderSliver,
    probes: &mut u64,
    preserve_anchor: bool,
) {
    if let (Some(fresh), Some(retained)) = (
        fresh
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<AnimatedOpacityRenderSliver>()),
        retained
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<AnimatedOpacityRenderSliver>()),
    ) {
        fresh.adopt(retained);
        let mut fresh_inner = fresh.inner_cell().borrow_mut();
        let mut retained_inner = retained.inner_cell().borrow_mut();
        transfer_retained_sliver_state(
            &mut **fresh_inner,
            &mut **retained_inner,
            probes,
            preserve_anchor,
        );
        return;
    }
    if let (Some(fresh), Some(retained)) = (
        fresh
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<NestedLayoutBuilderRenderSliver>()),
        retained
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<NestedLayoutBuilderRenderSliver>()),
    ) {
        fresh.adopt(retained, preserve_anchor);
        return;
    }
    if adopt_indexed_keep_alives(fresh, retained, probes)
        || adopt_natural_header_state(fresh, retained)
        || adopt_persistent_header_stretch(fresh, retained)
        || adopt_box_extent(fresh, retained)
        || adopt_floating_header_state(fresh, retained)
        || adopt_variable_extent_measurements(fresh, retained, probes, preserve_anchor)
    {
        return;
    }
    if let (Some(fresh), Some(retained)) = (
        fresh
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<SequenceRenderSliver>()),
        retained
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<SequenceRenderSliver>()),
    ) {
        for (fresh_child, retained_child) in fresh.children.iter().zip(retained.children.iter()) {
            let mut fresh_sliver = fresh_child.borrow_mut();
            let mut retained_sliver = retained_child.borrow_mut();
            transfer_retained_sliver_state(
                &mut **fresh_sliver,
                &mut **retained_sliver,
                probes,
                preserve_anchor,
            );
        }
        return;
    }
    if let (Some(fresh), Some(retained)) = (
        fresh
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<CrossAxisGroupRenderSliver>()),
        retained
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<CrossAxisGroupRenderSliver>()),
    ) {
        fresh.adopt_compatible_state(retained, probes, preserve_anchor);
        return;
    }
    transfer_single_inner_sliver_state::<super::sliver_clip::ClipRenderSliver>(
        fresh,
        retained,
        probes,
        preserve_anchor,
    );
    transfer_single_inner_sliver_state::<super::sliver_layer::OpacityRenderSliver>(
        fresh,
        retained,
        probes,
        preserve_anchor,
    );
    transfer_single_inner_sliver_state::<super::item_scroll::ItemRenderSliver>(
        fresh,
        retained,
        probes,
        preserve_anchor,
    );
    transfer_single_inner_sliver_state::<PaddingRenderSliver>(
        fresh,
        retained,
        probes,
        preserve_anchor,
    );
    transfer_single_inner_sliver_state::<super::sliver_decoration::DecoratedRenderSliver>(
        fresh,
        retained,
        probes,
        preserve_anchor,
    );
    transfer_single_inner_sliver_state::<ConstrainedCrossAxisRenderSliver>(
        fresh,
        retained,
        probes,
        preserve_anchor,
    );
    transfer_single_inner_sliver_state::<WidgetWrapRenderSliver>(
        fresh,
        retained,
        probes,
        preserve_anchor,
    );
    transfer_single_inner_sliver_state::<OverlapAbsorberRenderSliver>(
        fresh,
        retained,
        probes,
        preserve_anchor,
    );
    transfer_single_inner_sliver_state::<super::sliver_semantics::SemanticsRenderSliver>(
        fresh,
        retained,
        probes,
        preserve_anchor,
    );
}

fn adopt_natural_header_state(
    fresh: &mut dyn RenderSliver,
    retained: &mut dyn RenderSliver,
) -> bool {
    let (Some(fresh), Some(retained)) = (
        fresh
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<NaturalHeaderRenderSliver>()),
        retained
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<NaturalHeaderRenderSliver>()),
    ) else {
        return false;
    };
    fresh.adopt_compatible_state(retained)
}

/// Carries positional estimates to avoid resetting unchanged lazy content to
/// the global fallback. No row correspondence is implied: explicit seeds win,
/// reused elements establish identity, and fresh elements invalidate guesses.
/// Offscreen totals remain estimates until those rows are materialized.
/// Rebuild only the formerly kept entries with the new delegate. A
/// matching descriptor keeps its focus request, but its explicit request
/// always comes from the new widget. If the static list can resolve keys,
/// remap a parked child by key instead of pinning it to its prior index.
/// Unrelated off-cache widgets are never built.
pub(super) fn transfer_keep_alives(
    retained: &FastHashMap<usize, Widget>,
    fresh: &mut FastHashMap<usize, Widget>,
    count: usize,
    build: impl Fn(usize) -> Option<Widget>,
    find_child_index: Option<&ListIndexLookup>,
    probes: &mut u64,
) {
    let mut indices: Vec<_> = retained
        .iter()
        .filter_map(|(&index, widget)| {
            (widget.keep_alive_request()
                || (widget.key().is_some()
                    && find_child_index.is_some_and(|lookup| lookup.include_active)))
            .then_some(index)
        })
        .collect();
    indices.sort_unstable();
    for index in indices {
        let old = &retained[&index];
        let destination = match (old.key(), find_child_index) {
            (Some(key), Some(lookup)) => {
                super::child_delegates::lookup_child_index(&lookup.index, key).unwrap_or(index)
            }
            _ => index,
        };
        if !old.keep_alive_request() || destination >= count || fresh.contains_key(&destination) {
            continue;
        }
        *probes += 1;
        let Some(new) = build(destination) else {
            continue;
        };
        let same_child = old.key() == new.key()
            && std::mem::discriminant(old.kind()) == std::mem::discriminant(new.kind());
        if !new.keep_alive_request() || same_child {
            fresh.insert(
                destination,
                transfer_retained_keep_alive_sources(new, old, same_child),
            );
        }
    }
}

fn transfer_retained_keep_alive_sources(new: Widget, old: &Widget, same_child: bool) -> Widget {
    let automatic =
        same_child && new.has_automatic_keep_alive_scope() && old.automatic_keep_alive_request();
    new.with_focus_keep_alive_request(same_child && old.focus_keep_alive_request())
        .with_automatic_keep_alive_request(automatic)
}

fn adopt_indexed_keep_alives(
    fresh: &mut dyn RenderSliver,
    retained: &mut dyn RenderSliver,
    probes: &mut u64,
) -> bool {
    if let (Some(fresh), Some(retained)) = (
        fresh.as_any_mut().and_then(|any| {
            any.downcast_mut::<crate::advanced_slivers::AnimatedCollectionRenderSliver>()
        }),
        retained.as_any_mut().and_then(|any| {
            any.downcast_mut::<crate::advanced_slivers::AnimatedCollectionRenderSliver>()
        }),
    ) {
        fresh.adopt_grid_keys(retained);
        return true;
    }
    if let (Some(fresh), Some(retained)) = (
        fresh
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<super::sliver_lists::ReorderableRenderSliver>()),
        retained
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<super::sliver_lists::ReorderableRenderSliver>()),
    ) {
        fresh.adopt_keyed_rows(retained);
        return true;
    }
    if let (Some(fresh), Some(retained)) = (
        fresh
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<super::sliver_lists::AnimatedExtentRenderSliver>()),
        retained
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<super::sliver_lists::AnimatedExtentRenderSliver>()),
    ) {
        fresh.adopt_keyed_rows(retained);
        return true;
    }
    if let (Some(fresh), Some(retained)) = (
        fresh
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<LayoutExtentRenderSliver>()),
        retained
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<LayoutExtentRenderSliver>()),
    ) {
        transfer_keep_alives(
            &retained.widgets,
            &mut fresh.widgets,
            fresh.item_count,
            |index| fresh.builder.build(index),
            fresh.find_child_index.as_ref(),
            probes,
        );
        return true;
    }
    if let (Some(fresh), Some(retained)) = (
        fresh
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<FixedExtentRenderSliver>()),
        retained
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<FixedExtentRenderSliver>()),
    ) {
        if fresh.item_extent == retained.item_extent {
            fresh.last_cache_range = retained.last_cache_range.clone();
            if let (Some(fresh), Some(retained)) = (
                &mut fresh.required_cache_window,
                &retained.required_cache_window,
            ) {
                fresh.adopt(retained);
            }
        }
        transfer_keep_alives(
            &retained.widgets,
            &mut fresh.widgets,
            fresh.item_count,
            |index| fresh.builder.build(index),
            fresh.find_child_index.as_ref(),
            probes,
        );
        return true;
    }
    if let (Some(fresh), Some(retained)) = (
        fresh
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<ViewportExtentRenderSliver>()),
        retained
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<ViewportExtentRenderSliver>()),
    ) {
        if fresh.find_child_index.is_some() || fresh.children.is_some() {
            fresh.adopt_keyed_keep_alives(retained, probes);
            return true;
        }
        let builder = fresh.builder.as_ref();
        transfer_keep_alives(
            &retained.widgets,
            &mut fresh.widgets,
            fresh.item_count,
            |index| builder.and_then(|builder| builder.build(index)),
            None,
            probes,
        );
        return true;
    }
    if let (Some(fresh), Some(retained)) = (
        fresh
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<GridRenderSliver>()),
        retained
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<GridRenderSliver>()),
    ) {
        fresh.packing_identity = retained.packing_identity;
        let static_lookup = explicit_grid_relocations(fresh, retained);
        let promotion = observe_grid_promotion_lookup(fresh, retained);
        transfer_keep_alives(
            &retained.widgets,
            &mut fresh.widgets,
            fresh.item_count,
            |index| fresh.builder.build(index),
            promotion
                .as_ref()
                .map(|promotion| &promotion.lookup)
                .or(fresh.find_child_index.as_ref())
                .or(static_lookup.as_ref()),
            probes,
        );
        if let Some(promotion) = promotion {
            *fresh.pending_child_moves.get_mut() = promotion.moves.take();
        }
        // An explicit list replacement updates the children that were
        // mounted at the start of this rebuild, before the new layout
        // discards cache entries. Do not queue unmaterialized slots, or
        // claim a different identity before normal keyed reconciliation.
        if !fresh.layout_keyed_tiles
            && !retained.layout_keyed_tiles
            && let (Some(next), Some(previous)) =
                (&fresh.explicit_children, &retained.explicit_children)
            && !Rc::ptr_eq(next, previous)
        {
            let mut changed: Vec<_> = retained
                .widgets
                .keys()
                .copied()
                .filter(|&index| {
                    previous
                        .get(index)
                        .zip(next.get(index))
                        .is_some_and(|(old, new)| old.key() == new.key() && !old.ptr_eq(new))
                })
                .collect();
            changed.sort_unstable();
            let pending = fresh.pending_child_rebuilds.get_mut();
            for index in changed {
                let widget = fresh
                    .widgets
                    .entry(index)
                    .or_insert_with(|| fresh.builder.required(index));
                pending.push((index, widget.clone()));
            }
        }
        return true;
    }
    if let (Some(fresh), Some(retained)) = (
        fresh
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<CustomGridRenderSliver>()),
        retained
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<CustomGridRenderSliver>()),
    ) {
        transfer_keep_alives(
            &retained.widgets,
            &mut fresh.widgets,
            fresh.item_count,
            |index| fresh.builder.build(index),
            fresh.find_child_index.as_ref(),
            probes,
        );
        return true;
    }
    if let (Some(fresh), Some(retained)) = (
        fresh
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<super::masonry::MasonryRenderSliver>()),
        retained
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<super::masonry::MasonryRenderSliver>()),
    ) {
        fresh.adopt(retained, probes);
        return true;
    }
    false
}

struct GridPromotion {
    lookup: ListIndexLookup,
    moves: Rc<RefCell<Vec<(usize, usize)>>>,
}

/// Capture the destinations the new delegate actually returned when
/// packing changes to independent tiles. Do not call the application a
/// second time, or infer an index from a key the callback did not accept.
fn observe_grid_promotion_lookup(
    fresh: &GridRenderSliver,
    retained: &GridRenderSliver,
) -> Option<GridPromotion> {
    if !fresh.layout_keyed_tiles || retained.layout_keyed_tiles {
        return None;
    }
    let lookup = fresh.find_child_index.as_ref()?;
    let callback = lookup.index.clone();
    let old_slots: HashMap<_, _> = retained
        .widgets
        .iter()
        .filter_map(|(&index, widget)| widget.key().map(|key| (key.clone(), index)))
        .collect();
    let moves = Rc::new(RefCell::new(Vec::new()));
    let recorded = moves.clone();
    let index = Rc::new(move |key: &WidgetKey| {
        let destination = callback(key);
        if let Some(new) = destination
            && let Some(&old) = old_slots.get(key)
            && old != new
        {
            recorded.borrow_mut().push((old, new));
        }
        destination
    });
    Some(GridPromotion {
        lookup: ListIndexLookup {
            index,
            include_active: lookup.include_active,
        },
        moves,
    })
}

/// Static children provide their own key-to-index mapping. Scan the new
/// list only when a previously mounted key is no longer in its old slot.
fn explicit_grid_relocations(
    fresh: &mut GridRenderSliver,
    retained: &GridRenderSliver,
) -> Option<ListIndexLookup> {
    if fresh.layout_keyed_tiles || retained.layout_keyed_tiles {
        return None;
    }
    let next = fresh.explicit_children.as_ref()?;
    let previous = retained.explicit_children.as_ref()?;
    if Rc::ptr_eq(next, previous) {
        return None;
    }
    let mut sought = HashMap::new();
    for &index in retained.widgets.keys() {
        if let Some(key) = previous.get(index).and_then(Widget::key)
            && next.get(index).and_then(Widget::key) != Some(key)
        {
            sought
                .entry(key.clone())
                .and_modify(|entry| *entry = None)
                .or_insert(Some(index));
        }
    }
    if sought.is_empty() {
        return None;
    }
    let mut destinations = HashMap::with_capacity(sought.len());
    let mut moves = Vec::with_capacity(sought.len());
    for (index, child) in next.iter().enumerate() {
        if let Some(key) = child.key()
            && let Some(Some(old)) = sought.remove(key)
        {
            destinations.insert(key.clone(), index);
            moves.push((old, index));
        }
        if sought.is_empty() {
            break;
        }
    }
    if moves.is_empty() {
        return None;
    }
    *fresh.pending_child_moves.get_mut() = moves;
    Some(ListIndexLookup {
        index: Rc::new(move |key| destinations.get(key).copied()),
        include_active: false,
    })
}

fn adopt_variable_extent_measurements(
    fresh: &mut dyn RenderSliver,
    retained: &mut dyn RenderSliver,
    probes: &mut u64,
    preserve_anchor: bool,
) -> bool {
    let (Some(fresh), Some(retained)) = (
        fresh
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<VariableExtentRenderSliver>()),
        retained
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<VariableExtentRenderSliver>()),
    ) else {
        return false;
    };
    if preserve_anchor
        && let (Some(fresh), Some(retained)) = (
            &mut fresh.required_cache_window,
            &retained.required_cache_window,
        )
    {
        fresh.adopt(retained);
    }
    // Iterate retained-measured rows only: unmeasured slots carry
    // nothing to adopt. Fresh seeds always win; only bare fallbacks
    // accept a carried measurement, recorded so reconciliation can
    // tell transferred guesses apart from explicit seeds. This
    // transfer only shields totals and first paint; per-row truth is
    // established post-mapping below.
    transfer_keep_alives(
        &retained.widgets,
        &mut fresh.widgets,
        fresh.index.len(),
        |index| fresh.builder.build(index),
        fresh.find_child_index.as_ref(),
        probes,
    );
    let fresh_len = fresh.index.len();
    // A constraints-dependent wrapper can construct a fresh render
    // descriptor around the very same uncounted child builder. Keep its
    // learned seek scale in that case, even without a requested anchor.
    // The end itself stays provisional and is checked against live rows.
    let same_open_source =
        fresh.open_end_lower_bound.is_some() && fresh.builder.same_source(&retained.builder);
    if (preserve_anchor || same_open_source)
        && fresh.sample_scroll_extent
        && retained.sample_scroll_extent
    {
        fresh.last_sampled_extent = retained.last_sampled_extent;
        fresh.last_sampled_scroll_extent = retained.last_sampled_scroll_extent;
        // A sampled startup position belongs to the retained viewport,
        // not to one generation of its child delegate. Keep the learned
        // fallback scale when the new delegate also has natural extents.
        if retained.seeded_for_startup_seek {
            fresh.seeded_for_startup_seek = true;
            fresh.seed_uniform_placement = true;
        }
        if fresh.seed_uniform_placement && retained.seed_uniform_placement {
            // Reported and physical child extents share this provisional
            // scale. Dropping it between a descriptor update and a jump
            // can clamp the jump to an artificial end before remeasurement.
            fresh.copy_estimates(&retained.index);
        }
    }
    if preserve_anchor && !fresh.tight_main_extent && !retained.tight_main_extent {
        fresh.leading_anchor = retained
            .leading_anchor
            .as_ref()
            .filter(|anchor| anchor.index < fresh_len)
            .cloned();
    }
    if preserve_anchor
        && retained.item_anchored
        && let Some((index, offset)) = fresh
            .leading_anchor
            .as_ref()
            .map(|anchor| (anchor.index, anchor.offset))
    {
        // The rows before the requested one are estimates that only the
        // retained index knows. Without them the same scroll offset would
        // show other rows.
        fresh.copy_estimates(&retained.index);
        fresh.rebuilt_prefix_anchor = Some((index, offset));
        fresh.item_anchored = true;
    }
    let reflow_prefix = preserve_anchor
        && fresh.sample_scroll_extent
        && retained.sample_scroll_extent
        && !fresh.seed_uniform_placement
        && !retained.seed_uniform_placement
        && (retained.reflow_prefix_first.is_some()
            || (fresh
                .leading_anchor
                .as_ref()
                .is_some_and(|anchor| anchor.index > 0)
                && retained
                    .widgets
                    .keys()
                    .any(|&index| retained.index.measured_extent(index) == Some(0.))));
    if fresh.sample_scroll_extent
        && retained.sample_scroll_extent
        && ((fresh.group_placement_estimate && retained.group_placement_estimate) || reflow_prefix)
        && let Some(anchor) = fresh
            .leading_anchor
            .as_ref()
            .filter(|anchor| anchor.index > 0)
    {
        let (index, offset) = (anchor.index, anchor.offset);
        let key = anchor.key.clone();
        let kind = anchor.kind;
        let child = fresh
            .widgets
            .get(&index)
            .cloned()
            .or_else(|| fresh.builder.build(index));
        if let Some(child) = child {
            if child.key() == key.as_ref() && std::mem::discriminant(child.kind()) == kind {
                fresh.rebuilt_prefix_anchor = Some((index, offset));
                fresh.reflow_prefix_first = reflow_prefix.then_some(index);
            }
            fresh.widgets.entry(index).or_insert(child);
        }
    }
    if let Some(bias) = &mut fresh.known_static_bias {
        if preserve_anchor
            && retained.known_static_bias.is_some()
            && let Some(anchor) = fresh
                .leading_anchor
                .as_ref()
                .filter(|anchor| anchor.index > 0)
            && let Some(widget) = fresh.builder.build(anchor.index)
            && widget.key() == anchor.key.as_ref()
            && std::mem::discriminant(widget.kind()) == anchor.kind
        {
            *bias = anchor.offset - fresh.index.offset_for_index(anchor.index);
        }
        // Every new extent is already known; an old measured slot would
        // overwrite the new declaration instead of preserving only position.
        return true;
    }
    let mut adopted = false;
    let before = retained.index.metrics();
    let indices = retained.index.measured_indices();
    let after = retained.index.metrics();
    *probes += after.enumeration_chunks - before.enumeration_chunks + after.enumeration_slots
        - before.enumeration_slots;
    for index in indices {
        if index >= fresh_len {
            break;
        }
        *probes += 1;
        if fresh.index.measured_extent(index).is_some() {
            continue;
        }
        if let Some(extent) = retained.index.measured_extent(index)
            && fresh.index.set_measured_extent(index, extent)
        {
            adopted = true;
            fresh.transferred.borrow_mut().insert(index);
        }
    }
    adopted
}

struct VariableSlot {
    index: MeasuredExtentIndex,
    local: usize,
    transferred: Rc<RefCell<FastHashSet<usize>>>,
    uses_explicit_scroll_corrections: bool,
}

/// Resolves a viewport-scoped child to the shared index, local row, and
/// transfer-provenance set from the same variable sliver. Descends sequences
/// by scope and through the transparent wrappers used by state transfer.
/// Non-variable shapes return `None` and manage their own measurements.
fn variable_slot_for_child(
    delegate: &dyn SliverViewportDelegate,
    child: SliverChildId,
) -> Option<VariableSlot> {
    fn slot_in_sliver(sliver: &mut dyn RenderSliver, child: SliverChildId) -> Option<VariableSlot> {
        if let Some(variable) = sliver
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<VariableExtentRenderSliver>())
        {
            // Fully declared rows already have exact extents, including
            // uniform rows represented by the index's fallback extent.
            if variable.known_static_bias.is_some() {
                return None;
            }
            return Some(VariableSlot {
                index: variable.index.clone(),
                local: usize::try_from(child.0.checked_sub(1)?).ok()?,
                transferred: variable.transferred.clone(),
                uses_explicit_scroll_corrections: variable.sample_scroll_extent
                    || variable.reflow_prefix_first.is_some(),
            });
        }
        if let Some(sequence) = sliver
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<SequenceRenderSliver>())
        {
            let child_sliver = sequence.children.get(child.scope())?;
            return slot_in_sliver(&mut **child_sliver.borrow_mut(), child.local());
        }
        if let Some(wrapper) = sliver
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<ConstrainedCrossAxisRenderSliver>())
        {
            return slot_in_sliver(&mut **wrapper.inner.borrow_mut(), child);
        }
        if let Some(wrapper) = sliver
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<super::sliver_decoration::DecoratedRenderSliver>())
        {
            let child = super::sliver_decoration::DecoratedRenderSliver::content_id(child)?;
            return slot_in_sliver(&mut **wrapper.inner.borrow_mut(), child);
        }
        if let Some(wrapper) = sliver
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<super::item_scroll::ItemRenderSliver>())
        {
            return slot_in_sliver(&mut **wrapper.inner_cell().borrow_mut(), child);
        }
        if let Some(wrapper) = sliver
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<PaddingRenderSliver>())
        {
            return slot_in_sliver(&mut **wrapper.inner.borrow_mut(), child);
        }
        if let Some(wrapper) = sliver
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<super::sliver_layer::OpacityRenderSliver>())
        {
            return slot_in_sliver(&mut **wrapper.inner_cell().borrow_mut(), child);
        }
        if let Some(wrapper) = sliver
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<AnimatedOpacityRenderSliver>())
        {
            return slot_in_sliver(&mut **wrapper.inner_cell().borrow_mut(), child);
        }
        if let Some(wrapper) = sliver
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<WidgetWrapRenderSliver>())
        {
            return slot_in_sliver(&mut **wrapper.inner.borrow_mut(), child);
        }
        if let Some(wrapper) = sliver
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<OverlapAbsorberRenderSliver>())
        {
            return slot_in_sliver(&mut **wrapper.inner.borrow_mut(), child);
        }
        None
    }
    let sequence = delegate
        .as_any()?
        .downcast_ref::<SequenceViewportDelegate>()?;
    let sequence = sequence.sequence.borrow();
    let sliver = sequence.children.get(child.scope())?;
    slot_in_sliver(&mut **sliver.borrow_mut(), child.local())
}

/// Records an identity-established measurement after element
/// reconciliation: `extent` is the retained size of the reused old
/// element now sitting at `child`. Applies only to previously
/// unseeded slots — fresh explicit seeds always stand — and reports
/// whether the index changed. Non-variable shapes report false.
pub(crate) fn adopt_reconciled_measurement(
    delegate: &dyn SliverViewportDelegate,
    child: SliverChildId,
    extent: f32,
) -> bool {
    let Some(slot) = variable_slot_for_child(delegate, child) else {
        return false;
    };
    if !extent.is_finite() || extent < 0. {
        return false;
    }
    let provisional = slot.transferred.borrow_mut().remove(&slot.local);
    if !provisional && slot.index.measured_extent(slot.local).is_some() {
        return false;
    }
    slot.index.set_measured_extent(slot.local, extent)
}

/// Natural-extent lists keep the sampled pixels when a real row reflows.
/// They request a correction explicitly for cases such as prepending a
/// leading row beyond the origin, rather than anchoring each measurement.
/// Explicit leading reflow on another variable sliver also owns correction.
pub(crate) fn sliver_uses_explicit_scroll_corrections(
    delegate: &dyn SliverViewportDelegate,
    child: SliverChildId,
) -> bool {
    variable_slot_for_child(delegate, child)
        .is_some_and(|slot| slot.uses_explicit_scroll_corrections)
}

/// Demotes a transferred guess for a fresh-mounted child back to an
/// estimate. Fires only for slots the last transfer wrote without
/// established identity, so explicit seeds and untouched fallbacks
/// are never disturbed. Non-variable shapes report false.
pub(crate) fn invalidate_transferred_measurement(
    delegate: &dyn SliverViewportDelegate,
    child: SliverChildId,
) -> bool {
    let Some(slot) = variable_slot_for_child(delegate, child) else {
        return false;
    };
    if !slot.transferred.borrow_mut().remove(&slot.local) {
        return false;
    }
    slot.index.invalidate_extent(slot.local)
}

fn adopt_persistent_header_stretch(
    fresh: &mut dyn RenderSliver,
    retained: &mut dyn RenderSliver,
) -> bool {
    let (Some(fresh), Some(retained)) = (
        fresh
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<ResizingHeaderRenderSliver>()),
        retained
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<ResizingHeaderRenderSliver>()),
    ) else {
        return false;
    };
    if fresh.scroll_behavior == retained.scroll_behavior {
        fresh.last_configured_stretch = retained.last_configured_stretch;
    }
    true
}

/// Adopts a measured box extent so replacing a viewport descriptor does not
/// flash the lazy default and spuriously move the scroll range. Pinning is
/// presentation-only; the recorded `measured_extent` transfers regardless.
fn adopt_box_extent(fresh: &mut dyn RenderSliver, retained: &mut dyn RenderSliver) -> bool {
    let (Some(fresh), Some(retained)) = (
        fresh
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<BoxRenderSliver>()),
        retained
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<BoxRenderSliver>()),
    ) else {
        return false;
    };
    if fresh.explicit_extent {
        return false;
    }
    let measured = retained.extent.get();
    if (fresh.extent.get() - measured).abs() <= f32::EPSILON {
        return false;
    }
    fresh.extent.set(measured);
    true
}

/// Adopts a measured floating extent with its reversal tracking so a
/// replacement keeps revealing without replaying hidden distance.
fn adopt_floating_header_state(
    fresh: &mut dyn RenderSliver,
    retained: &mut dyn RenderSliver,
) -> bool {
    let (Some(fresh), Some(retained)) = (
        fresh
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<FloatingHeaderRenderSliver>()),
        retained
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<FloatingHeaderRenderSliver>()),
    ) else {
        return false;
    };
    if (fresh.extent.get() - retained.extent.get()).abs() > f32::EPSILON {
        fresh.extent.set(retained.extent.get());
    }
    fresh.scroll_state = retained.scroll_state.clone();
    // The fresh subscription has seen nothing yet: carry the observed
    // activity, direction and any unconsumed transition across.
    fresh.signal.set(retained.signal.get());
    if fresh.snap != retained.snap {
        // A running snap belongs to the retained snap configuration. Without
        // an identical flag the fresh header settles to scroll-determined
        // presentation instead of inheriting a foreign animation.
        fresh.scroll_state.cancel_snap();
    }
    true
}

pub(super) trait SingleInnerSliver {
    fn adopt_outer_state(&mut self, _old: &mut Self) {}

    fn inner_cell(&mut self) -> &RefCell<Box<dyn RenderSliver>>;
}

impl SingleInnerSliver for ConstrainedCrossAxisRenderSliver {
    fn inner_cell(&mut self) -> &RefCell<Box<dyn RenderSliver>> {
        &self.inner
    }
}

impl SingleInnerSliver for PaddingRenderSliver {
    fn inner_cell(&mut self) -> &RefCell<Box<dyn RenderSliver>> {
        &self.inner
    }
}

impl SingleInnerSliver for WidgetWrapRenderSliver {
    fn inner_cell(&mut self) -> &RefCell<Box<dyn RenderSliver>> {
        &self.inner
    }
}

impl SingleInnerSliver for OverlapAbsorberRenderSliver {
    fn inner_cell(&mut self) -> &RefCell<Box<dyn RenderSliver>> {
        &self.inner
    }
}

fn transfer_single_inner_sliver_state<T: SingleInnerSliver + 'static>(
    fresh: &mut dyn RenderSliver,
    retained: &mut dyn RenderSliver,
    probes: &mut u64,
    preserve_anchor: bool,
) {
    if let (Some(fresh), Some(retained)) = (
        fresh.as_any_mut().and_then(|any| any.downcast_mut::<T>()),
        retained
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<T>()),
    ) {
        fresh.adopt_outer_state(retained);
        let mut fresh_inner = fresh.inner_cell().borrow_mut();
        let mut retained_inner = retained.inner_cell().borrow_mut();
        transfer_retained_sliver_state(
            &mut **fresh_inner,
            &mut **retained_inner,
            probes,
            preserve_anchor,
        );
    }
}

pub(super) struct SequenceViewportDelegate {
    pub(super) sequence: RefCell<SequenceRenderSliver>,
    // Empty when no direct entry is keyed. Retained state for ordinary
    // unkeyed viewports can keep its positional fast path.
    sliver_keys: Box<[Option<WidgetKey>]>,
    /// Last reduced-motion policy stamped into snap-capable descendants.
    /// `None` forces the first push, so freshly built delegates (including
    /// replacements) observe the current policy on their first frame without
    /// any rebuild. Steady-state pushes early-out on equality.
    snap_policy: Cell<Option<bool>>,
    /// Where scroll offset zero sits (Flutter `Viewport.center` and `anchor`).
    center: ViewportCenter,
}

/// Flutter `Viewport.center` and `anchor`: the sliver at `index` starts at
/// scroll offset zero, which sits `anchor` of the way down the viewport.
/// Slivers before `index` grow in reverse from there.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct ViewportCenter {
    pub(super) index: usize,
    pub(super) anchor: f32,
}

impl ViewportCenter {
    /// Whether the viewport lays out like a plain forward sequence.
    fn is_leading(self) -> bool {
        self.index == 0 && self.anchor == 0.
    }
}

impl SequenceViewportDelegate {
    pub(super) fn new(slivers: Vec<Box<dyn RenderSliver>>) -> Self {
        Self::centered(slivers, ViewportCenter::default(), Box::default())
    }

    pub(super) fn centered(
        slivers: Vec<Box<dyn RenderSliver>>,
        center: ViewportCenter,
        sliver_keys: Box<[Option<WidgetKey>]>,
    ) -> Self {
        let count = slivers.len();
        debug_assert!(sliver_keys.is_empty() || sliver_keys.len() == count);
        Self {
            sequence: RefCell::new(SequenceRenderSliver::new(slivers)),
            sliver_keys,
            snap_policy: Cell::new(None),
            center: ViewportCenter {
                index: center.index.min(count.saturating_sub(1)),
                anchor: if center.anchor.is_finite() {
                    center.anchor.clamp(0., 1.)
                } else {
                    0.
                },
            },
        }
    }

    fn key_at(&self, index: usize) -> Option<&WidgetKey> {
        self.sliver_keys.get(index).and_then(Option::as_ref)
    }

    fn unique_key_indices(&self) -> HashMap<&WidgetKey, Option<usize>> {
        let mut indices = HashMap::new();
        for (index, key) in self.sliver_keys.iter().enumerate() {
            if let Some(key) = key {
                indices
                    .entry(key)
                    .and_modify(|other| *other = None)
                    .or_insert(Some(index));
            }
        }
        indices
    }

    /// Flutter `RenderViewport._attemptLayout` around a center: the slivers
    /// before the center lay out in reverse from it, nearest first, and the
    /// center and the slivers after it lay out forward. Each side gets the
    /// paint and cache budget on its side of the center line.
    ///
    /// `constraints` are the viewport's forward constraints, whose scroll
    /// offset and overlap together carry the unclamped position. Offset zero
    /// is content position `anchor * extent`: forward children sit after it
    /// and reverse children mirror before it.
    fn layout_centered(&self, constraints: SliverConstraints) -> SliverViewportLayout {
        let sequence = self.sequence.borrow();
        let mut handoff =
            (sequence.layout_builders.len() > 1).then(|| SliverBuilderHandoff::new(&sequence));
        let extent = constraints.viewport_main_axis_extent;
        let cache = (-constraints.cache_origin).max(0.);
        let pixels = constraints.scroll_offset + constraints.overlap;
        let zero = extent * self.center.anchor;
        // `centerOffset`: the center line's distance from the leading edge.
        let center_offset = zero - pixels;
        let has_reverse = self.center.index > 0;
        // One side of the center, scrolled `scroll` past its own start: the
        // reverse side starts at the trailing edge and grows toward the
        // leading one.
        let side = |scroll: f32, overlap: f32| {
            let mut side = SliverConstraints::new(
                constraints.axis,
                constraints.reverse,
                scroll.max(0.),
                0.,
                overlap,
                (extent + scroll).clamp(0., extent),
                constraints.cross_axis_extent,
                extent,
                (extent + cache + scroll).clamp(0., extent + 2. * cache),
                (-scroll).clamp(-cache, 0.),
            );
            side.text_direction = constraints.text_direction;
            side.cross_axis_direction = constraints.cross_axis_direction;
            side.user_scroll_direction = constraints.user_scroll_direction;
            side.safe_insets = constraints.safe_insets;
            side
        };

        let mut children = Vec::new();
        let mut leading_extent = 0.;
        let mut correction = None;
        let mut reverse_overflow = false;
        if has_reverse {
            let mut reverse_constraints = side(center_offset - extent, 0.);
            reverse_constraints.growth_direction = SliverGrowthDirection::Reverse;
            reverse_constraints.user_scroll_direction =
                constraints.user_scroll_direction.reversed();
            let reverse = sequence.layout_run(
                reverse_constraints,
                (0..self.center.index).rev(),
                // Flutter starts the reverse run at the viewport's leading
                // edge while the center line is above it.
                center_offset.min(0.),
                handoff.as_mut(),
            );
            // Reverse content that moved shifts the position the other way.
            // Like a forward sequence, the laid out children stay so the
            // retained tree remains coherent until the corrected layout.
            correction = reverse
                .geometry
                .scroll_offset_correction
                .map(|delta| -delta);
            reverse_overflow = reverse.geometry.has_visual_overflow;
            leading_extent = (reverse.geometry.scroll_extent - zero).max(0.);
            children = reverse.children;
            // Mirror about the center line; the viewport keeps the
            // trailing edge when the measured extent differs.
            for child in &mut children {
                child.offset = f64::from(zero) - child.offset - f64::from(child.extent);
            }
            // Keep each sliver's children together in sliver order, as the
            // paint and semantics walks expect.
            children.compact_sort_by_key(|child: &SliverChildLayout| child.id.scope());
        }
        let forward_overlap = if has_reverse {
            0.
        } else {
            (-center_offset).min(0.)
        };
        let forward = sequence.layout_run(
            side(-center_offset, forward_overlap),
            self.center.index..sequence.children.len(),
            0.,
            handoff.as_mut(),
        );
        children.reserve(forward.children.len());
        children.extend(forward.children.into_iter().map(|mut child| {
            child.offset += f64::from(zero);
            child
        }));
        // Flutter `applyContentDimensions(min(0, min + extent * anchor),
        // max(0, max - extent * (1 - anchor)))`: the published content is
        // the leading extent plus everything from offset zero to the end.
        let mut geometry =
            SliverGeometry::from_scroll_extent(constraints, forward.geometry.scroll_extent + zero);
        geometry.has_visual_overflow |= reverse_overflow || forward.geometry.has_visual_overflow;
        geometry.scroll_offset_correction =
            correction.or(forward.geometry.scroll_offset_correction);
        if let Some(handoff) = handoff {
            handoff.finish(geometry.scroll_offset_correction.is_some());
        }
        SliverViewportLayout {
            geometry,
            children,
            leading_extent,
            reverse_slivers: self.center.index,
        }
    }
}

impl SliverViewportDelegate for SequenceViewportDelegate {
    fn visit_item_slivers(
        &self,
        viewport: f32,
        visit: &mut dyn FnMut(&Rc<super::ItemSliver>, super::ItemSliverPlace),
    ) {
        let place = super::ItemSliverPlace {
            viewport,
            center: viewport * self.center.anchor,
            obstruction: 0.,
            ..super::ItemSliverPlace::default()
        };
        self.sequence.borrow().visit_item_slivers(place, visit);
    }

    fn packed_grids(&self, out: &mut Vec<super::PackedGridReport>) {
        self.sequence.borrow().packed_grids(out);
        out.compact_sort_by_key(|grid| grid.path.scope_path());
    }

    fn single_sliver_mounts_prepended_children_in_reverse(&self) -> bool {
        let sequence = self.sequence.borrow();
        let [child] = sequence.children.as_slice() else {
            return false;
        };
        child.borrow().mounts_prepended_children_in_reverse()
    }

    fn diagnostic_center(&self) -> (Option<usize>, f32) {
        let nonempty = !self.sequence.borrow().children.is_empty();
        (nonempty.then_some(self.center.index), self.center.anchor)
    }

    #[cfg(debug_assertions)]
    fn visit_debug_slivers(&self, visit: &mut dyn FnMut(super::geometry::DebugSliverRegion)) {
        if self.center.is_leading() {
            let sequence = self.sequence.borrow();
            let geometry = sequence.reveal_geometry.borrow();
            for region in geometry.iter().filter_map(|sliver| sliver.debug_region) {
                visit(region);
            }
        }
    }

    fn has_open_leading_extent(&self) -> bool {
        self.sequence
            .borrow()
            .children
            .iter()
            .take(self.center.index)
            .any(|child| child.borrow().has_open_trailing_extent())
    }

    fn has_open_trailing_extent(&self) -> bool {
        let sequence = self.sequence.borrow();
        // Every sliver in the forward growth run contributes to the
        // trailing extent. A finite sibling cannot resolve an open lane
        // or lazy sequence, even though layout uses a finite seek estimate.
        sequence
            .children
            .iter()
            .skip(self.center.index)
            .any(|child| child.borrow().has_open_trailing_extent())
    }

    fn sliver_layout_dimensions(
        &self,
        index: usize,
    ) -> Option<incular_scroll::SliverLayoutDimensions> {
        self.sequence
            .try_borrow()
            .ok()?
            .children
            .get(index)?
            .try_borrow()
            .ok()?
            .layout_dimensions()
    }

    fn persistent_header_settings(&self, index: usize) -> Option<PersistentHeaderLayoutSettings> {
        self.sequence
            .try_borrow()
            .ok()?
            .children
            .get(index)?
            .try_borrow()
            .ok()?
            .persistent_header_settings()
    }

    fn append_padding_hit_path(&self, child: SliverChildId, path: &mut Vec<SliverPaddingExtents>) {
        if let Ok(sequence) = self.sequence.try_borrow() {
            sequence.append_padding_hit_path(child, path);
        }
    }

    fn update_child_retention(
        &self,
        child: SliverChildId,
        grid_tile: Option<usize>,
        source: super::SliverKeepAliveSource,
        keep_alive: bool,
    ) -> bool {
        self.sequence
            .borrow_mut()
            .update_child_retention(child, grid_tile, source, keep_alive)
    }

    fn can_sample_startup_extents(&self) -> bool {
        self.sequence.borrow().can_sample_startup_extents()
    }

    fn seed_uniform_scroll_positions(&self) {
        self.sequence.borrow_mut().seed_uniform_scroll_positions();
    }

    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        // Parked reverse slivers move with the position (see
        // `layout_centered`), so a viewport with slivers before its center
        // lays out again on every scroll.
        if self.center.index > 0 {
            return SliverScrollDependency::ScrollOffset;
        }
        self.sequence.borrow().scroll_layout_dependency()
    }

    fn perform_layout(&self, constraints: SliverConstraints) -> SliverViewportLayout {
        if !self.center.is_leading() {
            return self.layout_centered(constraints);
        }
        let layout = self.sequence.borrow_mut().perform_layout(constraints);
        SliverViewportLayout {
            geometry: layout.geometry,
            children: layout.children,
            leading_extent: 0.,
            reverse_slivers: 0,
        }
    }

    fn set_child_extent(&self, child: SliverChildId, extent: f32) -> bool {
        self.sequence.borrow_mut().set_child_extent(child, extent)
    }

    fn reveal_geometry(&self, child: SliverChildId) -> SliverRevealGeometry {
        self.sequence.borrow().child_reveal_geometry(child)
    }

    fn reveal_child(
        &self,
        child: SliverChildId,
        rect: Rect,
        options: &ShowOnScreen,
    ) -> Option<Rect> {
        self.sequence
            .try_borrow_mut()
            .ok()?
            .reveal_child(child, rect, options)
    }

    fn revision(&self) -> u64 {
        self.sequence.borrow().revision()
    }

    fn sliver_count(&self) -> usize {
        self.sequence.borrow().children.len()
    }

    fn sliver_pads_ends(&self, index: usize) -> Option<bool> {
        let sequence = self.sequence.try_borrow().ok()?;
        let sliver = sequence.children.get(index)?.try_borrow().ok()?;
        sliver.viewport_pads_ends()
    }

    fn sliver_padding_extents(&self, index: usize) -> Option<SliverPaddingExtents> {
        let sequence = self.sequence.try_borrow().ok()?;
        let sliver = sequence.children.get(index)?.try_borrow().ok()?;
        sliver.padding_extents()
    }

    fn child_count(&self) -> Option<usize> {
        self.sequence.borrow().child_count()
    }

    fn tick(&self, now: Instant) -> bool {
        self.sequence.borrow_mut().tick(now)
    }

    fn is_animating(&self) -> bool {
        self.sequence.borrow().is_animating()
    }

    fn set_reduced_motion(&self, reduced: bool) {
        if self.snap_policy.get() == Some(reduced) {
            return;
        }
        self.sequence.borrow_mut().set_reduced_motion(reduced);
        self.snap_policy.set(Some(reduced));
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }

    fn invalidate_sliver_child(&self, child: SliverChildId) -> bool {
        let sequence = self.sequence.borrow();
        let Some(sliver) = sequence.children.get(child.scope()) else {
            return false;
        };
        sliver
            .borrow_mut()
            .invalidate_child_measurement(child.local());
        true
    }

    fn adopt_compatible_state(
        &self,
        previous: &dyn SliverViewportDelegate,
        probes: &mut u64,
        preserve_anchor: bool,
    ) {
        let Some(previous) = previous
            .as_any()
            .and_then(|any| any.downcast_ref::<SequenceViewportDelegate>())
        else {
            return;
        };
        let preserve_anchor = preserve_anchor && self.center == previous.center;
        let fresh = self.sequence.borrow_mut();
        let retained = previous.sequence.borrow_mut();
        let adopt = |fresh_child: &RefCell<Box<dyn RenderSliver>>,
                     retained_child: &RefCell<Box<dyn RenderSliver>>,
                     probes: &mut u64| {
            transfer_retained_sliver_state(
                &mut **fresh_child.borrow_mut(),
                &mut **retained_child.borrow_mut(),
                probes,
                preserve_anchor,
            );
        };
        if self.sliver_keys.is_empty() && previous.sliver_keys.is_empty() {
            for (fresh_child, retained_child) in fresh.children.iter().zip(&retained.children) {
                adopt(fresh_child, retained_child, probes);
            }
            return;
        }

        let fresh_indices = self.unique_key_indices();
        let retained_indices = previous.unique_key_indices();
        for (index, fresh_child) in fresh.children.iter().enumerate() {
            let old_index = match self.key_at(index) {
                Some(key) if fresh_indices.get(key) == Some(&Some(index)) => {
                    retained_indices.get(key).copied().flatten()
                }
                None if previous.key_at(index).is_none() => Some(index),
                _ => None,
            };
            if let Some(retained_child) = old_index.and_then(|i| retained.children.get(i)) {
                adopt(fresh_child, retained_child, probes);
            }
        }
    }
}

/// Builds a viewport for one sliver. Box scrollables such as `ListView` and
/// `PageView` use this same retained sliver protocol as `CustomScrollView`
/// instead of maintaining a second lazy-list implementation.
pub(super) struct SliverViewportOptions {
    pub(super) controller: ScrollController,
    pub(super) axis: Axis,
    pub(super) reverse: bool,
    pub(super) physics: ScrollPhysics,
    pub(super) cache_extent: f32,
    pub(super) clip_behavior: Clip,
    pub(super) drag_start_behavior: DragStartBehavior,
    pub(super) hit_test_behavior: crate::gestures::HitTestBehavior,
    pub(super) shrink_wrap: bool,
}

pub(super) fn single_sliver_viewport(
    controller: ScrollController,
    axis: Axis,
    reverse: bool,
    physics: ScrollPhysics,
    cache_extent: f32,
    clip_behavior: Clip,
    sliver: Box<dyn RenderSliver>,
) -> Widget {
    single_sliver_viewport_with_options(
        SliverViewportOptions {
            controller,
            axis,
            reverse,
            physics,
            cache_extent,
            clip_behavior,
            drag_start_behavior: DragStartBehavior::Start,
            hit_test_behavior: crate::gestures::HitTestBehavior::Opaque,
            shrink_wrap: false,
        },
        sliver,
    )
}

pub(super) fn single_sliver_viewport_with_options(
    options: SliverViewportOptions,
    sliver: Box<dyn RenderSliver>,
) -> Widget {
    Widget::sliver_viewport_with_delegate_options(
        options.controller,
        options.axis,
        options.reverse,
        options.physics,
        options.cache_extent,
        options.shrink_wrap,
        options.clip_behavior,
        options.drag_start_behavior,
        options.hit_test_behavior,
        Rc::new(SequenceViewportDelegate::new(vec![sliver])),
    )
}

pub(super) fn sliver_child_constraints(axis: Axis, cross: f32, extent: Option<f32>) -> Constraints {
    let cross = cross.max(0.);
    match (axis, extent) {
        (Axis::Vertical, Some(extent)) => Constraints::new(cross, cross, extent, extent),
        (Axis::Horizontal, Some(extent)) => Constraints::new(extent, extent, cross, cross),
        (Axis::Vertical, None) => Constraints::new(cross, cross, 0., f32::INFINITY),
        (Axis::Horizontal, None) => Constraints::new(0., f32::INFINITY, cross, cross),
    }
}

/// Returns a conservative main-axis size for a widget that is used as a
/// sliver prototype. This is deliberately limited to dimensions that are
/// independent of the eventual viewport; widgets whose size depends on
/// ambient constraints return `None` and are measured by the retained child
/// pass instead.
pub(super) fn widget_main_extent_hint(widget: &Widget, axis: Axis) -> Option<f32> {
    fn finite(value: f32) -> Option<f32> {
        value.is_finite().then_some(value.max(0.))
    }

    fn dimension(size: Size, axis: Axis) -> Option<f32> {
        finite(axis.main_extent(size))
    }

    fn constrained(child: &Widget, axis: Axis, min: f32, max: f32) -> Option<f32> {
        let min = finite(min).unwrap_or(0.);
        let child = widget_main_extent_hint(child, axis);
        if max.is_finite() {
            let max = max.max(min);
            child
                .map(|value| value.clamp(min, max))
                .or_else(|| finite(max))
        } else {
            child.or_else(|| (min > 0.).then_some(min))
        }
    }

    let result = match widget.kind() {
        WidgetKind::Box { size, .. } => dimension(*size, axis),
        WidgetKind::Shape { size, path, .. } => {
            size.and_then(|size| dimension(size, axis)).or_else(|| {
                path.tight_bounds()
                    .and_then(|bounds| dimension(bounds.size, axis))
            })
        }
        WidgetKind::CustomPaint {
            children,
            child: Some(child),
            ..
        } => widget_main_extent_hint(&children[usize::from(*child)], axis),
        WidgetKind::CustomPaint { size, .. } => size.and_then(|size| dimension(size, axis)),
        WidgetKind::Colored { child, .. } => child
            .as_ref()
            .map_or(Some(0.), |child| widget_main_extent_hint(child, axis)),
        WidgetKind::Decorated { size, child, .. } => {
            size.and_then(|size| dimension(size, axis)).or_else(|| {
                child
                    .as_ref()
                    .map_or(Some(0.), |child| widget_main_extent_hint(child, axis))
            })
        }
        WidgetKind::Banner { child, .. } => child
            .as_ref()
            .and_then(|child| widget_main_extent_hint(child, axis)),
        WidgetKind::Button(spec) => dimension(spec.size, axis)
            .filter(|extent| *extent > 0.)
            .or_else(|| {
                spec.child
                    .as_ref()
                    .and_then(|child| widget_main_extent_hint(child, axis))
            })
            .or_else(|| dimension(spec.size, axis)),
        WidgetKind::Text { style, .. } | WidgetKind::SelectableText { style, .. } => {
            let font_size = style.size.max(1.);
            let line_height = style
                .line_height
                .map_or(font_size * 1.2, |height| match height {
                    incular_text::LineHeight::Normal => font_size * 1.2,
                    incular_text::LineHeight::Multiplier(multiplier) => {
                        font_size * multiplier.max(0.)
                    }
                    incular_text::LineHeight::Absolute(pixels) => pixels.max(0.),
                });
            finite(line_height)
        }
        WidgetKind::Image { width, height, .. } => finite(match axis {
            Axis::Horizontal => width.unwrap_or(0.),
            Axis::Vertical => height.unwrap_or(0.),
        })
        .filter(|extent| *extent > 0.),
        WidgetKind::TextField(spec) => dimension(spec.size, axis),
        WidgetKind::Padding {
            padding,
            custom_border,
            child,
        } => {
            // A custom callback needs the mounted context; do not call it
            // with a guessed direction to produce a virtual extent hint.
            if custom_border.is_some() {
                return None;
            }
            // Both directions have the same total extent; only the side changes.
            let padding = padding.resolve(incular_config::TextDirection::Ltr);
            let extent = match child.as_ref() {
                Some(child) => widget_main_extent_hint(child, axis)?,
                None => 0.,
            };
            Some(
                extent
                    + if axis.is_vertical() {
                        padding.vertical()
                    } else {
                        padding.horizontal()
                    },
            )
        }
        WidgetKind::Constrained {
            constraints,
            fill_axes,
            child,
            ..
        } => {
            // Live extents are measured, never frozen into a list hint.
            if constraints.source().is_some() {
                return None;
            }
            let constraints = constraints.current();
            // An expanding axis needs its actual viewport maximum; a
            // descendant's natural extent is not a valid prelayout hint.
            if if axis.is_vertical() {
                fill_axes.1
            } else {
                fill_axes.0
            } {
                return None;
            }
            let (min, max) = if axis.is_vertical() {
                (constraints.min_height(), constraints.max_height())
            } else {
                (constraints.min_width(), constraints.max_width())
            };
            child
                .as_ref()
                .map_or_else(|| finite(min), |child| constrained(child, axis, min, max))
        }
        WidgetKind::Limited {
            max_width,
            max_height,
            child,
        }
        | WidgetKind::Placeholder {
            max_width,
            max_height,
            child,
        } => {
            let max = if axis.is_vertical() {
                *max_height
            } else {
                *max_width
            };
            match child {
                Some(child) => widget_main_extent_hint(child, axis)
                    .map(|extent| extent.min(max))
                    .or_else(|| finite(max)),
                None => Some(0.),
            }
        }
        WidgetKind::SizedOverflow { size, .. } => finite(axis.main_extent(*size)),
        WidgetKind::Overflow {
            min_width,
            max_width,
            min_height,
            max_height,
            child,
            ..
        } => {
            let min = if axis.is_vertical() {
                min_height.unwrap_or(0.)
            } else {
                min_width.unwrap_or(0.)
            };
            let max = if axis.is_vertical() {
                max_height.unwrap_or(f32::INFINITY)
            } else {
                max_width.unwrap_or(f32::INFINITY)
            };
            child
                .as_ref()
                .and_then(|child| constrained(child, axis, min, max))
        }
        WidgetKind::Positioned {
            width,
            height,
            child,
            ..
        } => {
            let explicit = if axis.is_vertical() { *height } else { *width };
            explicit
                .and_then(finite)
                .or_else(|| widget_main_extent_hint(child, axis))
        }
        WidgetKind::Visibility {
            visible,
            hidden,
            child,
            ..
        } => {
            if *visible || hidden.layout == crate::tree::HiddenLayout::PreserveSpace {
                widget_main_extent_hint(child, axis)
            } else {
                Some(0.)
            }
        }
        WidgetKind::Unconstrained {
            child, transform, ..
        } => child.as_ref().map_or(Some(0.0), |child| {
            if transform.is_some() {
                None
            } else {
                widget_main_extent_hint(child, axis)
            }
        }),
        WidgetKind::Align { child, .. } => child
            .as_ref()
            .and_then(|child| widget_main_extent_hint(child, axis)),
        WidgetKind::ClipOval { child, .. }
        | WidgetKind::Gesture { child, .. }
        | WidgetKind::Draggable { child, .. }
        | WidgetKind::DragTarget { child, .. }
        | WidgetKind::IgnorePointer { child, .. }
        | WidgetKind::AbsorbPointer { child, .. }
        | WidgetKind::RepaintBoundary { child, .. }
        | WidgetKind::AnimationTicker { child, .. }
        | WidgetKind::Opacity { child, .. }
        | WidgetKind::ImageFilterChain { child, .. }
        | WidgetKind::Blur { child, .. }
        | WidgetKind::ViewportStretch { child, .. }
        | WidgetKind::DropShadow { child, .. }
        | WidgetKind::Blend { child, .. }
        | WidgetKind::Translate { child, .. }
        | WidgetKind::Scale { child, .. }
        | WidgetKind::Affine { child, .. }
        | WidgetKind::Rotation { child, .. } => widget_main_extent_hint(child, axis),
        WidgetKind::AnnotatedRegion { child, .. }
        | WidgetKind::CompositedTransformTarget { child, .. }
        | WidgetKind::CompositedTransformFollower { child, .. } => {
            widget_main_extent_hint(child, axis)
        }
        WidgetKind::RawInput { child, .. } => child
            .as_ref()
            .and_then(|child| widget_main_extent_hint(child, axis)),
        WidgetKind::ShaderMask { child, .. }
        | WidgetKind::BackdropFilter { child, .. }
        | WidgetKind::ColorFiltered { child, .. }
        | WidgetKind::ClipRect { child, .. }
        | WidgetKind::ClipRRect { child, .. }
        | WidgetKind::FittedBox { child, .. }
        | WidgetKind::Transform { child, .. }
        | WidgetKind::ProxyLayout { child, .. }
        | WidgetKind::ClipPath { child, .. } => child
            .as_ref()
            .map_or(Some(0.), |child| widget_main_extent_hint(child, axis)),
        WidgetKind::Baseline { child, .. } => widget_main_extent_hint(child, axis),
        WidgetKind::Flexible { child, .. } => widget_main_extent_hint(child, axis),
        WidgetKind::Flex {
            axis: flex_axis,
            children,
            spacing,
            ..
        } => {
            if *flex_axis == axis {
                let mut total = 0.;
                for child in children {
                    total += widget_main_extent_hint(child, axis)?;
                }
                let spacing = spacing.max(0.) * children.len().saturating_sub(1) as f32;
                finite(total + spacing)
            } else {
                let mut max: Option<f32> = None;
                for child in children {
                    let hint = widget_main_extent_hint(child, axis)?;
                    max = Some(max.map_or(hint, |m| m.max(hint)));
                }
                max.or(Some(0.))
            }
        }
        WidgetKind::Stack { children, .. } | WidgetKind::IndexedStack { children, .. } => children
            .iter()
            .filter_map(|child| widget_main_extent_hint(child, axis))
            .reduce(f32::max),
        // The delegate decides the size.
        WidgetKind::CustomLayout { .. } => None,
        WidgetKind::LayoutId { child, .. } => widget_main_extent_hint(child, axis),
        WidgetKind::SelectionArea { child, .. }
        | WidgetKind::SelectionContainer { child, .. }
        | WidgetKind::SelectionListener { child, .. }
        | WidgetKind::IndexedSemantics { child, .. }
        | WidgetKind::SemanticsDebugger { child, .. } => widget_main_extent_hint(child, axis),
        WidgetKind::PersistentHeader { child, .. } => widget_main_extent_hint(child, axis),
        WidgetKind::NotificationListener { child, .. } => widget_main_extent_hint(child, axis),
        WidgetKind::RawScrollbar { child, .. }
        | WidgetKind::DraggableScrollableActuator { child, .. } => {
            widget_main_extent_hint(child, axis)
        }
        // A scrollable or a layout builder obtains its main-axis extent from
        // its parent; guessing it from the child would make a prototype list
        // report a different extent from the actual viewport.
        WidgetKind::Scroll { .. }
        | WidgetKind::ListWheelScrollView { .. }
        | WidgetKind::ListWheelViewport { .. }
        | WidgetKind::DraggableScrollableSheet { .. }
        | WidgetKind::TwoDimensionalScrollView { .. }
        | WidgetKind::TwoDimensionalViewport { .. }
        | WidgetKind::SliverViewport { .. }
        | WidgetKind::LayoutBuilder { .. }
        | WidgetKind::AspectRatio { .. }
        | WidgetKind::SizeObserver { .. }
        | WidgetKind::Fractional { .. }
        | WidgetKind::ListBody { .. }
        | WidgetKind::OverflowBar { .. }
        | WidgetKind::Wrap { .. }
        | WidgetKind::Table { .. }
        | WidgetKind::InlineScale { .. } => None,
    };
    result.and_then(finite)
}

fn main_before(axis: Axis, padding: EdgeInsets) -> f32 {
    if axis.is_vertical() {
        padding.top
    } else {
        padding.left
    }
}

fn main_after(axis: Axis, padding: EdgeInsets) -> f32 {
    if axis.is_vertical() {
        padding.bottom
    } else {
        padding.right
    }
}

fn cross_before(axis: Axis, padding: EdgeInsets) -> f32 {
    if axis.is_vertical() {
        padding.left
    } else {
        padding.top
    }
}

fn cross_after(axis: Axis, padding: EdgeInsets) -> f32 {
    if axis.is_vertical() {
        padding.right
    } else {
        padding.bottom
    }
}

fn apply_pinned_offsets(children: &mut [SliverChildLayout], scroll: f32, viewport: f32) {
    let viewport = viewport.max(0.);
    // Pinned headers reserve a slot at the leading edge once their normal
    // position reaches that slot. Every subsequent pinned header uses the end
    // of the previous slot, preventing overlap while preserving the normal
    // flow position before it reaches the stack. Slivers lay out in scroll
    // space, so a reversed axis needs no separate rule: the viewport mirrors
    // the result when it positions the children.
    let mut stack = 0.;
    for child in children
        .iter_mut()
        .filter(|child| child.placement == SliverChildPlacement::Pinned)
    {
        let normal = child.offset;
        let extent = child.extent.max(0.).min(viewport);
        let current = normal - f64::from(scroll);
        if current <= f64::from(stack) {
            // This is scroll + stack: computing it through normal loses
            // low bits when the estimated child origin is far away.
            child.offset = f64::from(scroll) + f64::from(stack);
            stack += extent;
        }
    }
}
