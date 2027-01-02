//! Scrolling by item instead of by pixel.
//!
//! The height of a lazy row is unknown until the row is laid out, so "scroll
//! to row 500" has no pixel answer in advance. An [`ItemScrollController`]
//! keeps the request and the viewport resolves it while it lays out, against
//! the rows it has just measured.

use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::{Rc, Weak},
    time::Duration,
};

use incular_animation::{Curve, Simulation};
use incular_core::reactivity::{DependencySource, Subscription};

use crate::{ScrollAnimationCompletion, ScrollController, ScrollDriveMove, ScrollDriveSample};

/// An item and where in the viewport it goes.
///
/// A plain index converts into the target that puts the item at the leading
/// edge: the top of a vertical list, the bottom of a reversed one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemTarget {
    /// The item's index. An index past the end means the last item.
    pub index: usize,
    /// `0.` puts the item at the leading edge of the viewport, `0.5` in the
    /// middle and `1.` at the trailing edge.
    pub alignment: f32,
}

impl ItemTarget {
    /// The item at the leading edge of the viewport.
    #[must_use]
    pub const fn new(index: usize) -> Self {
        Self {
            index,
            alignment: 0.,
        }
    }

    /// The item in the middle of the viewport.
    #[must_use]
    pub const fn centered(index: usize) -> Self {
        Self {
            index,
            alignment: 0.5,
        }
    }

    /// The item at the trailing edge of the viewport.
    #[must_use]
    pub const fn trailing(index: usize) -> Self {
        Self {
            index,
            alignment: 1.,
        }
    }
}

impl From<usize> for ItemTarget {
    fn from(index: usize) -> Self {
        Self::new(index)
    }
}

/// Where an item's edges are, in logical pixels from the leading edge of the
/// part of the viewport that no pinned header covers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemPosition {
    pub leading: f32,
    pub trailing: f32,
}

/// The items of one mounted sliver, in the scroll offsets of its viewport.
#[doc(hidden)]
pub trait ScrollItemSource {
    /// The scroll offset that puts `target` in its place, by what is known
    /// now. `None` while the sliver has no items or no layout.
    fn offset_for(&self, target: ItemTarget) -> Option<f32>;
    /// A jump may wait for bounded exact geometry instead of moving into an
    /// unplaced region. Animations can still use the estimated offset.
    fn jump_offset_for(&self, target: ItemTarget) -> Option<f32> {
        self.offset_for(target)
    }

    /// The items the viewport shows at the scroll offset `pixels`.
    fn visible_at(&self, pixels: f32) -> Option<Range<usize>>;
    fn position_at(&self, index: usize, pixels: f32) -> Option<ItemPosition>;
    /// Keeps the items on screen where they are while estimates of the items
    /// outside it improve, before a drive crosses them.
    fn hold_visible(&self, pixels: f32);
}

/// An unresolved request to place an item.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemRequest {
    pub target: ItemTarget,
    /// The end of a drive: the item is on screen and must not move to a
    /// better estimate of its scroll offset.
    pub in_view: bool,
}

struct Attachment {
    controller: ScrollController,
    source: Weak<dyn ScrollItemSource>,
}

#[derive(Default)]
struct ItemState {
    initial: Option<ItemTarget>,
    /// The mounted position that took the initial item.
    started: Option<u64>,
    request: Option<ItemRequest>,
    /// Pixel offset at a bounded, unfinished layout step. User scrolling
    /// supersedes that step rather than jumping later.
    deferred_offset: Option<f32>,
    attachment: Option<Attachment>,
    visible: Range<usize>,
    /// Only masonry can have holes between its first and last visible index.
    sparse_visible: Option<Vec<usize>>,
    revision: u64,
}

impl ItemState {
    fn visible_indices(&self) -> Vec<usize> {
        self.sparse_visible
            .clone()
            .unwrap_or_else(|| self.visible.clone().collect())
    }
}

/// Scrolls a lazy list or grid to an item, and reports the items on screen.
///
/// Hand it to a `ListView`, a `GridView` or an indexed sliver. Rows and tiles
/// can have any height: the viewport measures the target's surroundings
/// instead of building the skipped prefix. Masonry with known heights may
/// need successive bounded geometry passes to establish the exact columns.
///
/// ```
/// use incular_scroll::{ItemScrollController, ItemTarget};
///
/// let items = ItemScrollController::starting_at(500);
/// items.jump_to(20);
/// items.jump_to(ItemTarget::centered(42));
/// ```
///
/// Clones share one state. One controller serves one mounted list.
#[derive(Clone, Default)]
pub struct ItemScrollController {
    changes: DependencySource,
    state: Rc<RefCell<ItemState>>,
}

