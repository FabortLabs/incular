use super::*;
use super::{
    layout::{LayoutExtentPrefix, PrototypeExtent},
    reorderable,
};
use crate::advanced_slivers::{
    AnimatedItem, AnimatedItemBuilder, AnimatedItemPhase, AnimatedRemovedItemBuilder,
};
use incular_animation::DoubleAnimation;
use incular_config::TextDirection;
use incular_core::Offset;
use incular_scroll::{ActivityOrigin, FixedExtentSliverMetrics, OwnedActivity};
use incular_semantics::CustomSemanticsAction;

/// Retained state for a reorderable sliver. The order stores logical item
/// identities rather than visible slots, so moving an item preserves its
/// element state and measured extent.
#[derive(Clone)]
pub struct SliverReorderController {
    state: Rc<RefCell<SliverReorderState>>,
}

struct SliverReorderState {
    order: Vec<usize>,
    next_item: usize,
    revision: u64,
    // Each attached sliver can apply the last drop directly if it saw
    // the preceding revision. A resize invalidates the move.
    last_move: Option<(usize, usize)>,
}

/// Flutter's reorder animations (widgets/reorderable_list.dart): the proxy's
/// lift and drop (`_DragInfo.startDrag`) and each item's gap move
/// (`_ReorderableItemState.updateForGap`) run 250 ms.
const REORDER_ANIMATION: Duration = Duration::from_millis(250);
pub(super) const DEFAULT_REORDER_AUTO_SCROLL_VELOCITY: f32 = 50.;
const MAX_REORDER_OVERDRAG: f32 = 20.;

struct ReorderAutoScroll {
    activity: OwnedActivity,
    from: f32,
    to: f32,
    started: Instant,
}

/// The callbacks a drag start and release report.
#[derive(Clone, Default)]
struct ReorderCallbacks {
    on_reorder_start: Option<Rc<dyn Fn(usize)>>,
    on_reorder_end: Option<Rc<dyn Fn(usize)>>,
}

/// An item's gap translation along the content axis, Flutter
/// `_ReorderableItemState` `_startOffset`, `_targetOffset` and
/// `_offsetAnimation`.
struct GapOffset {
    start: f32,
    target: f32,
    animation: Option<AnimationController>,
}

impl GapOffset {
    /// `_ReorderableItemState.offset`.
    fn current(&self) -> f32 {
        match &self.animation {
            Some(animation) => {
                let t = Curve::EaseInOut.apply(animation.value());
                self.start + (self.target - self.start) * t
            }
            None => self.target,
        }
    }
}

/// The dragged item, Flutter `_DragInfo` plus the list's `_dragIndex`,
/// `_insertIndex` and `_finalDropPosition`, in content coordinates.
struct ActiveReorder {
    item: usize,
    index: usize,
    insert_index: usize,
    /// The item's slot offset when the drag started.
    origin: f32,
    extent: f32,
    /// `_proxyAnimation`: forward from the start, reversed at the release.
    proxy: AnimationController,
    /// Where the proxy lands, set at the release.
    drop: Option<f32>,
}

struct ReorderDragBoundary {
    boundary: crate::RectDragBoundary,
    view_to_viewport: incular_core::Transform,
    scroll: ScrollController,
    axis: Axis,
    reverse: bool,
}

fn along_axis(axis: Axis, offset: Offset) -> f32 {
    match axis {
        Axis::Vertical => offset.y,
        Axis::Horizontal => offset.x,
    }
}

impl ReorderDragBoundary {
    fn find(
        context: &crate::BuildContext<'_>,
        scroll: ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Option<Self> {
        let boundary = crate::DragBoundary::for_rect_maybe_of(context, true)?;
        let viewport = context.find_ancestor_render_object(|kind| {
            matches!(kind, crate::tree::RenderKind::SliverViewport { .. })
        })?;
        let view_to_viewport = context.render_world_transform(viewport)?.inverse()?;
        Some(Self {
            boundary,
            view_to_viewport,
            scroll,
            axis,
            reverse,
        })
    }

    fn clamp_travel(&self, travel: f32, origin: f32, extent: f32, sliver_origin: f32) -> f32 {
        let Some(bounds) = self.boundary.boundary() else {
            return travel;
        };
        let corners = [
            bounds.origin,
            bounds.origin + Offset::new(bounds.size.width, 0.),
            bounds.origin + Offset::new(0., bounds.size.height),
            bounds.origin + Offset::new(bounds.size.width, bounds.size.height),
        ];
        let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
        for corner in corners {
            let position = along_axis(self.axis, self.view_to_viewport.transform_point(corner));
            low = low.min(position);
            high = high.max(position);
        }
        if self.reverse {
            let viewport = self.scroll.viewport_extent();
            (low, high) = (viewport - high, viewport - low);
        }
        if !low.is_finite() || !high.is_finite() || high - low < extent {
            return travel;
        }
        let scroll_from_sliver = self.scroll.offset() - sliver_origin;
        let view_origin = origin + travel - scroll_from_sliver;
        view_origin.clamp(low, high - extent) + scroll_from_sliver - origin
    }
}

/// The in-flight reorder: how far its proxy travelled along the list's
/// content axis, plus the offsets (one past the end) of the items the last
/// layout built, starting at `first`. Flutter's index rule considers only
/// built items.
#[derive(Default)]
struct ReorderDrag {
    travel: f32,
    raw_travel: f32,
    sliver_origin: f32,
    boundary: Option<ReorderDragBoundary>,
    first: usize,
    offsets: Vec<f32>,
    active: Option<ActiveReorder>,
    /// Gap translations by position.
    gaps: HashMap<usize, GapOffset>,
    /// Set by a drag update or release: the next frame lays out again.
    dirty: bool,
}

impl ReorderDrag {
    /// The gap target of the built item at `index`; the dragged item has
    /// none.
    fn target(&self, index: usize) -> f32 {
        self.gaps.get(&index).map_or(0., |gap| gap.target)
    }

    /// The start and end of the built item at `index` with its gap target
    /// applied (`_ReorderableItemState.targetGeometry`).
    fn geometry(&self, index: usize) -> Option<(f32, f32)> {
        let slot = index.checked_sub(self.first)?;
        let (&start, &end) = (self.offsets.get(slot)?, self.offsets.get(slot + 1)?);
        let target = self.target(index);
        Some((start + target, end + target))
    }

    /// The content offset of the item at `position` with its gap animation.
    fn gap_offset(&self, position: usize) -> f32 {
        self.gaps.get(&position).map_or(0., GapOffset::current)
    }

    /// The proxy's leading edge (`_DragItemProxy` `effectivePosition`).
    fn proxy_offset(&self) -> Option<f32> {
        let active = self.active.as_ref()?;
        let position = active.origin + self.travel;
        Some(match active.drop {
            Some(drop) => {
                let t = Curve::EaseOut.apply(active.proxy.value());
                drop + (position - drop) * t
            }
            None => position,
        })
    }

    /// Flutter `_dragStart`: the item at `index` lifts into the proxy and
    /// every gap resets.
    fn start(&mut self, item: usize, index: usize) {
        let (origin, extent) = index
            .checked_sub(self.first)
            .and_then(|slot| Some((*self.offsets.get(slot)?, *self.offsets.get(slot + 1)?)))
            .map_or((0., 0.), |(start, end)| (start, end - start));
        let proxy = AnimationController::new(REORDER_ANIMATION);
        proxy.forward_on_next_tick();
        self.travel = 0.;
        self.raw_travel = 0.;
        self.gaps.clear();
        self.active = Some(ActiveReorder {
            item,
            index,
            insert_index: index,
            origin,
            extent,
            proxy,
            drop: None,
        });
        self.dirty = true;
    }

    /// Flutter `_dragUpdate` and `_dragUpdateItems`: the insertion index,
    /// counted with the dragged item still present, for the proxy's current
    /// geometry, then the gap moves toward it. An item claims the slot when
    /// the proxy's start lies in its leading half, or the proxy's end in its
    /// trailing half; otherwise the index follows the items the proxy passed
    /// entirely. Geometry is in content coordinates, which also covers a
    /// reversed list.
    fn update(&mut self, delta: f32) {
        let Some(active) = self.active.as_ref() else {
            return;
        };
        self.raw_travel += delta;
        self.travel = self.boundary.as_ref().map_or(self.raw_travel, |boundary| {
            boundary.clamp_travel(
                self.raw_travel,
                active.origin,
                active.extent,
                self.sliver_origin,
            )
        });
        self.dirty = true;
        if active.drop.is_some() {
            return;
        }
        let (drag_index, gap_extent) = (active.index, active.extent);
        let proxy_start = active.origin + self.travel;
        let proxy_end = proxy_start + gap_extent;
        let mut new_index = active.insert_index;
        let count = self.offsets.len().saturating_sub(1);
        for index in self.first..self.first + count {
            let Some((start, end)) = self.geometry(index) else {
                continue;
            };
            let middle = start + (end - start) / 2.;
            if index == drag_index {
                // The dragged item's own slot is taken back only by the
                // proxy's end in its trailing half.
                if middle <= proxy_end && proxy_end <= end {
                    new_index = drag_index;
                }
            } else if start <= proxy_start && proxy_start <= middle {
                new_index = index;
                break;
            } else if middle <= proxy_end && proxy_end <= end {
                new_index = index + 1;
                break;
            } else if end < proxy_start && new_index < index + 1 {
                new_index = index + 1;
            } else if proxy_end < start && new_index > index {
                new_index = index;
            }
        }
        if new_index == active.insert_index {
            return;
        }
        if let Some(active) = self.active.as_mut() {
            active.insert_index = new_index;
        }
        for index in self.first..self.first + count {
            if index != drag_index {
                self.update_for_gap(index, drag_index, new_index, gap_extent);
            }
        }
    }

