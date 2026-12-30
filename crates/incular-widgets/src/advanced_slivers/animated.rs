use super::*;
use crate::{
    EdgeInsetsGeometry, ScrollCacheExtent, SliverGridRegularTileLayout, SliverPadding,
    SliverSafeArea, tree::Key,
};
use incular_config::Clip;
use incular_core::fast_hash::FastHashMap;

const DEFAULT_ANIMATION_DURATION: Duration = Duration::from_millis(300);
const DEFAULT_ITEM_EXTENT: f32 = 48.0;

/// The lifecycle phase of one retained animated collection item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimatedItemPhase {
    /// The item is at its steady animation value and is neither entering nor leaving.
    Stable,
    /// The item is entering, with its animation moving toward one.
    Incoming,
    /// The item is leaving, with its animation moving toward zero.
    Outgoing,
}

/// A frame-stable snapshot passed to animated collection builders.
///
/// `id` remains stable across insertion/removal index shifts.  `index` is the
/// current logical index for live items and the original logical index for an
/// outgoing item, which lets a removed-item builder keep rendering its old
/// content while the collection is already reporting its shorter length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimatedItem {
    /// Stable identity retained across insertion and removal index shifts.
    pub id: u64,
    /// Live logical index, or the retained index used to paint an outgoing item.
    pub index: usize,
    /// Current animation value clamped to the inclusive range `0.0..=1.0`.
    pub value: f32,
    /// Whether the item is stable, entering or leaving the collection.
    pub phase: AnimatedItemPhase,
}

impl AnimatedItem {
    /// Returns whether this item is entering the collection.
    #[must_use]
    pub fn is_incoming(self) -> bool {
        self.phase == AnimatedItemPhase::Incoming
    }

    /// Returns whether this item is leaving the collection.
    #[must_use]
    pub fn is_outgoing(self) -> bool {
        self.phase == AnimatedItemPhase::Outgoing
    }

    /// Returns whether this item is in its stable phase.
    #[must_use]
    pub fn is_stable(self) -> bool {
        self.phase == AnimatedItemPhase::Stable
    }
}

/// Builds a live item from its logical index and current animation snapshot.
pub type AnimatedItemBuilder = Rc<dyn Fn(usize, AnimatedItem) -> Widget>;
/// Builds retained outgoing content from its current animation snapshot.
pub type AnimatedRemovedItemBuilder = Rc<dyn Fn(AnimatedItem) -> Widget>;

struct AnimatedEntry {
    id: u64,
    animation: AnimationController,
    phase: AnimatedItemPhase,
    original_index: usize,
    removed_builder: Option<AnimatedRemovedItemBuilder>,
}

impl AnimatedEntry {
    fn new(id: u64, duration: Duration) -> Self {
        let animation = AnimationController::new(duration);
        animation.set_value(0.0);
        Self {
            id,
            animation,
            phase: AnimatedItemPhase::Incoming,
            original_index: 0,
            removed_builder: None,
        }
    }
}

struct AnimatedCollectionState {
    entries: Vec<AnimatedEntry>,
    removed_separator_builder: Option<AnimatedItemBuilder>,
    next_id: u64,
    duration: Duration,
    revision: u64,
    structure_revision: u64,
}

impl AnimatedCollectionState {
    fn new(item_count: usize, duration: Duration) -> Self {
        let mut next_id: u64 = 1;
        let entries = (0..item_count)
            .map(|_| {
                let id = next_id;
                next_id = next_id
                    .checked_add(1)
                    .expect("animated collection identity space exhausted");
                let animation = AnimationController::new(duration);
                animation.set_value(1.0);
                AnimatedEntry {
                    id,
                    animation,
                    phase: AnimatedItemPhase::Stable,
                    original_index: 0,
                    removed_builder: None,
                }
            })
            .collect();
        Self {
            entries,
            removed_separator_builder: None,
            next_id,
            duration,
            revision: 1,
            structure_revision: 1,
        }
    }

    fn logical_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.phase != AnimatedItemPhase::Outgoing)
            .count()
    }

    fn physical_index_for_logical(&self, logical_index: usize) -> Option<usize> {
        let mut live_index = 0;
        for (physical_index, entry) in self.entries.iter().enumerate() {
            if entry.phase == AnimatedItemPhase::Outgoing {
                continue;
            }
            if live_index == logical_index {
                return Some(physical_index);
            }
            live_index += 1;
        }
        (logical_index == live_index).then_some(self.entries.len())
    }

    fn snapshots(&self) -> Vec<AnimatedItem> {
        let mut logical_index = 0;
        self.entries
            .iter()
            .map(|entry| {
                let index = if entry.phase == AnimatedItemPhase::Outgoing {
                    entry.original_index
                } else {
                    let index = logical_index;
                    logical_index += 1;
                    index
                };
                AnimatedItem {
                    id: entry.id,
                    index,
                    value: entry.animation.value().clamp(0.0, 1.0),
                    phase: entry.phase,
                }
            })
            .collect()
    }
}

/// Shared insertion/removal state for `AnimatedList`, `AnimatedGrid`, and
/// `SliverAnimatedGrid`.
#[derive(Clone)]
pub struct AnimatedCollectionController {
    state: Rc<RefCell<AnimatedCollectionState>>,
}

impl AnimatedCollectionController {
    /// Creates `item_count` stable items with a 300 ms animation duration.
    #[must_use]
    pub fn new(item_count: usize) -> Self {
        Self::with_duration(item_count, DEFAULT_ANIMATION_DURATION)
    }

    /// Creates `item_count` stable items with the supplied animation duration.
    #[must_use]
    pub fn with_duration(item_count: usize, duration: Duration) -> Self {
        Self {
            state: Rc::new(RefCell::new(AnimatedCollectionState::new(
                item_count, duration,
            ))),
        }
    }

    /// Returns the number of live items, excluding items animating out.
    #[must_use]
    pub fn item_count(&self) -> usize {
        let state = self.state.borrow();
        let slots = state.logical_count();
        if state.removed_separator_builder.is_some() {
            slots.div_ceil(2)
        } else {
            slots
        }
    }

