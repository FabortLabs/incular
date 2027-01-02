//! Connects an [`ItemScrollController`] to the sliver whose items it
//! addresses. See `incular_scroll::item_scroll` for the controller.

use std::{any::Any, ops::Range, rc::Weak};

use incular_scroll::{
    FixedExtentSliverMetrics, ItemPosition, ItemScrollController, ItemTarget, ScrollItemSource,
};

use super::layout::{CustomGridRenderSliver, LayoutExtentRenderSliver, SingleInnerSliver};
use super::*;

/// Where the items of a laid-out sliver are, by physical slot, in the
/// sliver's own scroll coordinates.
///
/// A slot is one child of the sliver: an item, or a separator between items.
#[doc(hidden)]
pub trait SliverItemExtents {
    fn slot_count(&self) -> usize;

    /// The leading and trailing edge of `slot`, which is below
    /// [`slot_count`](Self::slot_count). `None` until the layout can tell.
    fn slot_edges(&mut self, slot: usize, constraints: SliverConstraints) -> Option<(f32, f32)>;

    /// Precision-preserving edge queries for slivers that store f64 positions.
    fn precise_slot_edges(
        &mut self,
        slot: usize,
        constraints: SliverConstraints,
    ) -> Option<(f64, f64)> {
        let (leading, trailing) = self.slot_edges(slot, constraints)?;
        Some((f64::from(leading), f64::from(trailing)))
    }

    /// Slots between two offsets. The ends may include a slot that only
    /// touches them.
    fn slots_between(
        &mut self,
        start: f32,
        end: f32,
        constraints: SliverConstraints,
    ) -> Range<usize>;

    /// Whether this sliver needs exact measured sparse visibility.
    fn has_sparse_visibility(&self) -> bool {
        false
    }

    /// Exact sorted, unique noncontiguous visible slots, if the sliver can have holes.
    /// Returning None leaves the original range-only path allocation-free.
    fn sparse_slots_between(
        &mut self,
        _start: f64,
        _end: f64,
        _constraints: SliverConstraints,
    ) -> Option<Vec<usize>> {
        None
    }

    /// A known-extent sliver may need several bounded geometry passes to
    /// resolve a distant target. Estimated edges can still drive animation,
    /// but must not complete a requested landing prematurely.
    fn target_ready(&self, _slot: usize) -> bool {
        true
    }

    /// Picks a scroll offset for `slot` by the best estimate, and keeps it
    /// there while the slots before it are measured.
    fn seek_slot(&mut self, _slot: usize, _constraints: SliverConstraints) {}

    /// Improves the estimate behind [`seek_slot`](Self::seek_slot) from the
    /// first rows measured around it. Returns whether it is final.
    fn refine_slot(&mut self, _slot: usize) -> bool {
        true
    }

    /// Keeps `slot` at its present offset while other slots change.
    fn hold_slot(&mut self, _slot: usize, _constraints: SliverConstraints) {}
}

/// What the viewport adds to the place of a sliver it contains.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ItemSliverPlace {
    /// The viewport's main-axis extent.
    pub(super) viewport: f32,
    /// How far into the viewport scroll offset zero starts.
    pub(super) center: f32,
    /// The height of the pinned headers that cover the leading edge.
    pub(super) obstruction: f32,
    /// The same outer-to-inner path used by the viewport's child IDs.
    /// Used only to attribute actual sizes after an unconverged layout.
    pub(super) scope_path: u32,
    pub(super) scope_depth: u8,
}

impl ItemSliverPlace {
    pub(super) fn scoped(self, index: usize) -> Self {
        if self.scope_depth >= 4 {
            return self;
        }
        let scope = index.saturating_add(1).min(u8::MAX as usize) as u32;
        Self {
            scope_path: self.scope_path | (scope << (8 * self.scope_depth)),
            scope_depth: self.scope_depth + 1,
            ..self
        }
    }

    pub(crate) fn scope_path(self) -> u32 {
        self.scope_path
    }

    pub(super) fn behind(self, obstruction: f32) -> Self {
        Self {
            obstruction: (self.obstruction + obstruction).min(self.viewport),
            ..self
        }
    }
}