    /// Flutter `_ReorderableItemState.updateForGap` with `animate: true`.
    fn update_for_gap(&mut self, index: usize, drag_index: usize, gap_index: usize, extent: f32) {
        let target = if gap_index < drag_index && index < drag_index && index >= gap_index {
            extent
        } else if gap_index > drag_index && index > drag_index && index < gap_index {
            -extent
        } else {
            0.
        };
        let gap = self.gaps.entry(index).or_insert(GapOffset {
            start: 0.,
            target: 0.,
            animation: None,
        });
        if gap.target == target {
            return;
        }
        let previous = gap.target;
        gap.target = target;
        match &gap.animation {
            None => {
                let animation = AnimationController::new(REORDER_ANIMATION);
                animation.forward_on_next_tick();
                gap.animation = Some(animation);
            }
            Some(animation) => {
                // Interrupted: continue from where the item is now.
                let t = Curve::EaseInOut.apply(animation.value());
                gap.start += (previous - gap.start) * t;
                animation.set_value(0.);
                animation.forward_on_next_tick();
            }
        }
    }

    /// Flutter `_dragEnd`: where the proxy lands, then its reverse run.
    /// Returns the insertion index for `onReorderEnd`.
    fn release(&mut self) -> Option<usize> {
        let active = self.active.as_ref()?;
        if active.drop.is_some() {
            return None;
        }
        let (index, insert) = (active.index, active.insert_index);
        let slot = |tree: &Self, at: usize| tree.geometry(at);
        let drop = if insert == index + 1 || insert == index {
            // Back to its own slot, from either side.
            active.origin
        } else if insert == 0 {
            slot(self, 0).map_or(active.origin, |(start, _)| start - active.extent)
        } else {
            slot(self, insert - 1).map_or(active.origin, |(_, end)| end)
        };
        let active = self.active.as_mut()?;
        active.drop = Some(drop);
        active.proxy.reverse_on_next_tick();
        self.dirty = true;
        Some(insert)
    }

    /// Flutter `_dragReset`.
    fn reset(&mut self) {
        self.active = None;
        self.gaps.clear();
        self.travel = 0.;
        self.raw_travel = 0.;
        self.boundary = None;
        self.dirty = true;
    }

    /// Advances the proxy and gap animations. Returns whether anything moved
    /// and, once the dropped proxy has landed (`_dropCompleted`), the
    /// reorder's `(from, to)` with `to` counted before removal.
    fn tick(&mut self, now: Instant) -> (bool, Option<(usize, usize)>) {
        let mut changed = std::mem::take(&mut self.dirty);
        for gap in self.gaps.values_mut() {
            if let Some(animation) = &gap.animation {
                changed |= animation.tick(now);
                if animation.status() == incular_animation::AnimationStatus::Completed {
                    gap.start = gap.target;
                    gap.animation = None;
                }
            }
        }
        let Some(active) = self.active.as_ref() else {
            return (changed, None);
        };
        changed |= active.proxy.tick(now);
        if active.drop.is_some()
            && !active.proxy.is_active()
            && active.proxy.status() == incular_animation::AnimationStatus::Dismissed
        {
            let completed = (active.index, active.insert_index);
            self.reset();
            return (true, Some(completed));
        }
        (changed, None)
    }

    fn is_animating(&self) -> bool {
        self.dirty
            || self.gaps.values().any(|gap| {
                gap.animation
                    .as_ref()
                    .is_some_and(AnimationController::is_active)
            })
            || self
                .active
                .as_ref()
                .is_some_and(|active| active.drop.is_some() || active.proxy.is_active())
    }
}

/// Follows the dragged proxy along the content axis (Flutter's proxy tracks
/// the pointer); a reversed list's content runs against the screen.
fn track_reorder_drag(
    draggable: Draggable<usize>,
    drag: &Rc<RefCell<ReorderDrag>>,
    axis: Axis,
    reverse: bool,
    scroll: &ScrollController,
) -> Draggable<usize> {
    let anchor = drag.clone();
    let scroll = scroll.clone();
    let update = drag.clone();
    draggable
        .drag_anchor_with(move |context, _, local| {
            anchor.borrow_mut().boundary =
                ReorderDragBoundary::find(context, scroll.clone(), axis, reverse);
            local
        })
        .on_drag_update(move |delta| {
            let mut drag = update.borrow_mut();
            let delta = drag.boundary.as_ref().map_or(delta, |boundary| {
                boundary.view_to_viewport.transform_vector(delta)
            });
            let along = along_axis(axis, delta);
            drag.update(if reverse { -along } else { along });
        })
}

/// Starts the reorder of `item` and reports `onReorderStart(index)`.
fn begin_reorder(
    drag: &Rc<RefCell<ReorderDrag>>,
    controller: &SliverReorderController,
    item: usize,
    callbacks: &ReorderCallbacks,
    reported: usize,
) {
    let index = controller.position_of(item).unwrap_or(reported);
    drag.borrow_mut().start(item, index);
    if let Some(callback) = &callbacks.on_reorder_start {
        callback(index);
    }
}

/// Releases the reorder and reports `onReorderEnd(insertIndex)`.
fn end_reorder(drag: &Rc<RefCell<ReorderDrag>>, item: usize, callbacks: &ReorderCallbacks) {
    let insert = {
        let mut drag = drag.borrow_mut();
        if drag
            .active
            .as_ref()
            .is_none_or(|active| active.item != item)
        {
            return;
        }
        drag.release()
    };
    if let (Some(callback), Some(insert)) = (&callbacks.on_reorder_end, insert) {
        callback(insert);
    }
}

/// Flutter `_dragCancel`: the list returns to its pre-drag state.
fn cancel_reorder(drag: &Rc<RefCell<ReorderDrag>>, item: usize) {
    let mut drag = drag.borrow_mut();
    if drag
        .active
        .as_ref()
        .is_some_and(|active| active.item == item && active.drop.is_none())
    {
        drag.reset();
    }
}

fn move_row(order: &mut [usize], from: usize, to: usize) {
    if from < to {
        order[from..=to].rotate_left(1);
    } else {
        order[to..=from].rotate_right(1);
    }
}

impl SliverReorderController {
    #[must_use]
    pub fn new(item_count: usize) -> Self {
        Self {
            state: Rc::new(RefCell::new(SliverReorderState {
                order: (0..item_count).collect(),
                next_item: item_count,
                last_move: None,
                revision: 0,
            })),
        }
    }

    #[must_use]
    pub fn item_count(&self) -> usize {
        self.state.borrow().order.len()
    }

    /// Returns the logical item IDs in their current visual order.
    #[must_use]
    pub fn order(&self) -> Vec<usize> {
        self.state.borrow().order.clone()
    }

    #[must_use]
    pub fn item_at(&self, position: usize) -> Option<usize> {
        self.state.borrow().order.get(position).copied()
    }

    #[must_use]
    pub fn position_of(&self, item: usize) -> Option<usize> {
        self.state
            .borrow()
            .order
            .iter()
            .position(|candidate| *candidate == item)
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.state.borrow().revision
    }

    /// Moves `from` to `to`, where `to` is the final position after removal.
    /// This is the same operation used by the retained sliver drop target.
    pub fn move_item(&self, from: usize, to: usize) -> bool {
        let mut state = self.state.borrow_mut();
        if from >= state.order.len() || to >= state.order.len() || from == to {
            return false;
        }
        move_row(&mut state.order, from, to);
        state.last_move = Some((from, to));
        state.revision = state.revision.checked_add(1).expect("revision exhausted");
        true
    }

    /// Applies Flutter's `onReorder(oldIndex, newIndex)` convention. Flutter
    /// reports `newIndex` before the old item is removed, so destinations after
    /// the source are shifted back by one.
    pub fn reorder(&self, old_index: usize, new_index: usize) -> bool {
        let len = self.item_count();
        if old_index >= len || new_index > len {
            return false;
        }
        let destination = if old_index < new_index {
            new_index.saturating_sub(1)
        } else {
            new_index
        };
        self.move_item(old_index, destination.min(len.saturating_sub(1)))
    }