    fn configure_separators(&self, builder: AnimatedItemBuilder) {
        let mut state = self.state.borrow_mut();
        if state.removed_separator_builder.is_some() {
            state.removed_separator_builder = Some(builder);
            return;
        }
        assert!(
            state
                .entries
                .iter()
                .all(|entry| entry.phase == AnimatedItemPhase::Stable),
            "attach an animated list's separators before starting edits",
        );
        state.removed_separator_builder = Some(builder);
        let items = std::mem::take(&mut state.entries);
        let duration = state.duration;
        state
            .entries
            .reserve(items.len().saturating_mul(2).saturating_sub(1));
        for (index, item) in items.into_iter().enumerate() {
            if index != 0 {
                let id = state.next_id;
                state.next_id = id
                    .checked_add(1)
                    .expect("animated list separator identity exhausted");
                let animation = AnimationController::new(duration);
                animation.set_value(1.);
                state.entries.push(AnimatedEntry {
                    id,
                    animation,
                    phase: AnimatedItemPhase::Stable,
                    original_index: 0,
                    removed_builder: None,
                });
            }
            state.entries.push(item);
        }
        state.revision = state.revision.checked_add(1).expect("revision exhausted");
        state.structure_revision = state
            .structure_revision
            .checked_add(1)
            .expect("structure revision exhausted");
    }

    /// Returns the number of retained slots, including outgoing items.
    #[must_use]
    pub fn physical_item_count(&self) -> usize {
        self.state.borrow().entries.len()
    }

    /// Returns the default duration for insertions and removals.
    #[must_use]
    pub fn duration(&self) -> Duration {
        self.state.borrow().duration
    }

    /// Updates the default duration and every retained item's animation duration.
    pub fn set_duration(&self, duration: Duration) {
        let mut state = self.state.borrow_mut();
        state.duration = duration;
        for entry in &state.entries {
            entry.animation.set_duration(duration);
        }
        state.revision = state.revision.checked_add(1).expect("revision exhausted");
    }