impl std::fmt::Debug for ItemScrollController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.state.borrow();
        f.debug_struct("ItemScrollController")
            .field("attached", &state.attachment.is_some())
            .field("visible", &state.visible)
            .field("request", &state.request)
            .finish()
    }
}

impl PartialEq for ItemScrollController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.state, &other.state)
    }
}

impl Eq for ItemScrollController {}

impl ItemScrollController {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Shows `target` when the list first appears, without building the items
    /// before it. A restored scroll position takes precedence. An empty list
    /// waits for its items.
    #[must_use]
    pub fn starting_at(target: impl Into<ItemTarget>) -> Self {
        let items = Self::default();
        items.state.borrow_mut().initial = Some(target.into());
        items
    }

    /// Whether a mounted list uses this controller.
    #[must_use]
    pub fn is_attached(&self) -> bool {
        self.attached().is_some()
    }

    /// Moves to `target` without animation. Normally the next frame shows it
    /// in place; a distant known-extent masonry request may need more than
    /// one bounded geometry step.
    ///
    /// Near the end of the content the item stays as close to its place as
    /// the scroll range allows. Before the list is mounted, or while it is
    /// empty, the request waits for it.
    pub fn jump_to(&self, target: impl Into<ItemTarget>) {
        let target = target.into();
        self.place(ItemRequest {
            target,
            in_view: false,
        });
        let Some((controller, source)) = self.attached() else {
            return;
        };
        let offset = source
            .jump_offset_for(target)
            .unwrap_or(controller.offset());
        // An interrupted activity ends here, and listeners hear of the move.
        // The layout that follows corrects the estimate silently.
        controller.jump_to(offset.clamp(controller.min_offset(), controller.max_offset()));
        controller.changes.notify();
    }

    /// Scrolls to `target` over `duration`. Items measured on the way move
    /// the destination, and the motion bends towards it instead of ending
    /// beside it. A touch, a wheel or another scroll request stops it.
    ///
    /// Without a mounted list, or with a zero duration, this is
    /// [`jump_to`](Self::jump_to). With reduced motion it lands at once.
    pub fn animate_to(&self, target: impl Into<ItemTarget>, duration: Duration, curve: Curve) {
        drop(self.animate_to_completion(target, duration, curve));
    }

    /// Like [`animate_to`](Self::animate_to), returning a future that
    /// completes when the motion ends or something else replaces it.
    pub fn animate_to_completion(
        &self,
        target: impl Into<ItemTarget>,
        duration: Duration,
        curve: Curve,
    ) -> ScrollAnimationCompletion {
        let target = target.into();
        let attached = self.attached().filter(|(controller, source)| {
            !duration.is_zero()
                && !controller.is_fixed_viewport_offset()
                && source.offset_for(target).is_some()
        });
        let Some((controller, source)) = attached else {
            self.jump_to(target);
            return ScrollAnimationCompletion::ready();
        };
        {
            let mut state = self.state.borrow_mut();
            state.request = None;
            state.deferred_offset = None;
        }
        source.hold_visible(controller.offset());
        let drive = Rc::new(ItemDrive {
            items: Rc::downgrade(&self.state),
            changes: self.changes.clone(),
            target,
            duration,
            curve,
            progress: Cell::new(0.),
            distance: Cell::new(0.),
        });
        let landing = {
            let items = self.clone();
            move || items.jump_to(target)
        };
        controller.queue_item_drive(
            Box::new(DriveClock(drive.clone())),
            Box::new(move |sample| drive.advance(sample)),
            Box::new(landing),
        )
    }

    /// The range spanning items that are at least partly on screen. Masonry
    /// grids may have holes; use [`visible_indices`](Self::visible_indices) for
    /// the exact set. Empty before
    /// the first layout and while the list is scrolled out of its viewport.
    ///
    /// A component that reads this while it builds is rebuilt when the range
    /// changes.
    #[must_use]
    pub fn visible_items(&self) -> Range<usize> {
        self.changes.track();
        self.state.borrow().visible.clone()
    }