    /// Changes the number of logical items. Newly appended items receive
    /// fresh identities; existing identities and their retained state remain.
    pub fn set_item_count(&self, item_count: usize) {
        let mut state = self.state.borrow_mut();
        if item_count == state.order.len() {
            return;
        }
        if item_count < state.order.len() {
            state.order.truncate(item_count);
        } else {
            while state.order.len() < item_count {
                let item = state.next_item;
                state.next_item = state
                    .next_item
                    .checked_add(1)
                    .expect("sliver item identity space exhausted");
                state.order.push(item);
            }
        }
        state.last_move = None;
        state.revision = state.revision.checked_add(1).expect("revision exhausted");
    }
}

/// Applies a visual decorator to the floating item, with its visual index
/// and the animation shared by its lift and drop.
pub type ReorderItemProxyDecorator = dyn Fn(Widget, usize, DoubleAnimation) -> Widget;

enum ReorderExtentIndex {
    Measured {
        index: MeasuredExtentIndex,
        tight: bool,
    },
    Fixed(f32),
    Live(LayoutExtentPrefix),
    Prototype(PrototypeExtent),
}

#[derive(Clone)]
struct ReorderRowIdentity {
    builder_key: WidgetKey,
    wrapper_key: incular_core::UniqueKey,
}

pub(super) struct ReorderableRenderSliver {
    index: ReorderExtentIndex,
    builder: Rc<dyn Fn(usize) -> Widget>,
    controller: SliverReorderController,
    scroll: ScrollController,
    auto_scroll_velocity: f32,
    drag_context: DragDropContext<usize>,
    proxy_decorator: Option<Rc<ReorderItemProxyDecorator>>,
    on_reorder: Option<Rc<dyn Fn(usize, usize)>>,
    on_reorder_item: Option<Rc<dyn Fn(usize, usize)>>,
    on_reorder_start: Option<Rc<dyn Fn(usize)>>,
    on_reorder_end: Option<Rc<dyn Fn(usize)>>,
    require_drag_listener: bool,
    find_child_index: Option<FindChildIndex>,
    delayed_states: Rc<RefCell<FastHashMap<usize, Rc<Cell<bool>>>>>,
    widgets: FastHashMap<usize, Widget>,
    proxy_child_keys: FastHashMap<usize, crate::GlobalKey>,
    decorated_proxy: Option<(AnimationController, Widget)>,
    row_identities: FastHashMap<usize, ReorderRowIdentity>,
    materialized: std::ops::Range<usize>,
    viewport_content_origin: f32,
    auto_scroll: Option<ReorderAutoScroll>,
    order: Vec<usize>,
    item_positions: FastHashMap<usize, usize>,
    controller_revision: u64,
    axis: Axis,
    reverse: bool,
    semantic_direction: TextDirection,
    drag: Rc<RefCell<ReorderDrag>>,
}

struct ReorderableRenderSliverParams {
    controller: SliverReorderController,
    scroll: ScrollController,
    auto_scroll_velocity: f32,
    builder: Rc<dyn Fn(usize) -> Widget>,
    drag_context: DragDropContext<usize>,
    proxy_decorator: Option<Rc<ReorderItemProxyDecorator>>,
    on_reorder: Option<Rc<dyn Fn(usize, usize)>>,
    on_reorder_item: Option<Rc<dyn Fn(usize, usize)>>,
    on_reorder_start: Option<Rc<dyn Fn(usize)>>,
    on_reorder_end: Option<Rc<dyn Fn(usize)>>,
    item_extent: Option<f32>,
    item_extent_builder: Option<ListItemExtentBuilder>,
    prototype_item: Option<Widget>,
    axis: Axis,
    reverse: bool,
    require_drag_listener: bool,
    find_child_index: Option<FindChildIndex>,
}

/// Maps each logical item to its first visual position.
fn item_position_map(order: &[usize]) -> FastHashMap<usize, usize> {
    let mut positions =
        FastHashMap::with_capacity_and_hasher(order.len(), FastBuildHasher::default());
    for (position, item) in order.iter().enumerate() {
        positions.entry(*item).or_insert(position);
    }
    positions
}

impl ReorderableRenderSliver {
    fn new(params: ReorderableRenderSliverParams) -> Self {
        let ReorderableRenderSliverParams {
            controller,
            scroll,
            auto_scroll_velocity,
            builder,
            drag_context,
            proxy_decorator,
            on_reorder,
            on_reorder_item,
            on_reorder_start,
            on_reorder_end,
            item_extent,
            item_extent_builder,
            prototype_item,
            axis,
            reverse,
            require_drag_listener,
            find_child_index,
        } = params;
        let controller_revision = controller.revision();
        let order = controller.order();
        let index = match item_extent_builder {
            Some(ListItemExtentBuilder::WithDimensions(builder)) => {
                ReorderExtentIndex::Live(LayoutExtentPrefix::new(builder))
            }
            Some(ListItemExtentBuilder::Indexed(builder)) => ReorderExtentIndex::Measured {
                index: MeasuredExtentIndex::with_estimates(
                    order.len(),
                    DEFAULT_LAZY_ITEM_EXTENT,
                    move |position| builder(position),
                ),
                tight: true,
            },
            None => {
                if let Some(prototype) = prototype_item {
                    ReorderExtentIndex::Prototype(PrototypeExtent::new(prototype))
                } else if let Some(extent) = item_extent {
                    ReorderExtentIndex::Fixed(extent)
                } else {
                    ReorderExtentIndex::Measured {
                        index: MeasuredExtentIndex::new(order.len(), DEFAULT_LAZY_ITEM_EXTENT),
                        tight: false,
                    }
                }
            }
        };
        Self {
            index,
            builder,
            controller_revision,
            controller,
            scroll,
            auto_scroll_velocity,
            drag_context,
            proxy_decorator,
            on_reorder,
            on_reorder_item,
            on_reorder_start,
            on_reorder_end,
            require_drag_listener,
            find_child_index,
            delayed_states: Rc::default(),
            widgets: FastHashMap::default(),
            proxy_child_keys: FastHashMap::default(),
            decorated_proxy: None,
            row_identities: FastHashMap::default(),
            materialized: 0..0,
            viewport_content_origin: 0.,
            auto_scroll: None,
            item_positions: item_position_map(&order),
            order,
            axis,
            reverse,
            semantic_direction: TextDirection::Ltr,
            drag: Rc::new(RefCell::new(ReorderDrag::default())),
        }
    }

    fn sync_controller(&mut self) {
        let revision = self.controller.revision();
        if revision == self.controller_revision {
            return;
        }
        let last_move = self.controller.state.borrow().last_move;
        if revision == self.controller_revision + 1
            && let Some((from, to)) = last_move
        {
            self.apply_move(from, to);
        } else {
            self.sync_full_order();
        }
        self.controller_revision = revision;
    }

    fn apply_move(&mut self, from: usize, to: usize) {
        match &mut self.index {
            ReorderExtentIndex::Live(prefix) => prefix.invalidate(),
            ReorderExtentIndex::Fixed(_) | ReorderExtentIndex::Prototype(_) => {}
            ReorderExtentIndex::Measured { index, .. } => {
                let moved = index.move_item(from, to);
                debug_assert!(moved, "reorder source and destination are in range");
            }
        }
        move_row(&mut self.order, from, to);
        for slot in from.min(to)..=from.max(to) {
            self.item_positions.insert(self.order[slot], slot);
        }
        // Drag targets capture their old slots. All row IDs and proxy keys
        // remain valid because a move neither adds nor removes an item.
        self.widgets.clear();
    }

    fn sync_full_order(&mut self) {
        let next_order = self.controller.order();
        let changed = self.order != next_order;
        match &mut self.index {
            ReorderExtentIndex::Live(prefix) => prefix.invalidate(),
            ReorderExtentIndex::Fixed(_) | ReorderExtentIndex::Prototype(_) => {}
            ReorderExtentIndex::Measured { index, .. } if self.order.len() == next_order.len() => {
                for (destination, item) in next_order.iter().copied().enumerate() {
                    if self.order[destination] == item {
                        continue;
                    }
                    let Some(source) = self.order.iter().position(|candidate| *candidate == item)
                    else {
                        continue;
                    };
                    let moved = index.move_item(source, destination);
                    debug_assert!(moved, "reorder source and destination are in range");
                    move_row(&mut self.order, source, destination);
                }
            }
            ReorderExtentIndex::Measured { index, .. } => index.set_len(next_order.len()),
        }
        // A cached target captures its old destination position. Recreate the
        // lightweight drag wrappers after an order mutation while retaining
        // the underlying element by its stable logical item ID.
        if changed {
            self.widgets.clear();
        }
        self.item_positions = item_position_map(&next_order);
        self.widgets
            .retain(|item, _| self.item_positions.contains_key(item));
        self.row_identities
            .retain(|item, _| self.item_positions.contains_key(item));
        self.proxy_child_keys
            .retain(|item, _| self.item_positions.contains_key(item));
        self.order = next_order;
    }

    pub(super) fn adopt_keyed_rows(&mut self, retained: &Self) {
        for slot in retained.materialized.clone() {
            let Some(row) = retained
                .order
                .get(slot)
                .and_then(|item| retained.row_identities.get(item))
            else {
                continue;
            };
            let destination = self
                .find_child_index
                .as_ref()
                .and_then(|find| find(&row.builder_key))
                .unwrap_or(slot);
            if let Some(&item) = self.order.get(destination) {
                if destination == slot {
                    self.row_identities
                        .entry(item)
                        .or_insert_with(|| row.clone());
                } else {
                    self.row_identities.insert(item, row.clone());
                }
            }
        }
    }

    fn row_wrapper_key(
        &mut self,
        item: usize,
        key: Option<&WidgetKey>,
    ) -> Option<incular_core::UniqueKey> {
        let Some(key) = key.filter(|_| !self.require_drag_listener) else {
            self.row_identities.remove(&item);
            return None;
        };
        let row = self
            .row_identities
            .entry(item)
            .or_insert_with(|| ReorderRowIdentity {
                builder_key: key.clone(),
                wrapper_key: incular_core::UniqueKey::new(),
            });
        // A stale/out-of-date callback must not attach state to another row.
        if row.builder_key != *key {
            *row = ReorderRowIdentity {
                builder_key: key.clone(),
                wrapper_key: incular_core::UniqueKey::new(),
            };
        }
        Some(row.wrapper_key)
    }

    fn auto_scroll_duration(&self) -> Option<Duration> {
        let velocity = f64::from(self.auto_scroll_velocity);
        if !velocity.is_finite() || velocity <= 0. {
            return None;
        }
        let millis = (1000. / velocity).round().max(1.);
        Duration::try_from_secs_f64(millis / 1000.).ok()
    }

    fn auto_scroll_target(&self) -> Option<f32> {
        let drag = self.drag.borrow();
        let active = drag
            .active
            .as_ref()
            .filter(|active| active.drop.is_none())?;
        let pixel = self.scroll.offset();
        let min = self.scroll.min_offset();
        let max = self.scroll.max_offset();
        let viewport = self.scroll.viewport_extent();
        if !self.scroll.has_clients()
            || viewport <= 0.
            || active.extent > viewport
            || !self
                .scroll
                .attached_physics()
                .should_accept_user_offset(pixel, min, max)
        {
            return None;
        }
        // Offsets are measured from the content's leading edge, even in a
        // physically reversed viewport. A positive edge spill always means
        // increasing the logical scroll position.
        let start = self.viewport_content_origin + active.origin + drag.travel - pixel;
        let end = start + active.extent;
        let target = if start < 0. && pixel > min {
            (pixel - (-start).min(MAX_REORDER_OVERDRAG)).max(min)
        } else if end > viewport && pixel < max {
            (pixel + (end - viewport).min(MAX_REORDER_OVERDRAG)).min(max)
        } else {
            return None;
        };
        ((target - pixel).abs() >= 1.).then_some(target)
    }