    /// Returns the revision advanced by structural, duration or animation changes.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.state.borrow().revision
    }

    /// Returns the revision advanced when physical slots are inserted or discarded.
    #[must_use]
    pub fn structure_revision(&self) -> u64 {
        self.state.borrow().structure_revision
    }

    /// Returns whether any retained item has an active animation.
    #[must_use]
    pub fn is_animating(&self) -> bool {
        self.state
            .borrow()
            .entries
            .iter()
            .any(|entry| entry.animation.is_active())
    }

    /// Returns snapshots in physical paint order. Outgoing snapshots remain
    /// present until their reverse animation reaches zero. A separated list
    /// includes separator slots here; use `item_at` for logical items.
    #[must_use]
    pub fn entries(&self) -> Vec<AnimatedItem> {
        self.state.borrow().snapshots()
    }

    /// Returns the live item at a logical index, or `None` when out of bounds.
    #[must_use]
    pub fn item_at(&self, index: usize) -> Option<AnimatedItem> {
        let state = self.state.borrow();
        let slot = if state.removed_separator_builder.is_some() {
            index.checked_mul(2)?
        } else {
            index
        };
        state
            .snapshots()
            .into_iter()
            .filter(|entry| !entry.is_outgoing())
            .nth(slot)
            .map(|item| AnimatedItem { index, ..item })
    }

    /// Returns a shared animation handle for a retained identity, including outgoing items.
    #[must_use]
    pub fn animation_for_id(&self, id: u64) -> Option<AnimationController> {
        self.state
            .borrow()
            .entries
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.animation.clone())
    }

    /// Returns a shared animation handle for the live item at a logical index.
    #[must_use]
    pub fn animation_for_index(&self, index: usize) -> Option<AnimationController> {
        self.item_at(index)
            .and_then(|entry| self.animation_for_id(entry.id))
    }

    fn removed_builder_for(&self, id: u64) -> Option<AnimatedRemovedItemBuilder> {
        self.state
            .borrow()
            .entries
            .iter()
            .find(|entry| entry.id == id)
            .and_then(|entry| entry.removed_builder.clone())
    }

    /// Inserts a new item before the live logical item at `index`.
    pub fn insert(&self, index: usize, now: Instant) -> u64 {
        self.insert_with_duration(index, now, self.duration())
    }

    /// Inserts an incoming item with a custom duration and returns its stable identity.
    /// Indices beyond the live item count append to the collection.
    pub fn insert_with_duration(&self, index: usize, now: Instant, duration: Duration) -> u64 {
        if self.state.borrow().removed_separator_builder.is_none() {
            return self.insert_slot(index, now, duration);
        }
        let count = self.item_count();
        assert!(
            index <= count,
            "animated list insertion index is out of bounds"
        );
        if count == 0 {
            return self.insert_slot(0, now, duration);
        }
        let slot = index
            .checked_mul(2)
            .expect("animated list insertion index overflow");
        if index == count {
            self.insert_slot(slot - 1, now, duration);
            self.insert_slot(slot, now, duration)
        } else {
            let id = self.insert_slot(slot, now, duration);
            self.insert_slot(slot + 1, now, duration);
            id
        }
    }

    fn insert_slot(&self, index: usize, now: Instant, duration: Duration) -> u64 {
        let mut state = self.state.borrow_mut();
        let logical_index = index.min(state.logical_count());
        let physical_index = state
            .physical_index_for_logical(logical_index)
            .unwrap_or(state.entries.len());
        if state.removed_separator_builder.is_none() {
            for entry in &mut state.entries {
                if entry.phase == AnimatedItemPhase::Outgoing
                    && entry.original_index >= logical_index
                {
                    entry.original_index = entry.original_index.saturating_add(1);
                }
            }
        }
        let id = state.next_id;
        state.next_id = state
            .next_id
            .checked_add(1)
            .expect("animated collection identity space exhausted");
        let mut entry = AnimatedEntry::new(id, duration);
        entry.original_index = logical_index;
        entry.animation.forward(now);
        state.entries.insert(physical_index, entry);
        state.revision = state.revision.checked_add(1).expect("revision exhausted");
        state.structure_revision = state
            .structure_revision
            .checked_add(1)
            .expect("structure revision exhausted");
        id
    }

    /// Inserts an incoming item using [`Self::insert`].
    pub fn insert_at(&self, index: usize, now: Instant) -> u64 {
        self.insert(index, now)
    }

    /// Inserts consecutive incoming items and returns their identities in insertion order.
    pub fn insert_all(&self, index: usize, count: usize, now: Instant) -> Vec<u64> {
        let mut inserted = Vec::new();
        let mut target = index;
        for _ in 0..count {
            inserted.push(self.insert(target, now));
            target = target.saturating_add(1);
        }
        inserted
    }

    /// Inserts an incoming item using the current time.
    pub fn insert_item(&self, index: usize) -> u64 {
        self.insert(index, incular_core::time::now())
    }

    /// Starts an outgoing animation for the live item at `index`. Its slot
    /// remains in the physical list until `tick` observes completion.
    pub fn remove(&self, index: usize, now: Instant) -> Option<u64> {
        self.remove_with_builder(index, now, None)
    }

    /// Starts an outgoing animation using [`Self::remove`].
    pub fn remove_at(&self, index: usize, now: Instant) -> Option<u64> {
        self.remove(index, now)
    }

    /// Starts an outgoing animation using the current time.
    pub fn remove_item(&self, index: usize) -> Option<u64> {
        self.remove(index, incular_core::time::now())
    }

    /// Removes a live item and optionally retains a builder for its outgoing content.
    /// Returns the item's identity, or `None` when the logical index is out of bounds.
    pub fn remove_with_builder(
        &self,
        index: usize,
        now: Instant,
        removed_builder: Option<AnimatedRemovedItemBuilder>,
    ) -> Option<u64> {
        self.remove_with_builder_and_duration(index, now, self.duration(), removed_builder)
    }

    fn remove_with_builder_and_duration(
        &self,
        index: usize,
        now: Instant,
        duration: Duration,
        removed_builder: Option<AnimatedRemovedItemBuilder>,
    ) -> Option<u64> {
        let separator = self.state.borrow().removed_separator_builder.clone();
        let Some(separator) = separator else {
            return self.remove_slot(index, now, duration, removed_builder);
        };
        let count = self.item_count();
        assert!(
            index < count,
            "animated list removal index is out of bounds"
        );
        let slot = index
            .checked_mul(2)
            .expect("animated list removal index overflow");
        let item_builder = removed_builder.map(|builder| {
            Rc::new(move |item| builder(AnimatedItem { index, ..item }))
                as AnimatedRemovedItemBuilder
        });
        let id = self.remove_slot(slot, now, duration, item_builder)?;
        if count > 1 {
            // The removed item is already excluded from live slot indices.
            // At the tail, remove its preceding separator; otherwise remove
            // the separator that has just shifted into the item's old slot.
            let (separator_slot, separator_index) = if index + 1 == count {
                (slot - 1, index - 1)
            } else {
                (slot, index)
            };
            let builder: AnimatedRemovedItemBuilder = Rc::new(move |item| {
                separator(
                    separator_index,
                    AnimatedItem {
                        index: separator_index,
                        ..item
                    },
                )
            });
            self.remove_slot(separator_slot, now, duration, Some(builder));
        }
        Some(id)
    }

    fn remove_slot(
        &self,
        index: usize,
        now: Instant,
        duration: Duration,
        removed_builder: Option<AnimatedRemovedItemBuilder>,
    ) -> Option<u64> {
        let mut state = self.state.borrow_mut();
        let physical_index = state.physical_index_for_logical(index)?;
        let id = {
            if state.removed_separator_builder.is_none() {
                for existing in &mut state.entries {
                    if existing.phase == AnimatedItemPhase::Outgoing
                        && existing.original_index >= index
                    {
                        existing.original_index = existing.original_index.saturating_sub(1);
                    }
                }
            }
            let entry = state.entries.get_mut(physical_index)?;
            if entry.phase == AnimatedItemPhase::Outgoing {
                return None;
            }
            entry.original_index = index;
            entry.removed_builder = removed_builder;
            // Flutter reverses the same in-flight insertion controller;
            // an already stable item starts a controller of the new duration.
            if entry.phase != AnimatedItemPhase::Incoming {
                entry.animation.set_duration(duration);
            }
            entry.phase = AnimatedItemPhase::Outgoing;
            entry.animation.reverse(now);
            entry.id
        };
        state.revision = state.revision.checked_add(1).expect("revision exhausted");
        Some(id)
    }

    /// Removes a live item with a builder that paints it during its outgoing animation.
    /// Returns the item's identity, or `None` when the logical index is out of bounds.
    pub fn remove_at_with_builder<W, F>(
        &self,
        index: usize,
        now: Instant,
        removed_builder: F,
    ) -> Option<u64>
    where
        W: Into<Widget> + 'static,
        F: Fn(AnimatedItem) -> W + 'static,
    {
        self.remove_with_builder(
            index,
            now,
            Some(Rc::new(move |item| removed_builder(item).into())),
        )
    }

    /// Removes one item with a custom builder and reverse duration. If
    /// still entering, the item reverses its original animation instead.
    pub fn remove_at_with_builder_and_duration<W, F>(
        &self,
        index: usize,
        now: Instant,
        duration: Duration,
        removed_builder: F,
    ) -> Option<u64>
    where
        W: Into<Widget> + 'static,
        F: Fn(AnimatedItem) -> W + 'static,
    {
        self.remove_with_builder_and_duration(
            index,
            now,
            duration,
            Some(Rc::new(move |item| removed_builder(item).into())),
        )
    }

    /// Animates all live items out and returns their identities in reverse logical order.
    pub fn remove_all(&self, now: Instant) -> Vec<u64> {
        let count = self.item_count();
        (0..count)
            .rev()
            .filter_map(|index| self.remove(index, now))
            .collect()
    }

    /// Removes all live items with the supplied outgoing-content builder.
    /// Returns their identities in reverse logical order.
    pub fn remove_all_with_builder<W, F>(&self, now: Instant, removed_builder: F) -> Vec<u64>
    where
        W: Into<Widget> + 'static,
        F: Fn(AnimatedItem) -> W + 'static,
    {
        self.remove_all_with_builder_and_duration(now, self.duration(), removed_builder)
    }

    /// Removes live items but leaves previously outgoing items on their
    /// original durations and builders, even if their slots are visible.
    pub fn remove_all_with_builder_and_duration<W, F>(
        &self,
        now: Instant,
        duration: Duration,
        removed_builder: F,
    ) -> Vec<u64>
    where
        W: Into<Widget> + 'static,
        F: Fn(AnimatedItem) -> W + 'static,
    {
        let builder: AnimatedRemovedItemBuilder = Rc::new(move |item| removed_builder(item).into());
        let count = self.item_count();
        (0..count)
            .rev()
            .filter_map(|index| {
                self.remove_with_builder_and_duration(index, now, duration, Some(builder.clone()))
            })
            .collect()
    }

    /// Advances every retained item and removes outgoing slots only after
    /// their reverse animation has reached zero.
    pub fn tick(&self, now: Instant) -> bool {
        let mut state = self.state.borrow_mut();
        let mut changed = false;
        for entry in &mut state.entries {
            changed |= entry.animation.tick(now);
            if entry.phase == AnimatedItemPhase::Incoming
                && !entry.animation.is_active()
                && entry.animation.value() >= 1.0
            {
                entry.phase = AnimatedItemPhase::Stable;
                changed = true;
            }
        }
        let before = state.entries.len();
        state.entries.retain(|entry| {
            !(entry.phase == AnimatedItemPhase::Outgoing
                && !entry.animation.is_active()
                && entry.animation.value() <= 0.0)
        });
        if state.entries.len() != before {
            state.structure_revision = state
                .structure_revision
                .checked_add(1)
                .expect("structure revision exhausted");
            changed = true;
        }
        if changed {
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
        }
        changed
    }
}