/// How far the layout has come with the controller's current request.
#[derive(Clone, Copy, Default)]
struct RequestProgress {
    revision: u64,
    sought: bool,
    refined: bool,
}

/// Exact reporting excludes separator slots, but anchoring a separated list
/// must still use its first visible physical slot (which may be a separator).
#[derive(Default)]
struct VisibleSlotSet {
    items: Range<usize>,
    sparse: Option<Vec<usize>>,
    first_slot: usize,
}

/// A sliver with an item controller, shared by its viewport and the
/// controller.
#[doc(hidden)]
pub struct ItemSliver {
    inner: RefCell<Box<dyn RenderSliver>>,
    items: ItemScrollController,
    /// Two when separators take every other slot.
    slots_per_item: usize,
    constraints: Cell<Option<SliverConstraints>>,
    place: Cell<ItemSliverPlace>,
    progress: Cell<RequestProgress>,
    /// Only populated for an addressed sparse sliver when bounded layout
    /// convergence fails. These are actual final-painted edges, not the
    /// estimates that the layout deliberately retained for its next pass.
    fallback_positions: RefCell<Option<Vec<(usize, f64, f64)>>>,
}

impl ItemSliver {
    /// Runs `read` with the sliver's extents, its constraints and its item
    /// count. `None` before the first layout, while it lays out, and while
    /// it has no items.
    fn with_extents<R>(
        &self,
        read: impl FnOnce(&mut dyn SliverItemExtents, SliverConstraints, usize) -> Option<R>,
    ) -> Option<R> {
        let constraints = self.constraints.get()?;
        let mut inner = self.inner.try_borrow_mut().ok()?;
        let extents = inner.item_extents()?;
        match extents.slot_count().div_ceil(self.slots_per_item) {
            0 => None,
            items => read(extents, constraints, items),
        }
    }

    /// The scroll offsets that put the item's edges at the viewport's
    /// leading edge, in scroll order.
    fn edges(&self, index: usize) -> Option<(f64, f64)> {
        self.with_extents(|extents, constraints, items| {
            let slot = index.min(items - 1) * self.slots_per_item;
            let (leading, trailing) = extents.precise_slot_edges(slot, constraints)?;
            let center = f64::from(self.place.get().center);
            let preceding = f64::from(constraints.preceding_scroll_extent);
            Some(
                if constraints.growth_direction == SliverGrowthDirection::Reverse {
                    (center - preceding - trailing, center - preceding - leading)
                } else {
                    (center + preceding + leading, center + preceding + trailing)
                },
            )
        })
    }

    fn target_ready(&self, target: ItemTarget) -> Option<bool> {
        self.with_extents(|extents, _, items| {
            let slot = target.index.min(items - 1) * self.slots_per_item;
            Some(extents.target_ready(slot))
        })
    }

    /// Takes the next step of the pending request. Returns the scroll offset
    /// it asks for, and whether the step gave the items new places, which
    /// outdates the last layout.
    pub(crate) fn requested_offset(&self) -> Option<(f32, bool)> {
        let request = self.items.request()?;
        let revision = self.items.request_revision();
        let mut progress = self.progress.get();
        if progress.revision != revision {
            progress = RequestProgress {
                revision,
                ..RequestProgress::default()
            };
        }
        let replaced = self.with_extents(|extents, constraints, items| {
            let slot = request.target.index.min(items - 1) * self.slots_per_item;
            if !progress.sought {
                progress.sought = true;
                if request.in_view {
                    progress.refined = true;
                    extents.hold_slot(slot, constraints);
                } else {
                    extents.seek_slot(slot, constraints);
                }
                return Some(true);
            }
            if !progress.refined {
                progress.refined = extents.refine_slot(slot);
                return Some(progress.refined);
            }
            Some(false)
        })?;
        self.progress.set(progress);
        if !self.target_ready(request.target)? {
            return None;
        }
        Some((self.offset_for(request.target)?, replaced))
    }