    /// The exact visible indices, in index order. Unlike a regular list,
    /// a masonry grid can have visible tiles on both sides of an invisible
    /// tile. The returned snapshot is independent of later layouts.
    #[must_use]
    pub fn visible_indices(&self) -> Vec<usize> {
        self.changes.track();
        self.state.borrow().visible_indices()
    }

    /// Reports changes to the exact set of visible items, including changes
    /// inside an unchanged masonry range.
    pub fn on_visible_indices_changed(
        &self,
        listener: impl Fn(Vec<usize>) + 'static,
    ) -> Subscription {
        let previous = RefCell::new(self.state.borrow().visible_indices());
        let state = Rc::downgrade(&self.state);
        self.changes
            .subscribe("ItemScrollController::visible_indices", move || {
                if let Some(state) = state.upgrade() {
                    let indices = state.borrow().visible_indices();
                    if *previous.borrow() != indices {
                        previous.replace(indices.clone());
                        listener(indices);
                    }
                }
            })
    }

    /// Calls `listener` with the new range whenever
    /// [`visible_items`](Self::visible_items) changes, until the returned
    /// subscription is dropped.
    pub fn on_visible_items_changed(
        &self,
        listener: impl Fn(Range<usize>) + 'static,
    ) -> Subscription {
        let previous = RefCell::new(self.state.borrow().visible.clone());
        let state = Rc::downgrade(&self.state);
        self.changes
            .subscribe("ItemScrollController::visible_items", move || {
                if let Some(state) = state.upgrade() {
                    let visible = state.borrow().visible.clone();
                    if *previous.borrow() != visible {
                        previous.replace(visible.clone());
                        listener(visible);
                    }
                }
            })
    }

    /// Where `index` is in the viewport. The position of an item that is not
    /// on screen is an estimate. `None` without a mounted list or such item.
    #[must_use]
    pub fn item_position(&self, index: usize) -> Option<ItemPosition> {
        let (controller, source) = self.attached()?;
        source.position_at(index, controller.offset())
    }

    fn attached(&self) -> Option<(ScrollController, Rc<dyn ScrollItemSource>)> {
        let state = self.state.borrow();
        let attachment = state.attachment.as_ref()?;
        Some((attachment.controller.clone(), attachment.source.upgrade()?))
    }

    fn place(&self, request: ItemRequest) {
        let mut state = self.state.borrow_mut();
        state.request = Some(request);
        state.deferred_offset = None;
        state.revision += 1;
    }
}

/// The viewport's side of the controller.
#[doc(hidden)]
impl ItemScrollController {
    /// Grows with every request, so a viewport lays out again even if the
    /// request does not change its scroll offset.
    #[must_use]
    pub fn request_revision(&self) -> u64 {
        self.state.borrow().revision
    }

    /// Connects the mounted sliver. A new scroll position takes the initial
    /// item unless it has a saved offset to restore.
    pub fn attach(&self, controller: &ScrollController, source: Weak<dyn ScrollItemSource>) {
        let position = controller.attachment_id();
        let restores = controller.has_pending_restored_offset();
        let mut state = self.state.borrow_mut();
        if let Some(previous) = state.deferred_offset.take()
            && state.started == position
            && controller.diagnostic_pixels() != previous
        {
            state.request = None;
        }
        if state.started != position || position.is_none() {
            state.started = position;
            if state.request.is_none()
                && !restores
                && let Some(target) = state.initial
            {
                state.request = Some(ItemRequest {
                    target,
                    in_view: false,
                });
                state.revision += 1;
            }
        }
        state.attachment = Some(Attachment {
            controller: controller.clone(),
            source,
        });
    }

    /// Releases the scroll controller when its sliver goes away.
    pub fn detach(&self, source: &Weak<dyn ScrollItemSource>) {
        let Ok(mut state) = self.state.try_borrow_mut() else {
            return;
        };
        if state
            .attachment
            .as_ref()
            .is_some_and(|attachment| Weak::ptr_eq(&attachment.source, source))
        {
            state.attachment = None;
            state.deferred_offset = None;
            state.visible = 0..0;
            state.sparse_visible = None;
        }
    }

    /// The mounted list's scroll offset, read without subscribing.
    #[must_use]
    pub fn scroll_offset(&self) -> Option<f32> {
        let state = self.state.borrow();
        Some(state.attachment.as_ref()?.controller.diagnostic_pixels())
    }

    #[must_use]
    pub fn request(&self) -> Option<ItemRequest> {
        self.state.borrow().request
    }