/// Insertion and removal controller for [`AnimatedList`].
pub type AnimatedListController = AnimatedCollectionController;
/// Insertion and removal controller for [`AnimatedGrid`].
pub type AnimatedGridController = AnimatedCollectionController;
/// Insertion and removal controller for [`SliverAnimatedGrid`].
pub type SliverAnimatedGridController = AnimatedCollectionController;

type FindGridChildIndex = Rc<dyn Fn(&Key) -> Option<usize>>;

#[derive(Clone)]
enum CollectionLayout {
    List,
    Grid(SliverGridDelegate),
}

#[derive(Clone)]
struct AnimatedCollectionSliver {
    controller: AnimatedCollectionController,
    builder: AnimatedItemBuilder,
    removed_builder: Option<AnimatedRemovedItemBuilder>,
    layout: CollectionLayout,
    scale_list_extents: bool,
    find_grid_child_index: Option<FindGridChildIndex>,
}

impl AnimatedCollectionSliver {
    fn list(
        controller: AnimatedCollectionController,
        builder: AnimatedItemBuilder,
        removed_builder: Option<AnimatedRemovedItemBuilder>,
    ) -> Self {
        Self {
            controller,
            builder,
            removed_builder,
            layout: CollectionLayout::List,
            scale_list_extents: false,
            find_grid_child_index: None,
        }
    }

    fn grid(
        controller: AnimatedCollectionController,
        delegate: SliverGridDelegate,
        builder: AnimatedItemBuilder,
        removed_builder: Option<AnimatedRemovedItemBuilder>,
    ) -> Self {
        Self {
            controller,
            builder,
            removed_builder,
            layout: CollectionLayout::Grid(delegate),
            scale_list_extents: false,
            find_grid_child_index: None,
        }
    }

    fn render(&self) -> AnimatedCollectionRenderSliver {
        AnimatedCollectionRenderSliver::new(
            self.controller.clone(),
            self.builder.clone(),
            self.removed_builder.clone(),
            self.layout.clone(),
            self.scale_list_extents,
            self.find_grid_child_index.clone(),
        )
    }
}

impl Sliver for AnimatedCollectionSliver {
    fn build(&self, controller: &ScrollController) -> Widget {
        CustomScrollView::new(vec![Box::new(self.clone()) as Box<dyn Sliver>])
            .controller(controller.clone())
            .into()
    }

    fn create_render_sliver(
        &self,
        _controller: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(self.render())
    }
}

#[derive(Clone)]
struct AnimatedListScope(AnimatedListController);

#[derive(Clone)]
struct AnimatedGridScope(AnimatedGridController);

struct GridKeyRemap {
    find_index: FindGridChildIndex,
    rendered_keys: Vec<Key>,
    delegate_replaced: bool,
}

pub(crate) struct AnimatedCollectionRenderSliver {
    controller: AnimatedCollectionController,
    list_scope: Option<Rc<AnimatedListScope>>,
    grid_keys: Option<GridKeyRemap>,
    builder: AnimatedItemBuilder,
    removed_builder: Option<AnimatedRemovedItemBuilder>,
    layout: CollectionLayout,
    scale_list_extents: bool,
    entries: Vec<AnimatedItem>,
    index: MeasuredExtentIndex,
    measured_extents: FastHashMap<u64, f32>,
    positions_by_id: FastHashMap<u64, usize>,
    structure_revision: u64,
    estimated_extent: f32,
}

impl AnimatedCollectionRenderSliver {
    fn new(
        controller: AnimatedCollectionController,
        builder: AnimatedItemBuilder,
        removed_builder: Option<AnimatedRemovedItemBuilder>,
        layout: CollectionLayout,
        scale_list_extents: bool,
        find_grid_child_index: Option<FindGridChildIndex>,
    ) -> Self {
        let count = controller.physical_item_count();
        let list_scope = matches!(&layout, CollectionLayout::List)
            .then(|| Rc::new(AnimatedListScope(controller.clone())));
        Self {
            controller,
            list_scope,
            grid_keys: find_grid_child_index.map(|find_index| GridKeyRemap {
                find_index,
                rendered_keys: Vec::new(),
                delegate_replaced: false,
            }),
            builder,
            removed_builder,
            layout,
            scale_list_extents,
            entries: Vec::new(),
            index: MeasuredExtentIndex::new(count, DEFAULT_ITEM_EXTENT),
            measured_extents: FastHashMap::default(),
            positions_by_id: FastHashMap::default(),
            structure_revision: 0,
            estimated_extent: DEFAULT_ITEM_EXTENT,
        }
    }

    pub(crate) fn adopt_grid_keys(&mut self, retained: &Self) {
        if let (Some(fresh), Some(old)) = (&mut self.grid_keys, &retained.grid_keys) {
            fresh.rendered_keys.clone_from(&old.rendered_keys);
            fresh.delegate_replaced = true;
        }
    }

    fn sync_entries(&mut self) -> bool {
        let next_entries = self.controller.entries();
        let remap = self.grid_keys.as_mut().is_some_and(|keys| {
            std::mem::take(&mut keys.delegate_replaced)
                || self
                    .entries
                    .iter()
                    .map(|entry| (entry.id, entry.index, entry.is_outgoing()))
                    .ne(next_entries
                        .iter()
                        .map(|entry| (entry.id, entry.index, entry.is_outgoing())))
        });
        let next_ids = next_entries
            .iter()
            .map(|entry| entry.id)
            .collect::<HashSet<_>>();
        self.measured_extents.retain(|id, _| next_ids.contains(id));
        if self
            .entries
            .iter()
            .map(|entry| entry.id)
            .ne(next_entries.iter().map(|entry| entry.id))
        {
            self.index = MeasuredExtentIndex::new(next_entries.len(), self.estimated_extent);
            self.positions_by_id.clear();
            for (position, entry) in next_entries.iter().enumerate() {
                self.positions_by_id.insert(entry.id, position);
                if let Some(extent) = self.measured_extents.get(&entry.id).copied() {
                    let _ = self.index.set_measured_extent(position, extent);
                }
            }
            self.structure_revision = self
                .structure_revision
                .checked_add(1)
                .expect("structure revision exhausted");
        }
        self.entries = next_entries;
        remap
    }

    fn widget_for(&self, entry: AnimatedItem) -> Widget {
        let widget = if entry.is_outgoing() {
            self.controller
                .removed_builder_for(entry.id)
                .or_else(|| self.removed_builder.clone())
                .as_ref()
                .map_or_else(
                    || (self.builder)(entry.index, entry),
                    |builder| builder(entry),
                )
        } else {
            (self.builder)(entry.index, entry)
        };
        match &self.list_scope {
            Some(scope) => Widget::shared_environment_scope(scope.clone(), widget),
            None => widget,
        }
    }