    fn tick_auto_scroll(&mut self, now: Instant) -> bool {
        let duration = self.auto_scroll_duration();
        let target = duration.and_then(|_| self.auto_scroll_target());
        let (Some(duration), Some(target)) = (duration, target) else {
            if let Some(segment) = self.auto_scroll.take() {
                segment.activity.finish();
            }
            return false;
        };
        let offset = self.scroll.offset();
        let Some(segment) = &mut self.auto_scroll else {
            let activity = self.scroll.start_owned_activity(ActivityOrigin::Animation);
            if activity.is_current() {
                self.auto_scroll = Some(ReorderAutoScroll {
                    activity,
                    from: offset,
                    to: target,
                    started: now,
                });
            }
            return false;
        };
        let elapsed = now.saturating_duration_since(segment.started);
        let fraction = (elapsed.as_secs_f32() / duration.as_secs_f32()).min(1.);
        let sample = if fraction == 1. {
            segment.to
        } else {
            segment.from + (segment.to - segment.from) * fraction
        };
        let velocity = (segment.to - segment.from) / duration.as_secs_f32();
        let _ = segment.activity.set_velocity(velocity);
        let Some(moved) = segment.activity.drive(sample - offset) else {
            // A programmatic jump or a different driver has taken over.
            self.auto_scroll = None;
            return false;
        };
        let delta = moved.offset - offset;
        if delta != 0. {
            // Keep the floating proxy at the same screen position while the
            // list moves underneath it. The drop target follows the scroll.
            self.drag.borrow_mut().update(delta);
        }
        if fraction == 1. {
            if let Some(target) = self.auto_scroll_target() {
                let segment = self.auto_scroll.as_mut().expect("active scroll segment");
                segment.started = now;
                segment.from = moved.offset;
                segment.to = target;
            } else if let Some(segment) = self.auto_scroll.take() {
                segment.activity.finish();
            }
        }
        delta != 0.
    }

    fn semantics_for_item(
        &self,
        child: Widget,
        position: usize,
        item: usize,
        count: usize,
    ) -> Widget {
        let mut semantics = crate::Semantics::new(child).container(true);
        let (before, after) = match (self.axis, self.semantic_direction) {
            (Axis::Vertical, _) => ("Move up", "Move down"),
            (Axis::Horizontal, TextDirection::Ltr) => ("Move left", "Move right"),
            (Axis::Horizontal, TextDirection::Rtl) => ("Move right", "Move left"),
        };
        let action = |semantics: crate::Semantics, name, movement| {
            let controller = self.controller.clone();
            let legacy = self.on_reorder.clone();
            let adjusted = self.on_reorder_item.clone();
            semantics.custom_action(CustomSemanticsAction::new(name), move || {
                let Some(from) = controller.position_of(item) else {
                    return;
                };
                let count = controller.item_count();
                // Actions carry the logical item, not a stale visual slot.
                // Resolve the destination from the order at dispatch time.
                let insertion = match movement {
                    SemanticReorder::First if from > 0 => 0,
                    SemanticReorder::Before if from > 0 => from - 1,
                    SemanticReorder::After if from + 1 < count => from + 2,
                    SemanticReorder::Last if from + 1 < count => count,
                    _ => return,
                };
                dispatch_reorder(
                    &controller,
                    legacy.as_deref(),
                    adjusted.as_deref(),
                    from,
                    insertion,
                );
            })
        };
        if position > 0 {
            semantics = action(semantics, "Move to the start", SemanticReorder::First);
            semantics = action(semantics, before, SemanticReorder::Before);
        }
        if position + 1 < count {
            semantics = action(semantics, after, SemanticReorder::After);
            semantics = action(semantics, "Move to the end", SemanticReorder::Last);
        }
        semantics.into()
    }

    fn callbacks(&self) -> ReorderCallbacks {
        ReorderCallbacks {
            on_reorder_start: self.on_reorder_start.clone(),
            on_reorder_end: self.on_reorder_end.clone(),
        }
    }

    /// Wraps an item in its drag source. As in Flutter, the list (not a drop
    /// target) owns the reorder: the drag lifts the item into a proxy, the
    /// other items move aside, and the release animates the proxy into its
    /// slot before `onReorder` reports the move.
    fn child_widget(&mut self, position: usize, item: usize, count: usize) -> Widget {
        if let Some(widget) = self.widgets.get(&item) {
            return widget.clone();
        }
        let mut child = (self.builder)(item);
        let wrapper_key = self.row_wrapper_key(item, child.key());
        let context = self.drag_context.clone();
        let controller = self.controller.clone();
        let callbacks = self.callbacks();
        let delayed_states = self.delayed_states.clone();
        let drag = self.drag.clone();
        let (axis, reverse) = (self.axis, self.reverse);
        let mut install_source = |child: Widget, spec: reorderable::ReorderableListenerSpec| {
            let delayed = if spec.delayed {
                let delayed = delayed_states
                    .borrow_mut()
                    .entry(item)
                    .or_insert_with(|| Rc::new(Cell::new(false)))
                    .clone();
                Some(delayed)
            } else {
                delayed_states.borrow_mut().remove(&item);
                None
            };
            let can_start = delayed.clone();
            let start_index = spec.index;
            let draggable = Draggable::new(context.clone(), item, child)
                .on_start({
                    let drag = drag.clone();
                    let controller = controller.clone();
                    let callbacks = callbacks.clone();
                    move |_| {
                        // A delayed listener's drag starts only after its long
                        // press, so the start itself marks the listener started.
                        if let Some(started) = &can_start {
                            started.set(true);
                        }
                        begin_reorder(&drag, &controller, item, &callbacks, start_index);
                    }
                })
                .on_end({
                    let drag = drag.clone();
                    let callbacks = callbacks.clone();
                    let delayed = delayed.clone();
                    move |_| {
                        if delayed.as_ref().is_some_and(|started| !started.get()) {
                            return;
                        }
                        end_reorder(&drag, item, &callbacks);
                        if let Some(delayed) = &delayed {
                            delayed.set(false);
                        }
                    }
                })
                .on_cancel({
                    let drag = drag.clone();
                    let delayed = delayed.clone();
                    move |_| {
                        cancel_reorder(&drag, item);
                        if let Some(delayed) = &delayed {
                            delayed.set(false);
                        }
                    }
                });
            // Flutter `ReorderableDelayedDragStartListener`: one delayed drag
            // recognizer, not a long-press detector around an immediate drag.
            let draggable = if spec.delayed {
                draggable
                    .start_delay(incular_gestures::PointerGestureRecognizer::LONG_PRESS_TIMEOUT)
            } else {
                draggable
            };
            track_reorder_drag(draggable, &drag, axis, reverse, &self.scroll).into()
        };
        let found_listener = reorderable::install_listener(&mut child, &mut install_source);
        let source_enabled = found_listener.is_some_and(|spec| spec.enabled);
        if found_listener.is_none() {
            delayed_states.borrow_mut().remove(&item);
        }
        if !source_enabled && !self.require_drag_listener && found_listener.is_none() {
            let draggable = Draggable::new(context, item, child)
                .on_start({
                    let drag = drag.clone();
                    let controller = controller.clone();
                    let callbacks = callbacks.clone();
                    move |_| begin_reorder(&drag, &controller, item, &callbacks, position)
                })
                .on_end({
                    let drag = drag.clone();
                    let callbacks = callbacks.clone();
                    move |_| end_reorder(&drag, item, &callbacks)
                })
                .on_cancel({
                    let drag = drag.clone();
                    move |_| {
                        cancel_reorder(&drag, item);
                        delayed_states.borrow_mut().remove(&item);
                    }
                });
            child = track_reorder_drag(draggable, &drag, axis, reverse, &self.scroll).into();
        } else if found_listener.is_some() && !source_enabled {
            delayed_states.borrow_mut().remove(&item);
        }
        let mut child = self.semantics_for_item(child, position, item, count);
        if self.proxy_decorator.is_some() {
            // The decorated branch may add arbitrary wrappers. Reparent the
            // actual child so those transient wrappers cannot reset its state.
            let transfer_key = *self.proxy_child_keys.entry(item).or_default();
            child.set_key(Some(WidgetKey::Global(transfer_key)));
            child = crate::Listener::new(child).into();
        }
        // Match the generated semantics row as a sibling without duplicating
        // the actual user key (which may be a GlobalKey on the built child).
        child.set_key(wrapper_key.map(WidgetKey::Unique));
        self.widgets.insert(item, child.clone());
        child
    }

    fn presented_child(
        &mut self,
        position: usize,
        item: usize,
        count: usize,
        animation: Option<&AnimationController>,
    ) -> Widget {
        let widget = self.child_widget(position, item, count);
        let (Some(animation), Some(decorator)) = (animation, &self.proxy_decorator) else {
            return widget;
        };
        if let Some((active, decorated)) = &self.decorated_proxy
            && active == animation
        {
            return decorated.clone();
        }
        let mut wrapped = widget;
        let WidgetKind::RawInput { child, .. } = wrapped.kind_mut() else {
            unreachable!("a decoratable reorder row has a retained wrapper");
        };
        let inner = child.take().expect("decoratable reorder row child");
        *child = Some(decorator(inner, position, animation.clone().into()));
        self.decorated_proxy = Some((animation.clone(), wrapped.clone()));
        wrapped
    }