    /// Connects the sliver to its viewport before a layout.
    pub(crate) fn mount(self: &Rc<Self>, controller: &ScrollController, place: ItemSliverPlace) {
        self.place.set(place);
        self.items.attach(controller, self.source());
    }

    /// Takes the result of a layout or a scroll. Returns the controller if
    /// its visible items changed, for the caller to announce.
    pub(crate) fn settle(
        &self,
        place: ItemSliverPlace,
        pixels: f32,
        laid_out: bool,
    ) -> Option<ItemScrollController> {
        self.place.set(place);
        if laid_out && let Some(request) = self.items.request() {
            match self.target_ready(request.target) {
                Some(true) if self.offset_for(request.target).is_some() => {
                    self.items.finish_request()
                }
                Some(false) => self.items.defer_request(pixels),
                _ => (),
            }
        }
        let visible = self.visible_details(pixels).unwrap_or_default();
        self.items
            .record_visible_details(visible.items, visible.sparse)
            .then(|| self.items.clone())
    }

    pub(crate) fn has_request(&self) -> bool {
        self.items.request().is_some()
    }

    fn source(self: &Rc<Self>) -> Weak<dyn ScrollItemSource> {
        let source: Rc<dyn ScrollItemSource> = self.clone();
        Rc::downgrade(&source)
    }

    pub(crate) fn has_sparse_visibility(&self) -> bool {
        self.with_extents(|extents, _, _| Some(extents.has_sparse_visibility()))
            .unwrap_or(false)
    }

    /// Retain only the final authoritative child measurements when the
    /// viewport cannot feed them back into its layout estimates.
    pub(crate) fn set_fallback_positions(&self, mut positions: Vec<(usize, f64, f64)>) {
        positions.sort_unstable_by_key(|(slot, _, _)| *slot);
        *self.fallback_positions.borrow_mut() = Some(positions);
    }

    fn sparse_set(&self, mut slots: Vec<usize>) -> Option<VisibleSlotSet> {
        let first_slot = *slots.first()?;
        slots.retain(|slot| slot % self.slots_per_item == 0);
        for slot in &mut slots {
            *slot /= self.slots_per_item;
        }
        let items = slots
            .first()
            .zip(slots.last())
            .map_or(0..0, |(first, last)| *first..last.saturating_add(1));
        let sparse = (items.len() != slots.len()).then_some(slots);
        Some(VisibleSlotSet {
            items,
            sparse,
            first_slot,
        })
    }

    /// The visible item range and optional exact sparse indices.
    fn visible_details(&self, pixels: f32) -> Option<VisibleSlotSet> {
        let place = self.place.get();
        if let Some(positions) = self.fallback_positions.borrow().as_ref() {
            let top = f64::from(pixels) + f64::from(place.obstruction);
            let bottom = f64::from(pixels) + f64::from(place.viewport);
            let slots = positions
                .iter()
                .filter_map(|&(slot, leading, trailing)| {
                    (trailing > leading && trailing > top && leading < bottom).then_some(slot)
                })
                .collect();
            return self.sparse_set(slots);
        }
        self.with_extents(|extents, constraints, _| {
            let preceding = f64::from(constraints.preceding_scroll_extent);
            let (top, bottom) = (
                f64::from(pixels) + f64::from(place.obstruction),
                f64::from(pixels) + f64::from(place.viewport),
            );
            let (start, end) = if constraints.growth_direction == SliverGrowthDirection::Reverse {
                let edge = f64::from(place.center) - preceding;
                (edge - bottom, edge - top)
            } else {
                let edge = f64::from(place.center) + preceding;
                (top - edge, bottom - edge)
            };
            let start = start.max(0.);
            if end <= start {
                return None;
            }
            if let Some(slots) = extents.sparse_slots_between(start, end, constraints) {
                return self.sparse_set(slots);
            }
            let (start, end) = (start as f32, end as f32);
            let mut slots = extents.slots_between(start, end, constraints);
            slots.end = slots.end.min(extents.slot_count());
            // Offsets in a long list are rounded, so a slot needs more than
            // a rounding error on screen to count as visible.
            let tolerance = (end * f32::EPSILON).max(0.01);
            while !slots.is_empty()
                && extents.slot_edges(slots.start, constraints)?.1 <= start + tolerance
            {
                slots.start += 1;
            }
            while !slots.is_empty()
                && extents.slot_edges(slots.end - 1, constraints)?.0 >= end - tolerance
            {
                slots.end -= 1;
            }
            if slots.is_empty() {
                return None;
            }
            let items =
                slots.start.div_ceil(self.slots_per_item)..slots.end.div_ceil(self.slots_per_item);
            Some(VisibleSlotSet {
                items: if items.is_empty() { 0..0 } else { items },
                sparse: None,
                first_slot: slots.start,
            })
        })
    }
}