    fn list_entry_extent(&self, position: usize) -> f32 {
        let entry = self.entries[position];
        let base_extent = self
            .measured_extents
            .get(&entry.id)
            .copied()
            .unwrap_or(self.estimated_extent)
            .max(0.0);
        if self.scale_list_extents && (entry.is_outgoing() || entry.is_incoming()) {
            base_extent * entry.value
        } else {
            base_extent
        }
    }

    fn list_offset_for(&self, position: usize) -> f32 {
        (0..position)
            .map(|index| self.list_entry_extent(index))
            .sum()
    }

    fn list_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let physical_count = self.entries.len();
        if physical_count == 0 {
            return SliverLayout {
                geometry: SliverGeometry::from_scroll_extent(constraints, 0.0),
                children: Vec::new(),
                absorbed_overlap: 0.0,
            };
        }
        // Flutter sliver constraints express one cache window with a
        // signed leading origin and a length that already includes paint.
        // Adding it as extra paint extent double-counts visible rows.
        let cache_start = (constraints.scroll_offset + constraints.cache_origin).max(0.);
        let range =
            self.index
                .flutter_child_range(cache_start, constraints.remaining_cache_extent, 0.);
        let mut positions = range.collect::<Vec<_>>();
        positions.extend(
            self.entries
                .iter()
                .enumerate()
                .filter_map(|(index, entry)| entry.is_incoming().then_some(index)),
        );
        positions.sort_unstable();
        positions.dedup();

        let children = positions
            .into_iter()
            .filter_map(|position| {
                let entry = *self.entries.get(position)?;
                let extent = self.list_entry_extent(position);
                let offset = self.list_offset_for(position);
                Some(SliverChildLayout {
                    id: SliverChildId(entry.id),
                    widget: self.widget_for(entry),
                    semantic_index: Some(entry.index),
                    offset: f64::from(offset),
                    cross_offset: 0.0,
                    // The 48 px estimate locates unmeasured children; a
                    // stable list row is free to choose its real main extent.
                    constraints: animated_list_row_constraints(
                        constraints.axis,
                        constraints.cross_axis_extent,
                        (self.scale_list_extents && (entry.is_incoming() || entry.is_outgoing()))
                            .then_some(extent),
                    ),
                    extent,
                    placement: crate::scrolling::SliverChildPlacement::Flow,
                })
            })
            .collect::<Vec<_>>();

        let scroll_extent = (0..self.entries.len())
            .map(|position| self.list_entry_extent(position))
            .sum::<f32>()
            .max(0.0);
        SliverLayout {
            geometry: SliverGeometry::from_scroll_extent(constraints, scroll_extent),
            children,
            absorbed_overlap: 0.0,
        }
    }

    fn grid_layout(
        &mut self,
        constraints: SliverConstraints,
        layout: SliverGridRegularTileLayout,
        remap: bool,
    ) -> SliverLayout {
        let count = self.entries.len();
        let scroll_extent = layout.compute_max_scroll_offset(count);
        let cache_start = (constraints.scroll_offset + constraints.cache_origin).max(0.);
        let cache_end = cache_start + constraints.remaining_cache_extent.max(0.);
        let first = layout
            .min_child_index_for_scroll_offset(cache_start)
            .min(count);
        let end = if cache_end.is_finite() {
            layout
                .max_child_index_for_scroll_offset(cache_end)
                .saturating_add(1)
                .min(count)
        } else {
            count
        };
        let mut positions: Vec<_> = (first..end).collect();
        if remap
            && let Some(keys) = &self.grid_keys
            && !keys.rendered_keys.is_empty()
        {
            // The callback returns a live data index, not the physical grid
            // slot. Active outgoing animations still occupy their old slots.
            let live_positions: Vec<_> = self
                .entries
                .iter()
                .enumerate()
                .filter_map(|(i, entry)| (!entry.is_outgoing()).then_some(i))
                .collect();
            positions.extend(keys.rendered_keys.iter().filter_map(|key| {
                (keys.find_index)(key).and_then(|index| live_positions.get(index).copied())
            }));
        }
        positions.extend(
            self.entries
                .iter()
                .enumerate()
                .filter_map(|(index, entry)| entry.is_incoming().then_some(index)),
        );
        positions.sort_unstable();
        positions.dedup();
        let children: Vec<_> = positions
            .into_iter()
            .filter_map(|position| {
                let entry = *self.entries.get(position)?;
                let geometry = layout.geometry_for_child_index(position);
                Some(SliverChildLayout {
                    id: SliverChildId(entry.id),
                    widget: self.widget_for(entry),
                    semantic_index: Some(entry.index),
                    offset: f64::from(geometry.scroll_offset),
                    cross_offset: geometry.cross_axis_offset,
                    constraints: geometry.box_constraints(constraints.axis),
                    extent: geometry.main_axis_extent,
                    placement: crate::scrolling::SliverChildPlacement::Flow,
                })
            })
            .collect();
        if let Some(keys) = &mut self.grid_keys {
            keys.rendered_keys.clear();
            keys.rendered_keys
                .extend(children.iter().filter_map(|child| {
                    let entry = &self.entries[self.positions_by_id[&child.id.0]];
                    if entry.is_outgoing() {
                        None
                    } else {
                        child.widget.key().cloned()
                    }
                }));
        }
        SliverLayout {
            geometry: SliverGeometry::from_scroll_extent(constraints, scroll_extent),
            children,
            absorbed_overlap: 0.0,
        }
    }
}