    /// Ends the request that a finished layout has resolved.
    pub fn finish_request(&self) {
        {
            let mut state = self.state.borrow_mut();
            state.request = None;
            state.deferred_offset = None;
        }
        if let Some((controller, _)) = self.attached() {
            // The jump saved its estimate; save where the item really is.
            controller.persist_offset();
        }
    }

    /// Requests another layout for a bounded geometry computation that
    /// has not reached the target yet. Only used by addressed slivers.
    pub fn defer_request(&self, pixels: f32) {
        let mut state = self.state.borrow_mut();
        if state.request.is_some() {
            state.deferred_offset = Some(pixels);
            state.revision = state.revision.wrapping_add(1);
            incular_animation::scheduler::schedule_frame();
        }
    }

    /// Records the items on screen. Returns whether they changed; the caller
    /// then announces them once it holds no borrow of the sliver.
    #[must_use]
    pub fn record_visible(&self, visible: Range<usize>) -> bool {
        self.record_visible_details(visible, None)
    }

    /// The exact (sorted) indices, if they do not form a contiguous range.
    #[must_use]
    pub fn record_visible_details(
        &self,
        visible: Range<usize>,
        sparse: Option<Vec<usize>>,
    ) -> bool {
        let mut state = self.state.borrow_mut();
        let changed = state.visible != visible || state.sparse_visible != sparse;
        state.visible = visible;
        state.sparse_visible = sparse;
        changed
    }

    pub fn announce_visible(&self) {
        self.changes.notify();
    }
}

/// One `animate_to` in flight.
///
/// The destination is an estimate until its surroundings are measured, so a
/// tick covers the part of the *remaining* distance that the curve gives to
/// it. With a fixed destination this is the plain curve; with a moving one it
/// stays continuous and still ends on the item.
struct ItemDrive {
    items: Weak<RefCell<ItemState>>,
    changes: DependencySource,
    target: ItemTarget,
    duration: Duration,
    curve: Curve,
    progress: Cell<f32>,
    /// The length of the whole motion by the last estimate, for its velocity.
    distance: Cell<f32>,
}

impl ItemDrive {
    fn curve_at(&self, time: Duration) -> f32 {
        let fraction = time.as_secs_f32() / self.duration.as_secs_f32();
        self.curve.transform(fraction.clamp(0., 1.))
    }

    fn advance(&self, sample: ScrollDriveSample) -> ScrollDriveMove {
        let Some(state) = self.items.upgrade() else {
            return ScrollDriveMove::Stop;
        };
        let items = ItemScrollController {
            changes: self.changes.clone(),
            state,
        };
        let Some(destination) = items
            .attached()
            .and_then(|(_, source)| source.offset_for(self.target))
        else {
            return ScrollDriveMove::Stop;
        };
        let metrics = sample.metrics;
        let destination = destination.clamp(metrics.min_scroll_extent, metrics.max_scroll_extent);
        // The curve ends at exactly one, which only its last sample reaches
        // for good; an overshooting curve passes through it earlier.
        let progress = sample.position;
        let previous = self.progress.replace(progress);
        let remaining = 1. - previous;
        let distance = destination - metrics.pixels;
        if sample.finished {
            items.place(ItemRequest {
                target: self.target,
                in_view: true,
            });
            return ScrollDriveMove::FinishAt(destination);
        }
        if remaining.abs() < 1e-3 {
            return ScrollDriveMove::Continue(metrics.pixels);
        }
        self.distance.set(distance / remaining);
        // Passing an edge would end the drive, so an overshooting curve waits
        // there until it turns back.
        ScrollDriveMove::Continue(
            (metrics.pixels + distance * (progress - previous) / remaining)
                .clamp(metrics.min_scroll_extent, metrics.max_scroll_extent),
        )
    }
}

struct DriveClock(Rc<ItemDrive>);

impl Simulation for DriveClock {
    /// The covered fraction of the motion; `advance` turns it into pixels.
    fn position(&self, time: Duration) -> f32 {
        self.0.curve_at(time)
    }

    fn velocity(&self, time: Duration) -> f32 {
        const STEP: Duration = Duration::from_millis(1);
        let change = self.0.curve_at(time + STEP) - self.0.curve_at(time);
        change / STEP.as_secs_f32() * self.0.distance.get()
    }

    fn is_done(&self, time: Duration) -> bool {
        time >= self.0.duration
    }
}