    /// Flutter `_dropCompleted`: `onReorder(from, to)` when they differ,
    /// with `to` counted before the dragged item is removed.
    fn complete_reorder(&self, from: usize, to: usize) {
        dispatch_reorder(
            &self.controller,
            self.on_reorder.as_deref(),
            self.on_reorder_item.as_deref(),
            from,
            to,
        );
    }
}

#[derive(Clone, Copy)]
enum SemanticReorder {
    First,
    Before,
    After,
    Last,
}

fn dispatch_reorder(
    controller: &SliverReorderController,
    legacy: Option<&dyn Fn(usize, usize)>,
    adjusted: Option<&dyn Fn(usize, usize)>,
    from: usize,
    to: usize,
) {
    if from == to {
        return;
    }
    let destination = if to > from { to - 1 } else { to };
    let moved = controller.move_item(from, destination);
    if let Some(callback) = legacy {
        callback(from, to);
    } else if let Some(callback) = adjusted
        && moved
    {
        callback(from, destination);
    }
}

impl RenderSliver for ReorderableRenderSliver {
    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        self.sync_controller();
        self.viewport_content_origin = constraints.preceding_scroll_extent;
        let direction = constraints.text_direction.unwrap_or(TextDirection::Ltr);
        if self.axis == Axis::Horizontal && self.semantic_direction != direction {
            self.semantic_direction = direction;
            self.widgets.clear();
        }
        let tight = !matches!(
            self.index,
            ReorderExtentIndex::Measured { tight: false, .. }
        );
        let (range, total, offsets) = match &mut self.index {
            ReorderExtentIndex::Live(prefix) => {
                let (range, total) = prefix.resolve(self.order.len(), constraints);
                let offsets = (range.start..=range.end)
                    .map(|index| prefix.edge(index))
                    .collect();
                (range, total, offsets)
            }
            mode @ (ReorderExtentIndex::Fixed(_) | ReorderExtentIndex::Prototype(_)) => {
                let (extent, measured) = match mode {
                    ReorderExtentIndex::Fixed(extent) => (*extent, true),
                    ReorderExtentIndex::Prototype(prototype) => {
                        (prototype.extent(constraints.axis), prototype.is_measured())
                    }
                    _ => unreachable!(),
                };
                let metrics = FixedExtentSliverMetrics::new(self.order.len(), f64::from(extent));
                let range = if measured {
                    let start = (constraints.scroll_offset + constraints.cache_origin).max(0.);
                    metrics
                        .cache_range_f32(start, start + constraints.remaining_cache_extent.max(0.))
                } else {
                    0..0
                };
                let offsets = (range.start..=range.end)
                    .map(|index| metrics.index_to_layout_offset(index) as f32)
                    .collect();
                (range, metrics.max_scroll_extent() as f32, offsets)
            }
            ReorderExtentIndex::Measured { index, .. } => {
                let start = (constraints.scroll_offset + constraints.cache_origin).max(0.);
                let range =
                    index.materialized_range(start, constraints.remaining_cache_extent.max(0.), 0.);
                let offsets = index.offsets_for_range(range.clone());
                (range, index.total_extent(), offsets)
            }
        };
        self.widgets
            .retain(|item, _| self.item_positions.contains_key(item));
        // Taken so the children can be built with `&mut self`; `child_widget`
        // never reads `order`.
        let order = std::mem::take(&mut self.order);
        let count = order.len();
        // While a reorder runs, the dragged item is the proxy: it follows the
        // drag (then its drop) and paints above the others, which move aside
        // by their gap translations (Flutter `_DragItemProxy` and
        // `_ReorderableItemState.offset`).
        let (proxy, animation, gaps) = {
            let drag = self.drag.borrow();
            (
                drag.active
                    .as_ref()
                    .zip(drag.proxy_offset())
                    .map(|(active, offset)| (active.item, active.index, offset, active.extent)),
                drag.active.as_ref().map(|active| active.proxy.clone()),
                range
                    .clone()
                    .map(|position| drag.gap_offset(position))
                    .collect::<Vec<_>>(),
            )
        };
        if animation.is_none() {
            self.decorated_proxy = None;
        }
        let first = range.start;
        self.materialized = range.clone();
        let uncached_proxy = proxy.filter(|&(_, position, _, _)| !range.contains(&position));
        let mut children: Vec<SliverChildLayout> = range
            .zip(gaps)
            .zip(offsets.windows(2))
            .map(|((position, gap), edges)| {
                let item = order[position];
                let slot = edges[0];
                let extent = edges[1] - slot;
                let (offset, placement, animation) = match proxy {
                    Some((_, index, offset, _)) if index == position => (
                        offset,
                        crate::scrolling::SliverChildPlacement::Floating,
                        animation.as_ref(),
                    ),
                    _ => (
                        slot + gap,
                        crate::scrolling::SliverChildPlacement::Flow,
                        None,
                    ),
                };
                SliverChildLayout {
                    id: SliverChildId::list_item(item),
                    widget: self.presented_child(position, item, count, animation),
                    semantic_index: Some(position),
                    offset: f64::from(offset),
                    cross_offset: 0.,
                    constraints: sliver_child_constraints(
                        constraints.axis,
                        constraints.cross_axis_extent,
                        tight.then_some(extent),
                    ),
                    extent,
                    placement,
                }
            })
            .collect();
        if let Some((item, position, offset, extent)) = uncached_proxy
            && self.item_positions.contains_key(&item)
        {
            children.push(SliverChildLayout {
                id: SliverChildId::list_item(item),
                widget: self.presented_child(position, item, count, animation.as_ref()),
                semantic_index: Some(position),
                offset: f64::from(offset),
                cross_offset: 0.,
                constraints: sliver_child_constraints(
                    constraints.axis,
                    constraints.cross_axis_extent,
                    tight.then_some(extent),
                ),
                extent,
                placement: crate::scrolling::SliverChildPlacement::Floating,
            });
        }
        // The built items' geometry also drives pointer-to-drop-slot mapping.
        {
            let mut drag = self.drag.borrow_mut();
            drag.first = first;
            drag.sliver_origin = constraints.preceding_scroll_extent;
            drag.offsets = offsets;
        }
        self.order = order;
        // The proxy paints last, above the list.
        if let Some(at) = children
            .iter()
            .position(|child| child.placement != crate::scrolling::SliverChildPlacement::Flow)
        {
            let proxy = children.remove(at);
            children.push(proxy);
        }
        if let ReorderExtentIndex::Prototype(prototype) = &self.index {
            children.push(prototype.child(constraints));
        }
        SliverLayout {
            geometry: SliverGeometry::from_scroll_extent(constraints, total),
            children,
            absorbed_overlap: 0.,
        }
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        match &mut self.index {
            ReorderExtentIndex::Live(_) | ReorderExtentIndex::Fixed(_) => false,
            ReorderExtentIndex::Prototype(prototype) => {
                child == PrototypeExtent::ID && prototype.record(extent)
            }
            ReorderExtentIndex::Measured { index, tight } => {
                !*tight
                    && child
                        .item_index()
                        .and_then(|item| self.item_positions.get(&item))
                        .is_some_and(|position| index.set_measured_extent(*position, extent))
            }
        }
    }

    fn revision(&self) -> u64 {
        let revision = match &self.index {
            ReorderExtentIndex::Live(_)
            | ReorderExtentIndex::Fixed(_)
            | ReorderExtentIndex::Prototype(_) => 0,
            ReorderExtentIndex::Measured { index, .. } => index.revision(),
        };
        self.controller
            .revision()
            .checked_add(revision)
            .expect("sliver list composite revision exhausted")
    }

    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        match self.index {
            ReorderExtentIndex::Live(_) => SliverScrollDependency::ScrollOffset,
            ReorderExtentIndex::Measured { .. }
            | ReorderExtentIndex::Fixed(_)
            | ReorderExtentIndex::Prototype(_) => SliverScrollDependency::CacheWindow,
        }
    }

    /// Advances the reorder proxy and gap animations before layout, and
    /// reports a landed drop (`_dropCompleted`).
    fn tick(&mut self, now: Instant) -> bool {
        let scrolled = self.tick_auto_scroll(now);
        let (changed, completed) = self.drag.borrow_mut().tick(now);
        if let Some((from, to)) = completed {
            self.complete_reorder(from, to);
        }
        changed || scrolled
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn is_animating(&self) -> bool {
        self.auto_scroll.is_some() || self.drag.borrow().is_animating()
    }
}

/// Reorderable sliver list. Items are wrapped in retained drag sources and
/// targets, so a normal pointer drag performs the same logical operation as a
/// Flutter reorderable list without OS-level input injection.
pub struct SliverReorderableList {
    controller: SliverReorderController,
    builder: Rc<dyn Fn(usize) -> Widget>,
    drag_context: DragDropContext<usize>,
    proxy_decorator: Option<Rc<ReorderItemProxyDecorator>>,
    on_reorder: Option<Rc<dyn Fn(usize, usize)>>,
    on_reorder_item: Option<Rc<dyn Fn(usize, usize)>>,
    on_reorder_start: Option<Rc<dyn Fn(usize)>>,
    on_reorder_end: Option<Rc<dyn Fn(usize)>>,
    item_extent: Option<f32>,
    item_extent_builder: Option<ListItemExtentBuilder>,
    prototype_item: Option<Widget>,
    require_drag_listener: bool,
    auto_scroll_velocity: f32,
    find_child_index: Option<FindChildIndex>,
}