impl ScrollItemSource for ItemSliver {
    fn offset_for(&self, target: ItemTarget) -> Option<f32> {
        let (leading, trailing) = self.edges(target.index)?;
        let place = self.place.get();
        let room = f64::from(place.viewport) - f64::from(place.obstruction) - (trailing - leading);
        let alignment = if target.alignment.is_finite() {
            f64::from(target.alignment)
        } else {
            0.
        };
        let offset = (leading - f64::from(place.obstruction) - alignment * room) as f32;
        offset.is_finite().then_some(offset)
    }

    fn jump_offset_for(&self, target: ItemTarget) -> Option<f32> {
        self.target_ready(target)?
            .then(|| self.offset_for(target))
            .flatten()
    }

    fn visible_at(&self, pixels: f32) -> Option<Range<usize>> {
        let items = self.visible_details(pixels)?.items;
        (!items.is_empty()).then_some(items)
    }

    fn position_at(&self, index: usize, pixels: f32) -> Option<ItemPosition> {
        self.with_extents(|_, _, items| (index < items).then_some(()))?;
        let measured = self
            .fallback_positions
            .borrow()
            .as_ref()
            .and_then(|positions| {
                let slot = index * self.slots_per_item;
                let i = positions
                    .binary_search_by_key(&slot, |(slot, _, _)| *slot)
                    .ok()?;
                let (_, leading, trailing) = positions[i];
                Some((leading, trailing))
            });
        let (leading, trailing) = measured.or_else(|| self.edges(index))?;
        let edge = f64::from(pixels) + f64::from(self.place.get().obstruction);
        Some(ItemPosition {
            leading: (leading - edge) as f32,
            trailing: (trailing - edge) as f32,
        })
    }

    fn hold_visible(&self, pixels: f32) {
        if let Some(visible) = self.visible_details(pixels) {
            self.with_extents(|extents, constraints, _| {
                extents.hold_slot(visible.first_slot, constraints);
                Some(())
            });
        }
    }
}

/// The transparent render sliver around an addressed one.
pub(super) struct ItemRenderSliver(Rc<ItemSliver>);

impl ItemRenderSliver {
    pub(super) fn wrap(
        items: ItemScrollController,
        slots_per_item: usize,
        inner: Box<dyn RenderSliver>,
    ) -> Box<dyn RenderSliver> {
        Box::new(Self(Rc::new(ItemSliver {
            inner: RefCell::new(inner),
            items,
            slots_per_item,
            constraints: Cell::new(None),
            place: Cell::default(),
            progress: Cell::default(),
            fallback_positions: RefCell::default(),
        })))
    }
}

impl Drop for ItemRenderSliver {
    fn drop(&mut self) {
        self.0.items.detach(&self.0.source());
    }
}

impl SingleInnerSliver for ItemRenderSliver {
    fn inner_cell(&mut self) -> &RefCell<Box<dyn RenderSliver>> {
        &self.0.inner
    }
}