impl RenderSliver for AnimatedCollectionRenderSliver {
    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let remap = self.sync_entries();
        match &self.layout {
            CollectionLayout::List => self.list_layout(constraints),
            CollectionLayout::Grid(delegate) => {
                let tile_layout = delegate.get_layout(constraints);
                self.grid_layout(constraints, tile_layout, remap)
            }
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn child_count(&self) -> Option<usize> {
        Some(self.controller.item_count())
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        if !extent.is_finite() || extent < 0.0 {
            return false;
        }
        let Some(&position) = self.positions_by_id.get(&child.0) else {
            return false;
        };
        let entry = self.entries[position];
        let base_extent = if !self.scale_list_extents {
            extent
        } else if entry.value <= f32::EPSILON {
            self.measured_extents
                .get(&entry.id)
                .copied()
                .unwrap_or(self.estimated_extent)
                .max(extent)
        } else if entry.is_incoming() || entry.is_outgoing() {
            extent / entry.value.max(f32::EPSILON)
        } else {
            extent
        };
        if !base_extent.is_finite() || base_extent < 0.0 {
            return false;
        }
        self.estimated_extent = if self.measured_extents.is_empty() {
            base_extent.max(f32::EPSILON)
        } else {
            self.estimated_extent
        };
        let changed = self.measured_extents.insert(child.0, base_extent) != Some(base_extent);
        changed | self.index.set_measured_extent(position, base_extent)
    }

    fn revision(&self) -> u64 {
        self.controller
            .revision()
            .checked_add(self.structure_revision)
            .and_then(|revision| revision.checked_add(self.index.revision()))
            .expect("animated sliver composite revision exhausted")
    }

    fn tick(&mut self, now: Instant) -> bool {
        self.controller.tick(now)
    }

    fn is_animating(&self) -> bool {
        self.controller.is_animating()
    }
}

fn animated_list_row_constraints(axis: Axis, cross: f32, extent: Option<f32>) -> Constraints {
    let cross = cross.max(0.);
    let min = extent.unwrap_or_default().max(0.);
    let max = extent.unwrap_or(f32::INFINITY).max(0.);
    match axis {
        Axis::Vertical => Constraints::new(cross, cross, min, max),
        Axis::Horizontal => Constraints::new(min, max, cross, cross),
    }
}

#[derive(Clone)]
pub struct AnimatedList {
    collection: AnimatedCollectionSliver,
    separator_builder: Option<AnimatedItemBuilder>,
    removed_separator_builder: Option<AnimatedItemBuilder>,
    scroll_controller: Option<ScrollController>,
    padding: Option<EdgeInsetsGeometry>,
    scroll_direction: Axis,
    reverse: bool,
    physics: Option<ScrollPhysics>,
    cache_extent: Option<ScrollCacheExtent>,
    clip_behavior: Clip,
    shrink_wrap: bool,
}

impl AnimatedList {
    #[must_use]
    pub fn new<W, F>(item_count: usize, builder: F) -> Self
    where
        W: Into<Widget> + 'static,
        F: Fn(usize) -> W + 'static,
    {
        Self::with_animation_builder(item_count, move |index, _| builder(index))
            .animate_item_extent(true)
    }

    #[must_use]
    pub fn animated<W, F>(item_count: usize, builder: F) -> Self
    where
        W: Into<Widget> + 'static,
        F: Fn(usize, AnimatedItem) -> W + 'static,
    {
        Self::with_animation_builder(item_count, builder)
    }

    #[must_use]
    pub fn with_animation_builder<W, F>(item_count: usize, builder: F) -> Self
    where
        W: Into<Widget> + 'static,
        F: Fn(usize, AnimatedItem) -> W + 'static,
    {
        let controller = AnimatedCollectionController::new(item_count);
        let builder = Rc::new(move |index, item| builder(index, item).into());
        Self {
            collection: AnimatedCollectionSliver::list(controller, builder, None),
            separator_builder: None,
            removed_separator_builder: None,
            scroll_controller: None,
            padding: None,
            scroll_direction: WidgetDefaults::DEFAULT.scroll_direction,
            reverse: false,
            physics: None,
            cache_extent: None,
            clip_behavior: WidgetDefaults::DEFAULT.scroll_clip_behavior,
            shrink_wrap: false,
        }
    }

    /// An animated list with an independently animated separator between
    /// each pair of logical items. Controller edits count items, not separators.
    #[must_use]
    pub fn separated<W, S, R>(
        item_count: usize,
        item_builder: impl Fn(usize, AnimatedItem) -> W + 'static,
        separator_builder: impl Fn(usize, AnimatedItem) -> S + 'static,
        removed_separator_builder: impl Fn(usize, AnimatedItem) -> R + 'static,
    ) -> Self
    where
        W: Into<Widget> + 'static,
        S: Into<Widget> + 'static,
        R: Into<Widget> + 'static,
    {
        let separator: AnimatedItemBuilder =
            Rc::new(move |index, item| separator_builder(index, item).into());
        let mut list = Self::with_animation_builder(item_count, item_builder);
        list.separator_builder = Some(separator);
        // Compose the item callback with the separator after the latter is
        // recorded so a subsequent animation_builder() override also works.
        let item = list.collection.builder.clone();
        list = list.animation_builder(move |index, value| item(index, value));
        let removed: AnimatedItemBuilder =
            Rc::new(move |index, item| removed_separator_builder(index, item).into());
        list.collection
            .controller
            .configure_separators(removed.clone());
        list.removed_separator_builder = Some(removed);
        list
    }

    #[must_use]
    pub fn controller(mut self, controller: AnimatedListController) -> Self {
        if let Some(builder) = self.removed_separator_builder.clone() {
            controller.configure_separators(builder);
        } else {
            assert!(
                controller
                    .state
                    .borrow()
                    .removed_separator_builder
                    .is_none(),
                "a separated list controller cannot drive an unseparated list",
            );
        }
        self.collection.controller = controller;
        self
    }

    /// Reads the nearest enclosing animated list's mutation controller.
    /// The lookup does not subscribe or require a global key.
    #[must_use]
    pub fn maybe_of(context: &crate::BuildContext<'_>) -> Option<AnimatedListController> {
        context.find::<AnimatedListScope>().map(|scope| scope.0)
    }

    /// Reads the nearest enclosing animated list's mutation controller.
    ///
    /// # Panics
    /// Panics without an enclosing list. Call this from a descendant
    /// builder rather than the context used to create the list itself.
    #[track_caller]
    #[must_use]
    pub fn of(context: &crate::BuildContext<'_>) -> AnimatedListController {
        Self::maybe_of(context).unwrap_or_else(|| {
            panic!("AnimatedList::of was called with a context that has no AnimatedList ancestor. Use a Builder below the AnimatedList, not the context that created it.")
        })
    }

    /// Attaches the scroll position, separately from the item animation controller.
    #[must_use]
    pub fn scroll_controller(mut self, controller: ScrollController) -> Self {
        self.scroll_controller = Some(controller);
        self
    }

    /// Overrides automatic main-axis MediaQuery padding, including with zero.
    #[must_use]
    pub fn padding(mut self, padding: impl Into<EdgeInsetsGeometry>) -> Self {
        self.padding = Some(padding.into());
        self
    }

    /// Optionally scales incoming and outgoing row lengths automatically.
    /// This is enabled by the animation-blind `new` convenience; explicit
    /// animation builders determine the row length from their own widget
    /// by default, as in Flutter.
    #[must_use]
    pub fn animate_item_extent(mut self, enabled: bool) -> Self {
        self.collection.scale_list_extents = enabled;
        self
    }

    #[must_use]
    pub fn animation_builder<W, F>(mut self, builder: F) -> Self
    where
        W: Into<Widget> + 'static,
        F: Fn(usize, AnimatedItem) -> W + 'static,
    {
        self.collection.builder = if let Some(separator) = self.separator_builder.clone() {
            Rc::new(move |slot, item| {
                let index = slot / 2;
                let item = AnimatedItem { index, ..item };
                if slot % 2 == 0 {
                    builder(index, item).into()
                } else {
                    separator(index, item)
                }
            })
        } else {
            Rc::new(move |index, item| builder(index, item).into())
        };
        self
    }