impl SliverReorderableList {
    /// Creates a lazy list with a nonnegative item count.
    ///
    /// Convert a signed count with `usize::try_from` before building the list
    /// so a negative value cannot reach the item factory.
    ///
    /// ```compile_fail,E0600
    /// use incular_widgets::{SizedBox, SliverReorderableList};
    /// let invalid = SliverReorderableList::new(-1, |_| SizedBox::shrink());
    /// ```
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new<W>(item_count: usize, builder: impl Fn(usize) -> W + 'static) -> Self
    where
        W: Into<Widget> + 'static,
    {
        Self {
            controller: SliverReorderController::new(item_count),
            builder: Rc::new(move |i| builder(i).into()),
            drag_context: DragDropContext::new(),
            proxy_decorator: None,
            on_reorder: None,
            on_reorder_item: None,
            on_reorder_start: None,
            on_reorder_end: None,
            item_extent: None,
            item_extent_builder: None,
            prototype_item: None,
            require_drag_listener: false,
            auto_scroll_velocity: DEFAULT_REORDER_AUTO_SCROLL_VELOCITY,
            find_child_index: None,
        }
    }

    /// Replaces the retained order controller.
    #[must_use]
    pub fn controller(mut self, controller: SliverReorderController) -> Self {
        self.controller = controller;
        self
    }

    #[must_use]
    pub fn reorder_controller(&self) -> SliverReorderController {
        self.controller.clone()
    }

    /// Decorates only the floating drag item. The animation runs from zero
    /// to one while lifting and back to zero on drop.
    #[must_use]
    pub fn proxy_decorator(
        mut self,
        decorator: impl Fn(Widget, usize, DoubleAnimation) -> Widget + 'static,
    ) -> Self {
        self.proxy_decorator = Some(Rc::new(decorator));
        self
    }

    /// Sets scroll speed while a drag proxy extends beyond the viewport.
    /// The Flutter default is 50; zero disables edge scrolling.
    #[must_use]
    pub fn auto_scroller_velocity_scalar(mut self, velocity: f32) -> Self {
        self.auto_scroll_velocity = incular_core::finite_non_negative(velocity);
        self
    }

    /// Finds the new builder index of a retained keyed row when the list is
    /// rebuilt. Return `None` if the row has no known new index.
    #[must_use]
    pub fn find_child_index_callback(
        mut self,
        callback: impl Fn(&WidgetKey) -> Option<usize> + 'static,
    ) -> Self {
        self.find_child_index = Some(Rc::new(callback));
        self
    }

    /// Receives `(old_position, new_position)` after a successful drop.
    #[must_use]
    pub fn on_reorder(mut self, callback: impl Fn(usize, usize) + 'static) -> Self {
        self.on_reorder = Some(Rc::new(callback));
        self.on_reorder_item = None;
        self
    }

    /// Receives `(old_position, final_position)` after the old item is
    /// removed. This is the adjusted Flutter `onReorderItem` convention.
    #[must_use]
    pub fn on_reorder_item(mut self, callback: impl Fn(usize, usize) + 'static) -> Self {
        self.on_reorder_item = Some(Rc::new(callback));
        self.on_reorder = None;
        self
    }

    /// Receives the visual index once the drag source has actually started.
    #[must_use]
    pub fn on_reorder_start(mut self, callback: impl Fn(usize) + 'static) -> Self {
        self.on_reorder_start = Some(Rc::new(callback));
        self
    }

    /// Receives the insertion index before the dragged row is removed.
    /// A drop back at its original location still ends the drag.
    #[must_use]
    pub fn on_reorder_end(mut self, callback: impl Fn(usize) + 'static) -> Self {
        self.on_reorder_end = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub(crate) fn require_drag_listener(mut self, required: bool) -> Self {
        self.require_drag_listener = required;
        self
    }

    #[must_use]
    pub fn item_extent(mut self, extent: f32) -> Self {
        self.item_extent = extent.is_finite().then_some(extent.max(0.));
        self.item_extent_builder = None;
        self.prototype_item = None;
        self
    }

    #[must_use]
    pub fn item_extent_builder(mut self, builder: impl Fn(usize) -> f32 + 'static) -> Self {
        self.item_extent_builder = Some(ListItemExtentBuilder::Indexed(Rc::new(builder)));
        self.item_extent = None;
        self.prototype_item = None;
        self
    }

    /// Constrains each visual slot using its live sliver layout dimensions.
    /// Returning `None` ends the list at that slot.
    #[must_use]
    pub fn item_extent_builder_with_dimensions(
        mut self,
        builder: impl Fn(usize, incular_scroll::SliverLayoutDimensions) -> Option<f32> + 'static,
    ) -> Self {
        self.item_extent_builder = Some(ListItemExtentBuilder::WithDimensions(Rc::new(builder)));
        self.item_extent = None;
        self.prototype_item = None;
        self
    }

    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn prototype_item(mut self, prototype: impl Into<Widget>) -> Self {
        self.prototype_item = Some(prototype.into());
        self.item_extent = None;
        self.item_extent_builder = None;
        self
    }
}

impl Sliver for SliverReorderableList {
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

    fn create_render_sliver(
        &self,
        scroll: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(ReorderableRenderSliver::new(
            ReorderableRenderSliverParams {
                controller: self.controller.clone(),
                scroll: scroll.clone(),
                auto_scroll_velocity: self.auto_scroll_velocity,
                builder: self.builder.clone(),
                drag_context: self.drag_context.clone(),
                proxy_decorator: self.proxy_decorator.clone(),
                on_reorder: self.on_reorder.clone(),
                on_reorder_item: self.on_reorder_item.clone(),
                on_reorder_start: self.on_reorder_start.clone(),
                on_reorder_end: self.on_reorder_end.clone(),
                item_extent: self.item_extent,
                item_extent_builder: self.item_extent_builder.clone(),
                prototype_item: self.prototype_item.clone(),
                axis: _axis,
                reverse: _reverse,
                require_drag_listener: self.require_drag_listener,
                find_child_index: self.find_child_index.clone(),
            },
        ))
    }
}

struct AnimatedListEntry {
    id: u64,
    /// `None` while the entry rests at its full size and nobody else holds its
    /// animation, as nearly all entries of a long list do.
    animation: Option<AnimationController>,
    /// Whether the application got the animation and may drive it itself.
    handed_out: bool,
    removing: bool,
    outgoing_index: usize,
    removed_builder: Option<AnimatedRemovedItemBuilder>,
}

#[derive(Clone, Copy)]
struct AnimatedListEntrySnapshot {
    id: u64,
    value: f32,
    removing: bool,
    incoming: bool,
    logical_index: usize,
    builder_controls_size: bool,
}

impl AnimatedListEntry {
    fn is_active(&self) -> bool {
        self.animation
            .as_ref()
            .is_some_and(AnimationController::is_active)
    }

    fn value(&self) -> f32 {
        self.animation
            .as_ref()
            .map_or(1., AnimationController::value)
    }

    fn animation(&mut self, duration: Duration) -> &AnimationController {
        self.animation.get_or_insert_with(|| {
            let animation = AnimationController::new(duration);
            animation.set_value(1.);
            animation
        })
    }
}

struct SliverAnimatedListState {
    entries: Vec<AnimatedListEntry>,
    next_id: u64,
    duration: Duration,
    revision: u64,
    structure_revision: u64,
}

/// Retained insertion/removal state for [`SliverAnimatedList`]. Calling
/// `insert` or `remove` changes only this small state object; the viewport
/// then drives the size transition from its normal frame clock.
#[derive(Clone)]
pub struct SliverAnimatedListController {
    state: Rc<RefCell<SliverAnimatedListState>>,
}

impl SliverAnimatedListController {
    #[must_use]
    pub fn new(item_count: usize) -> Self {
        Self::with_duration(item_count, Duration::from_millis(300))
    }

    #[must_use]
    pub fn with_duration(item_count: usize, duration: Duration) -> Self {
        let entries = (0..item_count)
            .map(|id| AnimatedListEntry {
                id: id as u64,
                animation: None,
                handed_out: false,
                removing: false,
                outgoing_index: 0,
                removed_builder: None,
            })
            .collect();
        Self {
            state: Rc::new(RefCell::new(SliverAnimatedListState {
                entries,
                next_id: item_count as u64,
                duration,
                revision: 0,
                structure_revision: 0,
            })),
        }
    }

    #[must_use]
    pub fn item_count(&self) -> usize {
        self.state.borrow().entries.len()
    }

    #[must_use]
    pub fn duration(&self) -> Duration {
        self.state.borrow().duration
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.state.borrow().revision
    }

    /// Number of logical items, excluding retained outgoing slots.
    #[must_use]
    pub fn live_item_count(&self) -> usize {
        self.state
            .borrow()
            .entries
            .iter()
            .filter(|entry| !entry.removing)
            .count()
    }

    /// Inserts one logical item and starts its expansion from zero extent.
    pub fn insert(&self, index: usize) -> bool {
        self.insert_at(index, incular_core::time::now())
    }

    /// Deterministic-clock form of [`Self::insert`], useful for tests.
    pub fn insert_at(&self, index: usize, now: Instant) -> bool {
        self.insert_all_at(index, 1, now, self.duration()) == 1
    }

    /// Inserts a consecutive batch on the same frame clock and duration.
    pub fn insert_all_at(
        &self,
        index: usize,
        count: usize,
        now: Instant,
        duration: Duration,
    ) -> usize {
        if count == 0 {
            return 0;
        }
        let mut state = self.state.borrow_mut();
        let position = state
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| !entry.removing)
            .nth(index)
            .map_or(state.entries.len(), |(position, _)| position);
        let first_id = state.next_id;
        state.next_id = first_id
            .checked_add(u64::try_from(count).expect("animated list batch length"))
            .expect("animated list identity space exhausted");
        state.entries.splice(
            position..position,
            (0..count).map(|relative| {
                let animation = AnimationController::new(duration);
                animation.forward(now);
                AnimatedListEntry {
                    id: first_id + relative as u64,
                    animation: Some(animation),
                    handed_out: false,
                    removing: false,
                    outgoing_index: 0,
                    removed_builder: None,
                }
            }),
        );
        state.revision = state.revision.checked_add(1).expect("revision exhausted");
        state.structure_revision = state
            .structure_revision
            .checked_add(1)
            .expect("structure revision exhausted");
        count
    }

    /// Starts shrinking the item at `index`. It remains in the sliver until
    /// the reverse animation reaches zero, so the retained element and drag
    /// state are not destroyed halfway through the transition.
    pub fn remove(&self, index: usize) -> bool {
        self.remove_at(index, incular_core::time::now())
    }

    /// Deterministic-clock form of [`Self::remove`], useful for tests.
    pub fn remove_at(&self, index: usize, now: Instant) -> bool {
        self.begin_removal(index, now, self.duration(), None)
    }

    /// Replaces the logical item with its outgoing builder until its
    /// frame-clock animation finishes.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn remove_at_with_builder_and_duration<W, F>(
        &self,
        index: usize,
        now: Instant,
        duration: Duration,
        builder: F,
    ) -> bool
    where
        W: Into<Widget> + 'static,
        F: Fn(AnimatedItem) -> W + 'static,
    {
        self.begin_removal(
            index,
            now,
            duration,
            Some(Rc::new(move |item| builder(item).into())),
        )
    }