impl RenderSliver for ItemRenderSliver {
    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let sliver = &self.0;
        *sliver.fallback_positions.borrow_mut() = None;
        sliver.constraints.set(Some(constraints));
        // Go to a new target before building anything, so a list that starts
        // at item 500 never builds its first rows.
        if sliver.has_request()
            && sliver.progress.get().revision != sliver.items.request_revision()
            && let Some(pixels) = sliver.items.scroll_offset()
            && let Some((wanted, _)) = sliver.requested_offset()
            && (wanted - pixels).abs() > 1.
        {
            return SliverLayout::empty(SliverGeometry {
                scroll_offset_correction: Some(wanted - pixels),
                ..SliverGeometry::ZERO
            });
        }
        sliver.inner.borrow_mut().perform_layout(constraints)
    }

    fn visit_item_slivers(
        &self,
        place: ItemSliverPlace,
        visit: &mut dyn FnMut(&Rc<ItemSliver>, ItemSliverPlace),
    ) {
        visit(&self.0, place);
    }

    /// A request counts as a change, so the viewport lays out for it even
    /// if the scroll offset stays.
    fn revision(&self) -> u64 {
        self.0
            .inner
            .borrow()
            .revision()
            .wrapping_add(self.0.items.request_revision())
    }

    fn packed_grids(&self, out: &mut Vec<PackedGridReport>) {
        self.0.inner.borrow().packed_grids(out);
    }

    fn mounts_prepended_children_in_reverse(&self) -> bool {
        self.0.inner.borrow().mounts_prepended_children_in_reverse()
    }

    fn has_open_trailing_extent(&self) -> bool {
        self.0.inner.borrow().has_open_trailing_extent()
    }

    fn layout_dimensions(&self) -> Option<incular_scroll::SliverLayoutDimensions> {
        self.0.inner.borrow().layout_dimensions()
    }

    fn use_group_placement_estimate(&mut self) {
        self.0.inner.borrow_mut().use_group_placement_estimate();
    }

    fn can_sample_startup_extents(&self) -> bool {
        self.0.inner.borrow().can_sample_startup_extents()
    }

    fn seed_uniform_scroll_positions(&mut self) {
        self.0.inner.borrow_mut().seed_uniform_scroll_positions();
    }

    fn reveal_child(
        &mut self,
        child: SliverChildId,
        rect: Rect,
        options: &ShowOnScreen,
    ) -> Option<Rect> {
        self.0.inner.borrow_mut().reveal_child(child, rect, options)
    }

    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        self.0.inner.borrow().scroll_layout_dependency()
    }

    fn child_count(&self) -> Option<usize> {
        self.0.inner.borrow().child_count()
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        self.0.inner.borrow_mut().set_child_extent(child, extent)
    }

    fn invalidate_child_measurement(&mut self, child: SliverChildId) {
        self.0
            .inner
            .borrow_mut()
            .invalidate_child_measurement(child);
    }

    fn update_child_retention(
        &mut self,
        child: SliverChildId,
        grid_tile: Option<usize>,
        source: SliverKeepAliveSource,
        keep_alive: bool,
    ) -> bool {
        self.0
            .inner
            .borrow_mut()
            .update_child_retention(child, grid_tile, source, keep_alive)
    }

    fn tick(&mut self, now: Instant) -> bool {
        self.0.inner.borrow_mut().tick(now)
    }

    fn is_animating(&self) -> bool {
        self.0.inner.borrow().is_animating()
    }

    fn set_reduced_motion(&mut self, reduced: bool) {
        self.0.inner.borrow_mut().set_reduced_motion(reduced);
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// A sliver whose children are items with an index, which an
/// [`ItemScrollController`] can scroll to.
pub trait IndexedSliver: Sliver + Sized {
    #[doc(hidden)]
    fn item_slots(&self) -> usize {
        1
    }

    /// Lets `items` scroll to this sliver's items and report the visible
    /// ones. Indices count this sliver's items only, and an item lands below
    /// the headers pinned in front of it.
    #[must_use]
    fn item_controller(self, items: &ItemScrollController) -> SliverItems<Self> {
        SliverItems {
            items: items.clone(),
            sliver: self,
        }
    }
}

impl IndexedSliver for SliverList {
    fn item_slots(&self) -> usize {
        self.slots_per_item()
    }
}
impl IndexedSliver for SliverFixedExtentList {}
impl IndexedSliver for SliverPrototypeExtentList {}
impl IndexedSliver for SliverVariedExtentList {}
impl IndexedSliver for SliverGrid {}

/// The result of [`IndexedSliver::item_controller`].
#[doc(hidden)]
pub struct SliverItems<S> {
    items: ItemScrollController,
    sliver: S,
}

impl<S: IndexedSliver> Sliver for SliverItems<S> {
    fn build(&self, controller: &ScrollController) -> Widget {
        single_sliver_viewport(
            controller.clone(),
            Axis::Vertical,
            false,
            ScrollPhysics::default(),
            DEFAULT_SLIVER_CACHE_EXTENT,
            Clip::HardEdge,
            self.create_render_sliver(controller, Axis::Vertical, false),
        )
    }

    fn sliver_key(&self) -> Option<&WidgetKey> {
        self.sliver.sliver_key()
    }

    fn cross_axis_flex(&self) -> Option<usize> {
        self.sliver.cross_axis_flex()
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        ItemRenderSliver::wrap(
            self.items.clone(),
            self.sliver.item_slots(),
            self.sliver.create_render_sliver(controller, axis, reverse),
        )
    }
}

impl SliverItemExtents for FixedExtentRenderSliver {
    fn slot_count(&self) -> usize {
        self.item_count
    }

    fn slot_edges(&mut self, slot: usize, constraints: SliverConstraints) -> Option<(f32, f32)> {
        let extent = match &self.prototype {
            Some(prototype) if !prototype.is_measured() => return None,
            Some(prototype) => prototype.extent(constraints.axis),
            None => self.item_extent,
        };
        let edge = |index: usize| (index as f64 * f64::from(extent)) as f32;
        Some((edge(slot), edge(slot + 1)))
    }

    fn slots_between(
        &mut self,
        start: f32,
        end: f32,
        constraints: SliverConstraints,
    ) -> Range<usize> {
        self.slot_edges(0, constraints).map_or(0..0, |(_, extent)| {
            FixedExtentSliverMetrics::new(self.item_count, f64::from(extent))
                .cache_range_f32(start, end)
        })
    }
}

impl SliverItemExtents for LayoutExtentRenderSliver {
    fn slot_count(&self) -> usize {
        self.extents.child_count(self.item_count)
    }

    /// Every extent before `slot` decides where it is, so this asks for the
    /// ones not asked for yet. The callback is the application's; no row is
    /// built.
    fn slot_edges(&mut self, slot: usize, constraints: SliverConstraints) -> Option<(f32, f32)> {
        self.extents
            .extend_while(self.item_count, constraints, |known, _| known <= slot);
        (slot + 1 < self.extents.prefix.len())
            .then(|| (self.extents.edge(slot), self.extents.edge(slot + 1)))
    }

    fn slots_between(
        &mut self,
        start: f32,
        end: f32,
        constraints: SliverConstraints,
    ) -> Range<usize> {
        self.extents
            .extend_while(self.item_count, constraints, |_, edge| {
                edge < f64::from(end)
            });
        let trailing = &self.extents.prefix[1..];
        let at = |offset: f32| trailing.partition_point(|&edge| edge <= f64::from(offset));
        at(start)..(at(end) + 1).min(trailing.len())
    }
}

impl SliverItemExtents for GridRenderSliver {
    fn slot_count(&self) -> usize {
        self.item_count
    }

    fn slot_edges(&mut self, slot: usize, constraints: SliverConstraints) -> Option<(f32, f32)> {
        let tile = self
            .delegate
            .get_layout(constraints)
            .geometry_for_child_index(slot);
        Some((
            tile.scroll_offset,
            tile.scroll_offset + tile.main_axis_extent,
        ))
    }

    fn slots_between(
        &mut self,
        start: f32,
        end: f32,
        constraints: SliverConstraints,
    ) -> Range<usize> {
        let layout = self.delegate.get_layout(constraints);
        tiles_between(&layout, self.item_count, start, end)
    }
}

impl SliverItemExtents for CustomGridRenderSliver {
    fn slot_count(&self) -> usize {
        self.item_count
    }

    fn slot_edges(&mut self, slot: usize, constraints: SliverConstraints) -> Option<(f32, f32)> {
        let tile = (self.layout)(constraints).geometry_for_child_index(slot);
        Some((
            tile.scroll_offset,
            tile.scroll_offset + tile.main_axis_extent,
        ))
    }

    fn slots_between(
        &mut self,
        start: f32,
        end: f32,
        constraints: SliverConstraints,
    ) -> Range<usize> {
        tiles_between(&*(self.layout)(constraints), self.item_count, start, end)
    }
}

fn tiles_between(
    layout: &dyn SliverGridLayout,
    count: usize,
    start: f32,
    end: f32,
) -> Range<usize> {
    let first = layout.min_child_index_for_scroll_offset(start).min(count);
    let last = layout
        .max_child_index_for_scroll_offset(end)
        .saturating_add(1);
    first..last.min(count).max(first)
}

impl VariableExtentRenderSliver {
    fn bias(&self) -> f32 {
        self.known_static_bias
            .unwrap_or_else(|| self.rebuilt_prefix_bias())
    }

    /// Lets the rows that are measured on screen estimate the others.
    /// Returns whether there was a row to learn from.
    fn learn_estimate(&self) -> bool {
        let guesses = self.transferred.borrow();
        let alternating = self.separated || self.alternating_slots;
        let mut samples = [(0_f64, 0_u32); 2];
        for &slot in self.widgets.keys() {
            if let Some(extent) = self.index.measured_extent(slot)
                && !guesses.contains(&slot)
            {
                let (sum, count) = &mut samples[if alternating { slot % 2 } else { 0 }];
                *sum += f64::from(extent);
                *count += 1;
            }
        }
        let average =
            |(sum, count): (f64, u32)| (count > 0).then(|| (sum / f64::from(count)) as f32);
        let Some(row) = average(samples[0]).filter(|extent| *extent > 0.) else {
            return false;
        };
        if alternating {
            let Some(separator) = average(samples[1]) else {
                return false;
            };
            self.index
                .set_alternating_unmeasured_estimate(row, separator);
        } else {
            self.index.set_unmeasured_estimate(row);
        }
        true
    }

    fn anchor_slot(&mut self, slot: usize, offset: f32) {
        // Whatever an earlier rebuild or scroll held in place gives way.
        self.reflow_prefix_first = None;
        self.reflow_prefix_probe = None;
        self.leading_anchor = None;
        self.reentered_leading_range = None;
        self.rebuilt_prefix_anchor = Some((slot, offset));
        self.item_anchored = true;
    }
}

impl SliverItemExtents for VariableExtentRenderSliver {
    fn slot_count(&self) -> usize {
        self.index.len()
    }

    fn slot_edges(&mut self, slot: usize, _: SliverConstraints) -> Option<(f32, f32)> {
        let bias = self.bias();
        Some((
            self.index.offset_for_index(slot) + bias,
            self.index.offset_for_index(slot + 1) + bias,
        ))
    }

    fn slots_between(&mut self, start: f32, end: f32, _: SliverConstraints) -> Range<usize> {
        let bias = self.bias();
        let start = (start - bias).max(0.);
        self.index
            .flutter_child_range(start, (end - bias - start).max(0.), 0.)
    }

    fn seek_slot(&mut self, slot: usize, _: SliverConstraints) {
        if self.known_static_bias.is_none() {
            self.learn_estimate();
            self.anchor_slot(slot, self.index.offset_for_index(slot));
        }
    }

    fn refine_slot(&mut self, slot: usize) -> bool {
        // The rows around the target are a better sample than the ones the
        // list came from, and the only sample for a list that starts here.
        self.known_static_bias.is_some()
            || (self.learn_estimate() && {
                self.anchor_slot(slot, self.index.offset_for_index(slot));
                true
            })
    }

    fn hold_slot(&mut self, slot: usize, _: SliverConstraints) {
        if self.known_static_bias.is_none() {
            let offset = self.index.offset_for_index(slot) + self.bias();
            self.learn_estimate();
            self.anchor_slot(slot, offset);
        }
    }
}