    #[must_use]
    pub fn removed_item_builder<W, F>(mut self, builder: F) -> Self
    where
        W: Into<Widget> + 'static,
        F: Fn(AnimatedItem) -> W + 'static,
    {
        let separated = self.separator_builder.is_some();
        self.collection.removed_builder = Some(Rc::new(move |mut item| {
            if separated {
                item.index /= 2;
            }
            builder(item).into()
        }));
        self
    }

    #[must_use]
    pub fn scroll_direction(mut self, direction: Axis) -> Self {
        self.scroll_direction = direction;
        self
    }

    #[must_use]
    pub fn reverse(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }

    #[must_use]
    pub fn physics(mut self, physics: ScrollPhysics) -> Self {
        self.physics = Some(physics);
        self
    }

    #[must_use]
    pub fn cache_extent(self, extent: f32) -> Self {
        self.scroll_cache_extent(ScrollCacheExtent::pixels(extent.max(0.0)))
    }

    /// Overrides how much offscreen content the viewport materializes.
    /// The default is inherited from the viewport. Extent may be pixels
    /// or a multiple of the viewport.
    #[must_use]
    pub fn scroll_cache_extent(mut self, extent: ScrollCacheExtent) -> Self {
        self.cache_extent = Some(extent);
        self
    }

    /// Sets the viewport clip. Children may paint outside it with `Clip::None`.
    #[must_use]
    pub fn clip_behavior(mut self, behavior: Clip) -> Self {
        self.clip_behavior = behavior;
        self
    }

    /// Sizes the viewport from the children along the scroll axis.
    #[must_use]
    pub fn shrink_wrap(mut self, shrink_wrap: bool) -> Self {
        self.shrink_wrap = shrink_wrap;
        self
    }

    #[must_use]
    pub fn animation_controller(&self) -> AnimatedListController {
        self.collection.controller.clone()
    }

    fn viewport(&self, controller: Option<&ScrollController>) -> Widget {
        let sliver: Box<dyn Sliver> = match self.padding {
            Some(padding) => Box::new(SliverPadding::new(padding, self.clone())),
            None => Box::new(SliverSafeArea::media_main_axis(
                self.clone(),
                self.scroll_direction,
            )),
        };
        let mut viewport = CustomScrollView::new([sliver])
            .scroll_direction(self.scroll_direction)
            .reverse(self.reverse)
            .clip_behavior(self.clip_behavior)
            .shrink_wrap(self.shrink_wrap);
        if let Some(controller) = self.scroll_controller.as_ref().or(controller) {
            viewport = viewport.controller(controller.clone());
        }
        if let Some(cache_extent) = self.cache_extent {
            viewport = viewport.scroll_cache_extent(cache_extent);
        }
        if let Some(physics) = self.physics {
            viewport = viewport.physics(physics);
        }
        viewport.into()
    }
}

impl Sliver for AnimatedList {
    fn build(&self, controller: &ScrollController) -> Widget {
        self.viewport(Some(controller))
    }

    fn create_render_sliver(
        &self,
        _controller: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(self.collection.render())
    }
}

impl From<AnimatedList> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(list: AnimatedList) -> Self {
        list.viewport(None)
    }
}

#[derive(Clone)]
pub struct AnimatedGrid {
    collection: AnimatedCollectionSliver,
    delegate: SliverGridDelegate,
    scroll_direction: Axis,
    reverse: bool,
    physics: Option<ScrollPhysics>,
    cache_extent: Option<ScrollCacheExtent>,
    scroll_controller: Option<ScrollController>,
    primary: Option<bool>,
    padding: Option<EdgeInsetsGeometry>,
    clip_behavior: Clip,
}

impl AnimatedGrid {
    #[must_use]
    pub fn new<W, F>(item_count: usize, delegate: SliverGridDelegate, builder: F) -> Self
    where
        W: Into<Widget> + 'static,
        F: Fn(usize) -> W + 'static,
    {
        Self::with_animation_builder(item_count, delegate, move |index, _| builder(index))
    }

    #[must_use]
    pub fn animated<W, F>(item_count: usize, delegate: SliverGridDelegate, builder: F) -> Self
    where
        W: Into<Widget> + 'static,
        F: Fn(usize, AnimatedItem) -> W + 'static,
    {
        Self::with_animation_builder(item_count, delegate, builder)
    }

    #[must_use]
    pub fn with_animation_builder<W, F>(
        item_count: usize,
        delegate: SliverGridDelegate,
        builder: F,
    ) -> Self
    where
        W: Into<Widget> + 'static,
        F: Fn(usize, AnimatedItem) -> W + 'static,
    {
        let controller = AnimatedCollectionController::new(item_count);
        let builder = Rc::new(move |index, item| builder(index, item).into());
        Self {
            collection: AnimatedCollectionSliver::grid(controller, delegate.clone(), builder, None),
            delegate,
            scroll_direction: WidgetDefaults::DEFAULT.scroll_direction,
            reverse: false,
            physics: None,
            cache_extent: None,
            scroll_controller: None,
            primary: None,
            padding: None,
            clip_behavior: WidgetDefaults::DEFAULT.scroll_clip_behavior,
        }
    }

    #[must_use]
    pub fn controller(mut self, controller: AnimatedGridController) -> Self {
        self.collection.controller = controller;
        self
    }

    #[must_use]
    pub fn animation_builder<W, F>(mut self, builder: F) -> Self
    where
        W: Into<Widget> + 'static,
        F: Fn(usize, AnimatedItem) -> W + 'static,
    {
        self.collection.builder = Rc::new(move |index, item| builder(index, item).into());
        self
    }

    #[must_use]
    pub fn removed_item_builder<W, F>(mut self, builder: F) -> Self
    where
        W: Into<Widget> + 'static,
        F: Fn(AnimatedItem) -> W + 'static,
    {
        self.collection.removed_builder = Some(Rc::new(move |item| builder(item).into()));
        self
    }

    #[must_use]
    pub fn delegate(&self) -> &SliverGridDelegate {
        &self.delegate
    }

    #[must_use]
    pub fn scroll_direction(mut self, direction: Axis) -> Self {
        self.scroll_direction = direction;
        self
    }

    #[must_use]
    pub fn reverse(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }

    #[must_use]
    pub fn physics(mut self, physics: ScrollPhysics) -> Self {
        self.physics = Some(physics);
        self
    }

    #[must_use]
    pub fn cache_extent(self, extent: f32) -> Self {
        self.scroll_cache_extent(ScrollCacheExtent::pixels(extent.max(0.0)))
    }