    /// Removes all live items, without modifying existing outgoing slots.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn remove_all_at_with_builder_and_duration<W, F>(
        &self,
        now: Instant,
        duration: Duration,
        builder: F,
    ) -> usize
    where
        W: Into<Widget> + 'static,
        F: Fn(AnimatedItem) -> W + 'static,
    {
        let builder: AnimatedRemovedItemBuilder = Rc::new(move |item| builder(item).into());
        (0..self.live_item_count())
            .rev()
            .filter(|&index| self.begin_removal(index, now, duration, Some(builder.clone())))
            .count()
    }

    fn begin_removal(
        &self,
        index: usize,
        now: Instant,
        duration: Duration,
        builder: Option<AnimatedRemovedItemBuilder>,
    ) -> bool {
        let (animation, already_animating) = {
            let mut state = self.state.borrow_mut();
            let default_duration = state.duration;
            let Some(entry) = state
                .entries
                .iter_mut()
                .filter(|entry| !entry.removing)
                .nth(index)
            else {
                return false;
            };
            entry.removing = true;
            entry.outgoing_index = index;
            entry.removed_builder = builder;
            let animation = entry.animation(default_duration).clone();
            let already_animating = animation.is_active();
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
            state.structure_revision = state
                .structure_revision
                .checked_add(1)
                .expect("structure revision exhausted");
            (animation, already_animating)
        };
        if !already_animating {
            animation.set_duration(duration);
        }
        animation.reverse(now);
        true
    }

    fn outgoing_builder(&self, id: u64) -> Option<AnimatedRemovedItemBuilder> {
        self.state
            .borrow()
            .entries
            .iter()
            .find(|entry| entry.id == id)
            .and_then(|entry| entry.removed_builder.clone())
    }

    /// Advances all active insert/remove transitions and removes entries that
    /// have completed their reverse animation.
    pub fn tick(&self, now: Instant) -> bool {
        let mut state = self.state.borrow_mut();
        let mut changed = false;
        let mut finished = false;
        for entry in &mut state.entries {
            let Some(animation) = &entry.animation else {
                continue;
            };
            changed |= animation.tick(now);
            if animation.is_active() {
                continue;
            }
            if entry.removing {
                finished |= animation.value() <= 0.;
            } else if !entry.handed_out && animation.value() == 1. {
                entry.animation = None;
            }
        }
        let before = state.entries.len();
        if finished {
            state
                .entries
                .retain(|entry| !(entry.removing && !entry.is_active() && entry.value() <= 0.));
        }
        if state.entries.len() != before {
            changed = true;
            state.structure_revision = state
                .structure_revision
                .checked_add(1)
                .expect("structure revision exhausted");
        }
        if changed {
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
        }
        changed
    }

    #[must_use]
    pub fn is_animating(&self) -> bool {
        self.state
            .borrow()
            .entries
            .iter()
            .any(AnimatedListEntry::is_active)
    }

    fn structure_revision(&self) -> u64 {
        self.state.borrow().structure_revision
    }

    fn snapshot_into(&self, out: &mut Vec<AnimatedListEntrySnapshot>) {
        out.clear();
        let mut next_live_index = 0;
        out.extend(self.state.borrow().entries.iter().map(|entry| {
            let logical_index = if entry.removing {
                entry.outgoing_index
            } else {
                let index = next_live_index;
                next_live_index += 1;
                index
            };
            AnimatedListEntrySnapshot {
                id: entry.id,
                value: entry.value().clamp(0., 1.),
                removing: entry.removing,
                incoming: !entry.removing && entry.is_active(),
                logical_index,
                builder_controls_size: entry.removed_builder.is_some(),
            }
        }));
    }

    /// The animation driving the entry with stable identity `id`.
    #[must_use]
    pub fn animation_for_id(&self, id: u64) -> Option<AnimationController> {
        self.hand_out(|entries| entries.iter_mut().find(|entry| entry.id == id))
    }

    /// The animation driving the entry currently at `index`.
    #[must_use]
    pub fn animation_for_index(&self, index: usize) -> Option<AnimationController> {
        self.hand_out(|entries| entries.get_mut(index))
    }

    fn hand_out(
        &self,
        find: impl FnOnce(&mut Vec<AnimatedListEntry>) -> Option<&mut AnimatedListEntry>,
    ) -> Option<AnimationController> {
        let mut state = self.state.borrow_mut();
        let duration = state.duration;
        let entry = find(&mut state.entries)?;
        entry.handed_out = true;
        Some(entry.animation(duration).clone())
    }
}

impl AnimatedListEntrySnapshot {
    /// Whether both are laid out alike. The index is no part of that.
    fn rests_like(&self, other: &Self) -> bool {
        self.value == other.value
            && self.removing == other.removing
            && self.incoming == other.incoming
            && self.builder_controls_size == other.builder_controls_size
    }
}

pub(super) struct AnimatedExtentRenderSliver {
    controller: SliverAnimatedListController,
    find_child_index: Option<FindChildIndex>,
    previous_keyed_rows: Vec<(WidgetKey, Option<f32>)>,
    remapped_positions: Vec<usize>,
    builder: SliverAnimatedItemBuilder,
    index: MeasuredExtentIndex,
    /// Revisions of the indexes that `index` replaced: a new one counts from
    /// zero, and the revision of the sliver must not come back to an old value.
    past_revisions: u64,
    entries: Vec<AnimatedListEntrySnapshot>,
    spare_entries: Vec<AnimatedListEntrySnapshot>,
    /// The entries laid out last, in order.
    positions: Vec<usize>,
    /// Where in `positions` the last reported child was: children report
    /// their extents in order.
    reported: usize,
    base_extents: FastHashMap<u64, f32>,
    /// Entries whose animation moved since the structure changed last.
    moved: FastHashSet<u64>,
    widgets: FastHashMap<u64, (AnimatedItem, Widget)>,
    structure_revision: u64,
    estimated_extent: f32,
}

impl AnimatedExtentRenderSliver {
    fn new(
        controller: SliverAnimatedListController,
        builder: SliverAnimatedItemBuilder,
        estimated_extent: f32,
        find_child_index: Option<FindChildIndex>,
    ) -> Self {
        let estimated_extent = estimated_extent.max(1.);
        let mut entries = Vec::new();
        controller.snapshot_into(&mut entries);
        Self {
            index: MeasuredExtentIndex::new(entries.len(), estimated_extent),
            past_revisions: 0,
            controller,
            find_child_index,
            previous_keyed_rows: Vec::new(),
            remapped_positions: Vec::new(),
            builder,
            entries,
            spare_entries: Vec::new(),
            positions: Vec::new(),
            reported: 0,
            base_extents: FastHashMap::default(),
            moved: FastHashSet::default(),
            widgets: FastHashMap::default(),
            structure_revision: u64::MAX,
            estimated_extent,
        }
    }

    fn cached_keyed_rows(&self) -> Vec<(WidgetKey, Option<f32>)> {
        self.positions
            .iter()
            .filter_map(|&position| {
                let entry = self.entries.get(position)?;
                if entry.removing {
                    return None;
                }
                let key = self.widgets.get(&entry.id)?.1.key()?.clone();
                Some((key, self.base_extents.get(&entry.id).copied()))
            })
            .collect()
    }

    pub(super) fn adopt_keyed_rows(&mut self, retained: &Self) {
        if self.find_child_index.is_some() {
            self.previous_keyed_rows = retained.cached_keyed_rows();
        }
    }

    fn remap_keyed_rows(&mut self, next: &[AnimatedListEntrySnapshot]) {
        let Some(find_index) = self.find_child_index.clone() else {
            return;
        };
        let mut previous = std::mem::take(&mut self.previous_keyed_rows);
        previous.extend(self.cached_keyed_rows());
        if previous.is_empty() {
            return;
        }
        let live_slots: Vec<_> = next
            .iter()
            .enumerate()
            .filter(|(_, entry)| !entry.removing)
            .map(|(position, entry)| (position, entry.id))
            .collect();
        for (key, extent) in previous {
            if let Some((position, id)) =
                find_index(&key).and_then(|index| live_slots.get(index).copied())
            {
                if let Some(extent) = extent {
                    self.base_extents.insert(id, extent);
                }
                self.remapped_positions.push(position);
            }
        }
        // Build the current logical item at each slot. The viewport's existing
        // keyed reconciliation moves the retained elements, not their snapshots.
        self.widgets.clear();
    }

    fn sync_entries(&mut self) {
        let mut next = std::mem::take(&mut self.spare_entries);
        self.controller.snapshot_into(&mut next);
        let structure_revision = self.controller.structure_revision();
        if structure_revision != self.structure_revision {
            if self.find_child_index.is_some() {
                self.replace_entries(&next);
            } else {
                self.edit_entries(&next);
            }
            self.structure_revision = structure_revision;
            self.moved.clear();
        } else {
            for (position, (old, next)) in self.entries.iter().zip(&next).enumerate() {
                if old.value == next.value {
                    continue;
                }
                self.moved.insert(next.id);
                if !self.builder.animated
                    && !next.builder_controls_size
                    && (old.value - next.value).abs() > f32::EPSILON
                {
                    let base = self
                        .base_extents
                        .get(&next.id)
                        .copied()
                        .unwrap_or(self.estimated_extent);
                    let _ = self.index.set_measured_extent(position, base * next.value);
                }
            }
        }
        self.spare_entries = std::mem::replace(&mut self.entries, next);
    }

    /// The position of entry `id`. Children of the last layout report in order.
    fn position_of(&mut self, id: u64) -> Option<usize> {
        let is_at = |&position: &usize| {
            self.entries
                .get(position)
                .is_some_and(|entry| entry.id == id)
        };
        let laid_out = [self.reported, self.reported + 1]
            .into_iter()
            .find(|&at| self.positions.get(at).is_some_and(is_at))
            .or_else(|| self.positions.iter().position(is_at));
        if let Some(at) = laid_out {
            self.reported = at;
            return Some(self.positions[at]);
        }
        self.entries.iter().position(|entry| entry.id == id)
    }

    /// Starts over with `next`, whose rows can be the same as before under
    /// other identities.
    fn replace_entries(&mut self, next: &[AnimatedListEntrySnapshot]) {
        self.remap_keyed_rows(next);
        self.past_revisions += self.index.revision();
        self.index = MeasuredExtentIndex::new(next.len(), self.estimated_extent);
        let live: FastHashSet<u64> = next.iter().map(|entry| entry.id).collect();
        self.base_extents.retain(|id, _| live.contains(id));
        self.widgets.retain(|id, _| live.contains(id));
        for (position, entry) in next.iter().enumerate() {
            if let Some(extent) = self.known_extent(entry) {
                let _ = self.index.set_measured_extent(position, extent);
            }
        }
    }

    /// Replaces only the entries between the first and the last difference: a
    /// row added to a long list leaves the others as they are.
    fn edit_entries(&mut self, next: &[AnimatedListEntrySnapshot]) {
        let previous = std::mem::take(&mut self.entries);
        let same = |(old, new): &(&AnimatedListEntrySnapshot, &AnimatedListEntrySnapshot)| {
            old.id == new.id
        };
        let start = previous.iter().zip(next).take_while(same).count();
        let tail = previous[start..]
            .iter()
            .rev()
            .zip(next[start..].iter().rev())
            .take_while(same)
            .count();
        let removed = start..previous.len() - tail;
        let added = start..next.len() - tail;
        let staying: FastHashSet<u64> = next[added.clone()].iter().map(|entry| entry.id).collect();
        for entry in &previous[removed.clone()] {
            if !staying.contains(&entry.id) {
                self.base_extents.remove(&entry.id);
                self.widgets.remove(&entry.id);
            }
        }
        self.index.remove(removed.clone());
        self.index.insert(start, added.len());
        for position in added.clone() {
            if let Some(extent) = self.known_extent(&next[position]) {
                let _ = self.index.set_measured_extent(position, extent);
            }
        }
        let kept = previous[..start].iter().zip(&next[..start]).enumerate();
        let kept_tail = previous[removed.end..].iter().zip(&next[added.end..]);
        for (position, (old, new)) in kept.chain((added.end..).zip(kept_tail)) {
            // A resting row still has the extent it was given last.
            if new.value < 1. || !new.rests_like(old) || self.moved.contains(&new.id) {
                let _ = match self.known_extent(new) {
                    Some(extent) => self.index.set_measured_extent(position, extent),
                    None => self.index.invalidate_extent(position),
                };
            }
        }
        self.entries = previous;
    }

    /// The extent of an entry, unless it is the estimate of the index.
    fn known_extent(&self, entry: &AnimatedListEntrySnapshot) -> Option<f32> {
        let measured = self.base_extents.get(&entry.id).copied();
        if measured.is_none() && entry.value == 1. {
            return None;
        }
        Some(if self.builder.animated || entry.builder_controls_size {
            measured.unwrap_or(self.estimated_extent * entry.value)
        } else {
            measured.unwrap_or(self.estimated_extent) * entry.value
        })
    }

    fn child_widget(&mut self, entry: AnimatedListEntrySnapshot) -> Widget {
        // Flutter `AnimatedItemBuilder(context, index, animation)`: an
        // animated builder sees the entry's progress, so it is rebuilt when
        // that changes; an index-only builder is built once per entry.
        let item = AnimatedItem {
            id: entry.id,
            index: entry.logical_index,
            value: entry.value,
            phase: if entry.removing {
                AnimatedItemPhase::Outgoing
            } else if entry.incoming {
                AnimatedItemPhase::Incoming
            } else {
                AnimatedItemPhase::Stable
            },
        };
        if let Some((built, widget)) = self.widgets.get(&entry.id)
            && ((!self.builder.animated && !entry.builder_controls_size) || *built == item)
        {
            return widget.clone();
        }
        let widget = if entry.builder_controls_size {
            self.controller
                .outgoing_builder(entry.id)
                .expect("committed removal builder")(item)
        } else {
            (self.builder.build)(entry.logical_index, item)
        };
        self.widgets.insert(entry.id, (item, widget.clone()));
        widget
    }
}

impl RenderSliver for AnimatedExtentRenderSliver {
    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        self.sync_entries();
        let cache_start = (constraints.scroll_offset + constraints.cache_origin).max(0.);
        let cache_end = (cache_start + constraints.remaining_cache_extent).max(cache_start);
        let mut positions = std::mem::take(&mut self.positions);
        positions.clear();
        positions.extend(self.index.materialized_range(
            cache_start,
            (cache_end - cache_start).max(0.),
            0.,
        ));
        positions.append(&mut self.remapped_positions);
        // A freshly inserted zero-size entry does not intersect an offset
        // interval mathematically, but it must still be retained so its size
        // transition can paint on the next frame.
        positions.extend(
            self.entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| entry.value < 1. || entry.removing)
                .map(|(position, _)| position),
        );
        positions.sort_unstable();
        positions.dedup();
        let children = positions
            .iter()
            .copied()
            .map(|position| {
                let entry = self.entries[position];
                let offset = self.index.offset_for_index(position);
                let extent = (self.index.offset_for_index(position + 1) - offset).max(0.);
                SliverChildLayout {
                    id: SliverChildId::list_item(entry.id as usize),
                    widget: self.child_widget(entry),
                    semantic_index: Some(position),
                    offset: f64::from(offset),
                    cross_offset: 0.,
                    constraints: sliver_child_constraints(
                        constraints.axis,
                        constraints.cross_axis_extent,
                        (!self.builder.animated
                            && !entry.builder_controls_size
                            && (entry.incoming || entry.removing))
                            .then_some(extent),
                    ),
                    extent,
                    placement: crate::scrolling::SliverChildPlacement::Flow,
                }
            })
            .collect();
        self.positions = positions;
        SliverLayout {
            geometry: SliverGeometry::from_scroll_extent(constraints, self.index.total_extent()),
            children,
            absorbed_overlap: 0.,
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        let Some(id) = child.0.checked_sub(1) else {
            return false;
        };
        let Some(position) = self.position_of(id) else {
            return false;
        };
        let entry = self.entries[position];
        if !extent.is_finite()
            || extent < 0.
            || (!self.builder.animated
                && !entry.builder_controls_size
                && entry.value <= f32::EPSILON)
        {
            return false;
        }
        let base = if self.builder.animated || entry.builder_controls_size {
            extent
        } else {
            (extent / entry.value).max(0.)
        };
        self.base_extents.insert(id, base);
        self.index.set_measured_extent(position, extent)
    }

    fn revision(&self) -> u64 {
        self.controller
            .revision()
            .checked_add(self.past_revisions + self.index.revision())
            .expect("animated list composite revision exhausted")
    }

    fn tick(&mut self, now: Instant) -> bool {
        let changed = self.controller.tick(now);
        if changed {
            self.sync_entries();
        }
        changed
    }

    fn is_animating(&self) -> bool {
        self.controller.is_animating()
    }
}

/// Animated list sliver with retained insertion/removal transitions.
/// The item builder of a [`SliverAnimatedList`].
#[derive(Clone)]
struct SliverAnimatedItemBuilder {
    build: AnimatedItemBuilder,
    /// Whether the builder reads the item's animation.
    animated: bool,
}

pub struct SliverAnimatedList {
    builder: SliverAnimatedItemBuilder,
    controller: SliverAnimatedListController,
    find_child_index: Option<FindChildIndex>,
}

impl SliverAnimatedList {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new<W>(item_count: usize, builder: impl Fn(usize) -> W + 'static) -> Self
    where
        W: Into<Widget> + 'static,
    {
        Self {
            controller: SliverAnimatedListController::new(item_count),
            find_child_index: None,
            builder: SliverAnimatedItemBuilder {
                build: Rc::new(move |i, _| builder(i).into()),
                animated: false,
            },
        }
    }

    /// Flutter `SliverAnimatedList(itemBuilder: (context, index, animation))`:
    /// the builder also receives the item's animation snapshot, so it can
    /// fade or slide the item while it is inserted or removed. The item is
    /// rebuilt whenever its animation value or phase changes; use
    /// [`SliverAnimatedListController::animation_for_id`] for the live
    /// controller.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn animated<W>(
        item_count: usize,
        builder: impl Fn(usize, AnimatedItem) -> W + 'static,
    ) -> Self
    where
        W: Into<Widget> + 'static,
    {
        Self {
            controller: SliverAnimatedListController::new(item_count),
            find_child_index: None,
            builder: SliverAnimatedItemBuilder {
                build: Rc::new(move |i, item| builder(i, item).into()),
                animated: true,
            },
        }
    }

    #[must_use]
    pub fn controller(mut self, controller: SliverAnimatedListController) -> Self {
        self.controller = controller;
        self
    }

    /// Maps a retained child key to its current logical list index.
    /// Outgoing animation slots are excluded from this index space.
    #[must_use]
    pub fn find_child_index_callback(
        mut self,
        callback: impl Fn(&WidgetKey) -> Option<usize> + 'static,
    ) -> Self {
        self.find_child_index = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn animation_controller(&self) -> SliverAnimatedListController {
        self.controller.clone()
    }
}

impl Sliver for SliverAnimatedList {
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

    fn create_render_sliver(
        &self,
        _controller: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(AnimatedExtentRenderSliver::new(
            self.controller.clone(),
            self.builder.clone(),
            DEFAULT_LAZY_ITEM_EXTENT,
            self.find_child_index.clone(),
        ))
    }
}