    /// Overrides the inherited viewport cache with a pixel or viewport extent.
    #[must_use]
    pub fn scroll_cache_extent(mut self, extent: ScrollCacheExtent) -> Self {
        self.cache_extent = Some(extent);
        self
    }

    /// Controls clipping at the viewport boundary.
    #[must_use]
    pub fn clip_behavior(mut self, behavior: Clip) -> Self {
        self.clip_behavior = behavior;
        self
    }

    /// Attaches an external scroll controller, independently of item mutations.
    #[must_use]
    pub fn scroll_controller(mut self, controller: ScrollController) -> Self {
        self.scroll_controller = Some(controller);
        self
    }

    /// Overrides whether the viewport inherits the primary scroll controller.
    #[must_use]
    pub fn primary(mut self, primary: bool) -> Self {
        self.primary = Some(primary);
        self
    }

    /// Inset the sliver explicitly instead of consuming ambient main-axis padding.
    #[must_use]
    pub fn padding(mut self, padding: impl Into<EdgeInsetsGeometry>) -> Self {
        self.padding = Some(padding.into());
        self
    }

    #[must_use]
    pub fn animation_controller(&self) -> AnimatedGridController {
        self.collection.controller.clone()
    }

    /// Reads the nearest enclosing animated grid's mutation controller
    /// without subscribing to changes.
    #[must_use]
    pub fn maybe_of(context: &crate::BuildContext<'_>) -> Option<AnimatedGridController> {
        context.find::<AnimatedGridScope>().map(|scope| scope.0)
    }

    /// Reads the nearest enclosing animated grid's mutation controller.
    ///
    /// # Panics
    /// Panics without an enclosing grid. Use a descendant builder rather than
    /// the context that created the grid.
    #[track_caller]
    #[must_use]
    pub fn of(context: &crate::BuildContext<'_>) -> AnimatedGridController {
        Self::maybe_of(context).unwrap_or_else(|| {
            panic!("AnimatedGrid::of was called with a context that has no AnimatedGrid ancestor. Use a Builder below the AnimatedGrid, not the context that created it.")
        })
    }

    fn viewport(&self, controller: Option<&ScrollController>) -> Widget {
        let sliver: Box<dyn Sliver> = match self.padding {
            Some(padding) => Box::new(SliverPadding::new(padding, self.clone())),
            None => Box::new(SliverSafeArea::media_main_axis(
                self.clone(),
                self.scroll_direction,
            )),
        };
        let mut viewport = CustomScrollView::new([sliver])
            .scroll_direction(self.scroll_direction)
            .reverse(self.reverse)
            .clip_behavior(self.clip_behavior);
        if let Some(controller) = self.scroll_controller.as_ref().or(controller) {
            viewport = viewport.controller(controller.clone());
        }
        if let Some(primary) = self.primary {
            viewport = viewport.primary(primary);
        }
        if let Some(cache_extent) = self.cache_extent {
            viewport = viewport.scroll_cache_extent(cache_extent);
        }
        if let Some(physics) = self.physics {
            viewport = viewport.physics(physics);
        }
        Widget::environment_scope(
            AnimatedGridScope(self.collection.controller.clone()),
            viewport.into(),
        )
    }
}

impl Sliver for AnimatedGrid {
    fn build(&self, controller: &ScrollController) -> Widget {
        self.viewport(Some(controller))
    }

    fn create_render_sliver(
        &self,
        _controller: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(self.collection.render())
    }
}

impl From<AnimatedGrid> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(grid: AnimatedGrid) -> Self {
        grid.viewport(None)
    }
}

/// A sliver-only animated grid descriptor, analogous to Flutter's
/// `SliverAnimatedGrid`.
#[derive(Clone)]
pub struct SliverAnimatedGrid {
    collection: AnimatedCollectionSliver,
    delegate: SliverGridDelegate,
}

impl SliverAnimatedGrid {
    #[must_use]
    pub fn new<W, F>(item_count: usize, delegate: SliverGridDelegate, builder: F) -> Self
    where
        W: Into<Widget> + 'static,
        F: Fn(usize) -> W + 'static,
    {
        Self::with_animation_builder(item_count, delegate, move |index, _| builder(index))
    }

    #[must_use]
    pub fn animated<W, F>(item_count: usize, delegate: SliverGridDelegate, builder: F) -> Self
    where
        W: Into<Widget> + 'static,
        F: Fn(usize, AnimatedItem) -> W + 'static,
    {
        Self::with_animation_builder(item_count, delegate, builder)
    }

    #[must_use]
    pub fn with_animation_builder<W, F>(
        item_count: usize,
        delegate: SliverGridDelegate,
        builder: F,
    ) -> Self
    where
        W: Into<Widget> + 'static,
        F: Fn(usize, AnimatedItem) -> W + 'static,
    {
        let controller = AnimatedCollectionController::new(item_count);
        let builder = Rc::new(move |index, item| builder(index, item).into());
        Self {
            collection: AnimatedCollectionSliver::grid(controller, delegate.clone(), builder, None),
            delegate,
        }
    }

    #[must_use]
    pub fn controller(mut self, controller: SliverAnimatedGridController) -> Self {
        self.collection.controller = controller;
        self
    }

    #[must_use]
    pub fn animation_builder<W, F>(mut self, builder: F) -> Self
    where
        W: Into<Widget> + 'static,
        F: Fn(usize, AnimatedItem) -> W + 'static,
    {
        self.collection.builder = Rc::new(move |index, item| builder(index, item).into());
        self
    }

    #[must_use]
    pub fn removed_item_builder<W, F>(mut self, builder: F) -> Self
    where
        W: Into<Widget> + 'static,
        F: Fn(AnimatedItem) -> W + 'static,
    {
        self.collection.removed_builder = Some(Rc::new(move |item| builder(item).into()));
        self
    }

    #[must_use]
    pub fn delegate(&self) -> &SliverGridDelegate {
        &self.delegate
    }

    /// Maps a retained tile key to its current live-item index.
    /// The mapping excludes tiles retained solely for removal animation.
    #[must_use]
    pub fn find_child_index_callback(
        mut self,
        callback: impl Fn(&Key) -> Option<usize> + 'static,
    ) -> Self {
        self.collection.find_grid_child_index = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn animation_controller(&self) -> SliverAnimatedGridController {
        self.collection.controller.clone()
    }
}

impl Sliver for SliverAnimatedGrid {
    fn build(&self, controller: &ScrollController) -> Widget {
        CustomScrollView::new(vec![Box::new(self.clone()) as Box<dyn Sliver>])
            .controller(controller.clone())
            .into()
    }

    fn create_render_sliver(
        &self,
        _controller: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(self.collection.render())
    }
}
