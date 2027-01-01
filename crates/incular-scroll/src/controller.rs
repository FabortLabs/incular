use std::{cell::RefCell, rc::Rc};

use incular_core::{RestorationKey, RestorationScope};

use crate::{
    animation_completion::{
        PendingScrollAnimation, ScrollAnimationCompletion, ScrollAnimationSignal, ScrollDriveMove,
        ScrollDriveMoveCallback, ScrollDriveRequest, ScrollDriveSample,
    },
    attachment::{AttachmentConflict, MetricAttachment, MetricOwner, StoredAttachment},
    ballistic::FlingSimulation,
    notifications::{ScrollNotificationListeners, ScrollNotificationType},
    physics::ScrollPhysics,
    restoration::{ScrollRestoration, persist_scroll_offset, restored_scroll_offset},
    scrollbar::ScrollbarStyle,
};

/// Flutter `PageMetrics` pad that centres pages when `viewportFraction` is
/// above one (`ScrollPosition._initialPageOffset`).
pub(crate) fn initial_page_pixel_offset(viewport: f32, viewport_fraction: f32) -> f32 {
    (viewport * (viewport_fraction - 1.) / 2.).max(0.)
}

/// Flutter `PageController` mapping from a page number to a pixel offset
/// (`_PagePosition.getPixelsFromPage`).
#[must_use]
pub fn pixels_for_page(page: f32, viewport: f32, viewport_fraction: f32) -> f32 {
    page * viewport * viewport_fraction + initial_page_pixel_offset(viewport, viewport_fraction)
}

/// Flutter `PageController` mapping from a pixel offset to a fractional page
/// (`_PagePosition.getPageFromPixels`). Returns zero for a degenerate page.
#[must_use]
pub fn page_for_pixels(pixels: f32, viewport: f32, viewport_fraction: f32) -> f32 {
    page_for_resized_viewport(pixels, viewport, viewport, viewport_fraction)
}

/// Flutter applies its new viewport dimension before decoding the old pixels.
/// The denominator still uses the previous extent, while the centering origin
/// already belongs to the new viewport.
pub(crate) fn page_for_resized_viewport(
    pixels: f32,
    old_viewport: f32,
    new_viewport: f32,
    viewport_fraction: f32,
) -> f32 {
    let extent = old_viewport * viewport_fraction;
    if extent.partial_cmp(&0.) != Some(std::cmp::Ordering::Greater) {
        return 0.;
    }
    let origin = initial_page_pixel_offset(new_viewport, viewport_fraction);
    let page = (pixels - origin).max(0.) / extent;
    let nearest = page.round();
    // Flutter normalizes floating-point noise at integral pages. The
    // sliver's f32 total can round before subtracting the viewport from
    // it, so even a clamped, fully settled page can be one pixel ULP
    // away from its canonical offset. Use the local numeric resolution,
    // not a fixed pixel tolerance that can hide genuine motion.
    let canonical = nearest * old_viewport * viewport_fraction + origin;
    if canonical.is_finite() && (canonical.next_down()..=canonical.next_up()).contains(&pixels) {
        nearest
    } else {
        page
    }
}

/// A starting position applied on the first extent publication, below any
/// explicit deferred jump and above nothing else.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum InitialOffset {
    /// Flutter `ScrollController.initialScrollOffset`.
    Pixels(f32),
    /// Flutter `PageController.initialPage`, resolved against the viewport.
    Page {
        page: f32,
        viewport_fraction: f32,
        priority: PageStartPriority,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum PageStartPriority {
    Configured,
    Saved,
    Explicit,
}

impl InitialOffset {
    pub(crate) fn resolve(self, viewport: f32) -> f32 {
        match self {
            Self::Pixels(offset) => offset,
            Self::Page {
                page,
                viewport_fraction,
                ..
            } => pixels_for_page(page, viewport, viewport_fraction),
        }
    }
}

/// A request to move a scroll position along a curve, made by
/// [`ScrollController::animate_to`] and started by the viewport that owns
/// the controller on its next frame.
#[derive(Clone, Debug, PartialEq)]
pub struct ScrollAnimation {
    /// The offset to reach, in logical pixels.
    pub target: f32,
    /// How long the motion takes.
    pub duration: std::time::Duration,
    /// The easing of the motion.
    pub curve: incular_animation::Curve,
}

type ViewportLifecycleCallback = Rc<dyn Fn(&ScrollController)>;

#[derive(Clone, Default)]
struct ViewportLifecycle {
    on_attach: Option<ViewportLifecycleCallback>,
    on_detach: Option<ViewportLifecycleCallback>,
}

/// Failure to perform an operation that requires a live scroll viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ScrollControllerError {
    /// No scroll view owns this controller, even if headless metrics exist.
    #[error("ScrollController not attached to any scroll views.")]
    NoAttachedPosition,
    /// A group read is ambiguous while more than one position is live.
    #[error("ScrollController attached to multiple scroll views.")]
    MultipleAttachedPositions,
}

/// A fixed logical position for a raw viewport (Flutter `ViewportOffset.fixed`).
///
/// Viewport dimensions do not clamp fixed pixels. User or programmatic
/// scrolling cannot move this position; only a layout correction may change it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewportOffset(ScrollController);

impl ViewportOffset {
    #[must_use]
    pub fn zero() -> Self {
        Self::fixed(0.)
    }

    #[must_use]
    pub fn fixed(pixels: f32) -> Self {
        assert!(pixels.is_finite(), "fixed viewport pixels must be finite");
        let controller = ScrollController::new();
        {
            let mut state = controller.state.borrow_mut();
            state.fixed_viewport_offset = true;
            state.offset = pixels;
            state.keep_scroll_offset = false;
        }
        Self(controller)
    }

    #[must_use]
    pub fn pixels(&self) -> f32 {
        self.0.offset()
    }

    #[must_use]
    pub const fn has_pixels(&self) -> bool {
        true
    }

    #[must_use]
    pub const fn allow_implicit_scrolling(&self) -> bool {
        false
    }

    /// Attempts to jump a fixed position. Always returns false.
    pub const fn jump_to(&self, _pixels: f32) -> bool {
        false
    }

    /// A fixed position does not start an animation.
    pub fn animate_to(
        &self,
        _pixels: f32,
        _duration: std::time::Duration,
        _curve: incular_animation::Curve,
    ) -> ScrollAnimationCompletion {
        ScrollAnimationCompletion::ready()
    }

    /// Applies an in-layout correction without dispatching scroll events.
    pub fn correct_by(&self, delta: f32) -> bool {
        self.0.apply_layout_correction_by(delta)
    }

    /// Provides the retained viewport with its existing position machinery.
    #[doc(hidden)]
    #[must_use]
    pub fn into_controller(self) -> ScrollController {
        self.0
    }
}

impl Default for ViewportOffset {
    fn default() -> Self {
        Self::zero()
    }
}

/// Cloneable state for a logical vertical scroll position.
#[derive(Clone)]
pub struct ScrollController {
    pub(crate) changes: incular_core::reactivity::DependencySource,
    pub(crate) state: Rc<RefCell<ScrollState>>,
    lifecycle: Option<Rc<ViewportLifecycle>>,
}
impl std::fmt::Debug for ScrollController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScrollController")
            .field("offset", &self.offset())
            .field("max_offset", &self.max_offset())
            .finish()
    }
}
impl PartialEq for ScrollController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.state, &other.state)
    }
}

impl Eq for ScrollController {}

impl std::hash::Hash for ScrollController {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::hash::Hash::hash(&Rc::as_ptr(&self.state), state);
    }
}

impl std::fmt::Display for ScrollController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use std::hash::BuildHasher;
        let id = std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default()
            .hash_one(self)
            & 0xfffff;
        if self.has_clients() {
            write!(
                f,
                "ScrollController#{id:05x}(offset: {}, maxOffset: {})",
                self.offset(),
                self.max_offset()
            )
        } else {
            write!(f, "ScrollController#{id:05x}(no clients)")
        }
    }
}

impl Default for ScrollController {
    fn default() -> Self {
        // Matches Flutter's `RawScrollbar.thumbVisibility == null` (hidden by
        // default), so the thumb is hover/drag revealed. Callers opt into an
        // always-visible thumb explicitly.
        let state = ScrollState {
            scrollbar_thumb_visibility: false,
            keep_scroll_offset: true,
            #[cfg(debug_assertions)]
            _allocation: Some(incular_core::memory::allocations::ObjectLifetime::new(
                "widgets",
                "ScrollController",
            )),
            ..ScrollState::default()
        };
        Self::from_shared_position(
            Rc::new(RefCell::new(state)),
            incular_core::reactivity::DependencySource::default(),
        )
    }
}

#[derive(Clone)]
pub(crate) struct FixedExtentStart {
    item: i128,
    fallback_extent: Option<f32>,
    mounted_extent: Option<(u64, f32)>,
    /// The outer option is unset until the first publication. The inner
    /// optional ID distinguishes a headless position from a mounted one.
    applied_to: Option<Option<u64>>,
}

impl FixedExtentStart {
    pub(crate) fn take_position(
        &mut self,
        attachment: Option<u64>,
        extent: Option<f32>,
    ) -> Option<f32> {
        self.mounted_extent = attachment.zip(extent);
        let extent = extent.or(self.fallback_extent)?;
        if self.applied_to == Some(attachment) {
            return None;
        }
        self.applied_to = Some(attachment);
        Some(self.item as f32 * extent)
    }
}

#[derive(Default)]
pub(crate) struct ScrollState {
    pub(crate) offset: f32,
    pub(crate) fixed_viewport_offset: bool,
    /// The smallest in-range offset: zero, or negative for a viewport with
    /// content before its center (Flutter `minScrollExtent`).
    pub(crate) min_offset: f32,
    pub(crate) max_offset: f32,
    pub(crate) open_leading_extent: bool,
    pub(crate) open_trailing_extent: bool,
    pub(crate) content_extent: f32,
    pub(crate) viewport_extent: f32,
    /// The retained visual contract for an overlay scrollbar attached to this
    /// position. Keeping it with the shared controller means a themed
    /// scrollbar and the viewport always observe the same scroll state.
    pub(crate) scrollbar_style: ScrollbarStyle,
    pub(crate) scrollbar_thumb_visibility: bool,
    pub(crate) revision: u64,
    /// Authoritative metric owner: the live attachment driving geometry,
    /// if any. Plain data by design — widget element types must not leak
    /// into this crate. The attachment identity decides release; the
    /// recorded tree only names the owner in conflict reports. Clones,
    /// scrollbar readers, and coordination handles never touch it. No
    /// global registry: one slot per controller.
    pub(crate) metric_attachment: Option<StoredAttachment>,
    /// An external host explicitly published geometry without a widget lease.
    pub(crate) externally_published_metrics: bool,
    /// A later high-level scroll view creates a new position rather than
    /// inheriting pixels from a released lease.
    mounted_position_before: bool,
    pub(crate) restoration: Option<ScrollRestoration>,
    pub(crate) pending_restored_offset: Option<f32>,
    pub(crate) pending_jump_offset: Option<f32>,
    /// Starting position applied on the first viewport publication.
    pub(crate) pending_initial_offset: Option<InitialOffset>,
    /// The controller's configured startup pixels, independent of a view's
    /// restoration, a one-shot override, or pixels from a previous lease.
    configured_initial_scroll_offset: Option<f32>,
    /// A mounted list owns its staged startup pixels while waiting for
    /// usable dimensions. A different viewport must not inherit them.
    startup_pixel_owner: Option<u64>,
    /// A mounted PageView preserves its logical page when no pixel mapping
    /// exists because the viewport extent is zero.
    pub(crate) cached_zero_page: Option<f32>,
    /// A fixed-item controller's default applies to each new position.
    pub(crate) fixed_extent_start: Option<Box<FixedExtentStart>>,

    /// Set when a jump left the position beyond an extent of an attached
    /// viewport: the viewport springs it back on its next frame (Flutter's
    /// `goBallistic(0)` after `jumpTo`).
    pub(crate) pending_settle: bool,
    /// The idle PageView just enabled snapping; settle with its newly
    /// published viewport-based page geometry.
    pub(crate) pending_idle_snap: bool,
    /// Set while a position beyond an extent is springing back, so unchanged
    /// republications keep it until it re-enters the range.
    pub(crate) springing_back: bool,
    /// The physics the attached viewport last published, used to build the
    /// spring back into range.
    pub(crate) last_physics: Option<ScrollPhysics>,
    /// The latest [`ScrollController::animate_to`] not yet taken by the
    /// viewport that drives this controller.
    pub(crate) pending_animation: Option<PendingScrollAnimation>,
    pub(crate) notification_listeners: RefCell<Option<ScrollNotificationListeners>>,
    pub(crate) position_changes: Option<incular_core::ChangeNotifier>,
    /// The drag driving the current update, for notifications.
    pub(crate) drag_position: Option<incular_core::Offset>,
    pub(crate) drag_update_details: Option<(u64, crate::ScrollDragDetails)>,
    pub(crate) next_notification_listener: u64,
    pub(crate) notification_context: Option<(incular_config::Axis, bool)>,
    pub(crate) activity_active: bool,
    pub(crate) activity_has_drag_contact: bool,
    #[cfg(debug_assertions)]
    pub(crate) drag_allocation: Option<incular_core::memory::allocations::ObjectLifetime>,
    pub(crate) activity_is_driven: bool,
    pub(crate) activity_end_depth: usize,
    /// Irreversibly cleared for this drag once pixels leave the range.
    pub(crate) activity_drag_blocks_children: bool,
    pub(crate) interrupted_drag_generation: Option<u64>,
    pub(crate) wheel_scrolling_depth: usize,
    pub(crate) activity_changes: Option<incular_core::ChangeNotifier>,
    /// Last offset direction emitted by accepted user input, held through a drag
    /// and its
    /// ballistic continuation. Zero means idle.
    pub(crate) activity_user_direction: i8,
    /// Direction of the wheel commit at this position revision. Its activity
    /// can end synchronously before a retained viewport observes the change.
    pub(crate) wheel_layout_direction: Option<(u64, i8)>,
    /// Latest activity generation. Bumped on every bracket start and
    /// every takeover; tokens compare against it to prove currency.
    pub(crate) activity_generation: u64,
    pub(crate) drag_motion: Option<crate::activity::ScrollDragMotion>,
    /// Flutter `ScrollActivity.velocity` of the activity that set it,
    /// tagged with that activity's generation so it lapses when the
    /// bracket closes or another activity takes over.
    pub(crate) activity_velocity: Option<(u64, f32)>,
    /// Flutter `ScrollPosition._impliedVelocity`: the distance of the last
    /// jump, cleared after the frame that follows it.
    pub(crate) implied_velocity: f32,
    /// Whether a post-frame callback will clear `implied_velocity`.
    pub(crate) implied_velocity_reset_scheduled: bool,
    /// Flutter `ScrollController.keepScrollOffset`.
    pub(crate) keep_scroll_offset: bool,
    /// Takes over user drags and the ballistic after them (Flutter custom
    /// `ScrollPosition`s such as `NestedScrollView` and
    /// `DraggableScrollableSheet` positions).
    pub(crate) drive_delegate: Option<Rc<dyn crate::coordinator::ScrollDriveDelegate>>,
    /// The `NestedScrollView` this controller is the outer position of.
    pub(crate) nested_outer: Option<crate::coordinator::NestedScrollViewCoordinator>,
    /// The scoped primary body membership of this attached position.
    pub(crate) nested_body: Option<crate::coordinator::NestedScrollViewCoordinator>,
    /// Whether the viewport can inherit a surrounding nested primary scope.
    pub(crate) nested_primary: bool,
    /// A ballistic velocity handed to this position by a delegate, started
    /// by the owning viewport on its next frame.
    pub(crate) pending_ballistic: Option<(f32, crate::physics::ScrollPhysics)>,
    #[cfg(debug_assertions)]
    pub(crate) _allocation: Option<incular_core::memory::allocations::ObjectLifetime>,
}

impl ScrollState {
    pub(crate) fn effective_activity_velocity(&self) -> f32 {
        match self.activity_velocity {
            Some((generation, velocity))
                if self.activity_active && generation == self.activity_generation =>
            {
                velocity
            }
            _ => 0.,
        }
    }

    pub(crate) fn retire_startup_pixels(&mut self, attachment: u64) {
        if self.startup_pixel_owner != Some(attachment) {
            return;
        }
        self.startup_pixel_owner = None;
        if matches!(self.pending_initial_offset, Some(InitialOffset::Pixels(_))) {
            self.pending_initial_offset = self
                .configured_initial_scroll_offset
                .map(InitialOffset::Pixels);
        }
    }

    /// A mounted Flutter-style viewport persists a drag or drive only at
    /// its End edge. Ordinary explicit controller bindings still write
    /// each in-range position, as before.
    pub(crate) fn restoration_for_motion(&mut self) -> Option<ScrollRestoration> {
        let restoration = self.restoration.as_mut()?;
        if restoration.viewport && self.activity_active {
            restoration.dirty = true;
            None
        } else {
            let mut snapshot = restoration.clone();
            snapshot.viewport_extent = self.viewport_extent;
            Some(snapshot)
        }
    }
}

impl ScrollState {
    pub(crate) fn queue_idle_snap(&mut self, physics: ScrollPhysics) -> bool {
        if matches!(
            physics.snap,
            crate::physics::SnapPhysics::PageViewport
                | crate::physics::SnapPhysics::FixedExtent { .. }
        ) && self.metric_attachment.is_some()
            && self.viewport_extent > 0.
            && !self.activity_active
            && self.pending_animation.is_none()
            && !self.pending_settle
            && self.offset > self.min_offset
            && self.offset < self.max_offset
            && physics.snap_target_for_extent(
                self.offset,
                0.,
                self.min_offset,
                self.max_offset,
                self.viewport_extent,
            ) != self.offset
        {
            self.pending_idle_snap = true;
            true
        } else {
            false
        }
    }
}

impl ScrollController {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// Creates a scroll controller that restores its position, if present.
    ///
    /// The saved logical offset is applied after the first layout establishes
    /// content bounds. The widgets crate's `PageController` alias gains the
    /// same opt-in behavior.
    #[must_use]
    pub fn restored(scope: RestorationScope, key: RestorationKey) -> Self {
        let controller = Self::new();
        controller.bind_restoration(scope, key);
        controller
    }
    /// Opts an external position handle into a nested primary scope.
    /// Ordinary explicit handles stay independent; built-in scroll views
    /// automatically opt in their implicit vertical positions.
    #[must_use]
    pub fn with_nested_scope_participation(self, participate: bool) -> Self {
        self.state.borrow_mut().nested_primary = participate;
        self
    }

    #[doc(hidden)]
    #[must_use]
    pub fn participates_in_nested_scope(&self) -> bool {
        self.state.borrow().nested_primary
    }

    /// Flutter `keepScrollOffset` (default true): whether a scroll view with a
    /// `PageStorageKey` saves this position into the nearest `PageStorage`
    /// when scrolling ends and restores it when the view is rebuilt.
    #[must_use]
    pub fn with_keep_scroll_offset(self, keep: bool) -> Self {
        self.state.borrow_mut().keep_scroll_offset = keep;
        self
    }

    #[must_use]
    pub fn keep_scroll_offset(&self) -> bool {
        self.state.borrow().keep_scroll_offset
    }

    /// Flutter `ScrollController.initialScrollOffset`: the position the
    /// controller starts at. It is applied on the first publication of a
    /// viewport's extents. Mounted wheel views paint an out-of-range
    /// startup offset before their boundary spring restores the range.
    /// Other positions clamp to their extents. A saved restoration value
    /// takes precedence, as Flutter's `PageStorage` restoration does.
    #[must_use]
    pub fn with_initial_scroll_offset(self, offset: f32) -> Self {
        if offset.is_finite() {
            let mut state = self.state.borrow_mut();
            state.configured_initial_scroll_offset = Some(offset);
            state.pending_initial_offset = Some(InitialOffset::Pixels(offset));
        }
        self
    }

    /// Configures this position's first logical offset, replacing any
    /// earlier initial value. PageStorage uses this before first layout.
    #[doc(hidden)]
    pub fn configure_initial_scroll_offset(&self, offset: f32) {
        if offset.is_finite() {
            self.state.borrow_mut().pending_initial_offset = Some(InitialOffset::Pixels(offset));
        }
    }

    /// The explicit initial pixels, before the first viewport metrics apply them.
    #[doc(hidden)]
    #[must_use]
    pub fn pending_initial_pixel_offset(&self) -> Option<f32> {
        match self.state.borrow().pending_initial_offset {
            Some(InitialOffset::Pixels(pixels)) => Some(pixels),
            _ => None,
        }
    }

    /// Configures a starting item for each newly attached fixed-extent view.
    /// The actual viewport extent per item takes precedence over a fallback.
    #[doc(hidden)]
    #[must_use]
    pub fn with_fixed_initial_item(self, item: usize, fallback_extent: Option<f32>) -> Self {
        self.with_fixed_initial_item_value(item as i128, fallback_extent)
    }

    /// Configures a signed initial item without changing the unsigned wheel API.
    #[doc(hidden)]
    #[must_use]
    pub fn with_signed_fixed_initial_item(self, item: i64, fallback_extent: Option<f32>) -> Self {
        self.with_fixed_initial_item_value(i128::from(item), fallback_extent)
    }

    fn with_fixed_initial_item_value(self, item: i128, fallback_extent: Option<f32>) -> Self {
        self.state.borrow_mut().fixed_extent_start = Some(Box::new(FixedExtentStart {
            item,
            fallback_extent: fallback_extent.filter(|extent| extent.is_finite() && *extent > 0.),
            mounted_extent: None,
            applied_to: None,
        }));
        self
    }

    /// Initial fixed item used by an unsigned wheel's selection policy.
    #[doc(hidden)]
    #[must_use]
    pub fn fixed_initial_item(&self) -> Option<usize> {
        usize::try_from(self.fixed_initial_item_value()?).ok()
    }

    /// Initial fixed item used by a signed wheel's selection policy.
    #[doc(hidden)]
    #[must_use]
    pub fn signed_fixed_initial_item(&self) -> Option<i64> {
        i64::try_from(self.fixed_initial_item_value()?).ok()
    }

    fn fixed_initial_item_value(&self) -> Option<i128> {
        self.state
            .borrow()
            .fixed_extent_start
            .as_ref()
            .map(|start| start.item)
    }

    /// The item extent published by the current fixed-extent attachment.
    /// A stale extent from a previous attachment cannot drive a request.
    #[doc(hidden)]
    #[must_use]
    pub fn attached_fixed_item_extent(&self) -> Option<f32> {
        let state = self.state.borrow();
        let current = state.metric_attachment.as_ref()?.id;
        let (owner, extent) = state.fixed_extent_start.as_ref()?.mounted_extent?;
        (owner == current).then_some(extent)
    }

    /// The signed item nearest the center of an attached fixed-extent wheel.
    /// Returns `None` until the owner publishes its measured item extent.
    #[must_use]
    pub fn signed_fixed_selected_item(&self) -> Option<i64> {
        let extent = self.attached_fixed_item_extent()?;
        let state = self.state.borrow();
        let pixels = state.offset.clamp(state.min_offset, state.max_offset);
        Some((f64::from(pixels) / f64::from(extent)).round() as i64)
    }

    /// Defers an explicit page request until a non-zero viewport can
    /// translate it to pixels. It takes precedence over the initial page
    /// and a saved PageStorage position.
    pub fn defer_page(&self, page: f32, viewport_fraction: f32) -> bool {
        self.set_starting_page(page, viewport_fraction, PageStartPriority::Explicit)
    }

    #[doc(hidden)]
    pub fn configure_initial_page(&self, page: f32, viewport_fraction: f32) -> bool {
        self.set_starting_page(page, viewport_fraction, PageStartPriority::Configured)
    }

    #[doc(hidden)]
    pub fn restore_page_from_storage(&self, page: f32, viewport_fraction: f32) -> bool {
        self.set_starting_page(page, viewport_fraction, PageStartPriority::Saved)
    }

    fn set_starting_page(
        &self,
        page: f32,
        viewport_fraction: f32,
        priority: PageStartPriority,
    ) -> bool {
        if !(page.is_finite() && viewport_fraction.is_finite() && viewport_fraction > 0.) {
            return false;
        }
        {
            let mut state = self.state.borrow_mut();
            if matches!(state.pending_initial_offset, Some(InitialOffset::Page { priority: current, .. }) if current > priority)
            {
                return false;
            }
            if state.cached_zero_page.is_some() {
                state.cached_zero_page = Some(page);
            }
            state.pending_initial_offset = Some(InitialOffset::Page {
                page,
                viewport_fraction,
                priority,
            });
        }
        self.changes.notify();
        true
    }

    /// Binds this controller's logical offset to a stable restoration value.
    ///
    /// Binding a second scope replaces the previous binding. No value is
    /// written until a position actually changes, so defaults remain defaults
    /// when an application never scrolls the viewport.
    pub fn bind_restoration(&self, scope: RestorationScope, key: RestorationKey) {
        self.bind_restoration_with_kind(scope, key, false, None);
    }

    /// View restoration saves user activity at scroll end, unlike the
    /// lower-level controller binding used by Incular applications.
    #[doc(hidden)]
    pub fn bind_viewport_restoration(
        &self,
        scope: RestorationScope,
        key: RestorationKey,
        page_fraction: Option<f32>,
    ) {
        self.bind_restoration_with_kind(scope, key, true, page_fraction);
    }

    fn bind_restoration_with_kind(
        &self,
        scope: RestorationScope,
        key: RestorationKey,
        viewport: bool,
        page_fraction: Option<f32>,
    ) {
        let stored = scope.get_json(&key);
        let pending_restored_offset = match stored {
            None => None,
            Some(value) => match restored_scroll_offset(value, viewport && page_fraction.is_none())
            {
                Some(offset) => Some(offset),
                None => {
                    scope.note_restoration_outcome(0, 1);
                    None
                }
            },
        };
        let mut state = self.state.borrow_mut();
        state.restoration = Some(ScrollRestoration {
            scope,
            key,
            viewport,
            dirty: false,
            page_fraction,
            viewport_extent: state.viewport_extent,
        });
        state.pending_restored_offset = pending_restored_offset;
    }
    /// Whether the next viewport measurement needs to apply a saved offset.
    #[doc(hidden)]
    #[must_use]
    pub fn has_pending_restored_offset(&self) -> bool {
        self.state.borrow().pending_restored_offset.is_some()
    }

    /// Stops persisting subsequent position changes without removing the
    /// already-stored restoration value.
    pub fn unbind_restoration(&self) {
        let mut state = self.state.borrow_mut();
        state.restoration = None;
        state.pending_restored_offset = None;
    }
    /// Clears a binding only if this scope and key still own it.
    #[doc(hidden)]
    pub fn unbind_restoration_if(&self, scope: &RestorationScope, key: &RestorationKey) {
        let mut state = self.state.borrow_mut();
        if state
            .restoration
            .as_ref()
            .is_some_and(|binding| &binding.key == key && binding.scope.same_location(scope))
        {
            state.restoration = None;
            state.pending_restored_offset = None;
        }
    }

    #[must_use]
    pub fn offset(&self) -> f32 {
        self.changes.track();
        self.state.borrow().offset
    }

    /// Reads retained pixels for inspection without subscribing the caller.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_pixels(&self) -> f32 {
        self.state.borrow().offset
    }

    /// Whether this is a fixed position supplied to a raw viewport.
    #[doc(hidden)]
    #[must_use]
    pub fn is_fixed_viewport_offset(&self) -> bool {
        self.state.borrow().fixed_viewport_offset
    }
    /// The smallest in-range offset (Flutter `minScrollExtent`): zero unless
    /// the viewport lays out content before its center sliver.
    #[must_use]
    pub fn min_offset(&self) -> f32 {
        self.changes.track();
        self.state.borrow().min_offset
    }
    /// Upper operational bound for pixel offsets. Use
    /// [`Self::metrics`] for the reported end of a lazy viewport.
    #[must_use]
    pub fn max_offset(&self) -> f32 {
        self.changes.track();
        self.state.borrow().max_offset
    }
    #[must_use]
    pub fn content_extent(&self) -> f32 {
        self.changes.track();
        self.state.borrow().content_extent
    }
    #[must_use]
    pub fn viewport_extent(&self) -> f32 {
        self.changes.track();
        self.state.borrow().viewport_extent
    }

    /// The boundary policy last published by the attached scroll position.
    #[doc(hidden)]
    #[must_use]
    pub fn attached_physics(&self) -> ScrollPhysics {
        self.state.borrow().last_physics.unwrap_or_default()
    }

    /// Reads the actual mounted page geometry. A detached PageView has no
    /// position, even though its generic ScrollController keeps raw metrics.
    /// Headless metric publications still use the caller's configured
    /// fraction.
    #[doc(hidden)]
    #[must_use]
    pub fn page_for_controller(&self, fallback_fraction: f32) -> Option<f32> {
        self.changes.track();
        let state = self.state.borrow();
        if state
            .metric_attachment
            .is_some_and(|live| live.pending_page_dimensions)
        {
            return None;
        }
        let fraction = match state
            .last_physics
            .and_then(ScrollPhysics::page_geometry_fraction)
        {
            Some(fraction) => {
                state.metric_attachment?;
                fraction
            }
            None => fallback_fraction,
        };
        logical_page(&state, fraction)
    }

    /// The current logical page of a mounted PageView position, even if its
    /// snapping physics are disabled.
    #[doc(hidden)]
    #[must_use]
    pub fn page_for_handoff(&self) -> Option<f32> {
        let state = self.state.borrow();
        if state.metric_attachment?.pending_page_dimensions {
            return None;
        }
        let fraction = state.last_physics?.page_geometry_fraction()?;
        logical_page(&state, fraction)
    }
}

fn logical_page(state: &ScrollState, fraction: f32) -> Option<f32> {
    if state.viewport_extent == 0. {
        return state.cached_zero_page;
    }
    (state.viewport_extent > 0.).then(|| {
        page_for_pixels(
            state.offset.clamp(state.min_offset, state.max_offset),
            state.viewport_extent,
            fraction,
        )
    })
}

impl ScrollController {
    /// Monotonic state revision for retained viewports. Layout owners use this
    /// to refresh sliver cache windows and pinned placements without requiring
    /// the application to rebuild its widget description.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.state.borrow().revision
    }
}

impl ScrollController {
    /// Clears an open activity without notifying scroll listeners, for tree
    /// disposal: listeners belong to torn-down context by then, and
    /// notifying from `Drop` would risk panics during unwinding. The next
    /// `begin_activity` starts fresh instead of bricking on a stuck flag.
    /// Framework-internal.
    #[doc(hidden)]
    pub fn abort_activity(&self) -> bool {
        let mut state = self.state.borrow_mut();
        if !state.activity_active {
            return false;
        }
        state.activity_active = false;
        state.activity_user_direction = 0;
        #[cfg(debug_assertions)]
        let drag = state.drag_allocation.take();
        drop(state);
        #[cfg(debug_assertions)]
        drop(drag);
        true
    }

    /// Creates a position-only coordination handle, without mount callbacks.
    pub(crate) fn from_shared_position(
        state: Rc<RefCell<ScrollState>>,
        changes: incular_core::reactivity::DependencySource,
    ) -> Self {
        Self {
            state,
            changes,
            lifecycle: None,
        }
    }

    /// Registers the callback invoked when a viewport attaches to this handle.
    /// Configure before mounting the view. Content extents for a fresh
    /// position may not be available yet.
    #[must_use]
    pub fn with_on_attach(mut self, callback: impl Fn(&Self) + 'static) -> Self {
        Rc::make_mut(self.lifecycle.get_or_insert_with(Rc::default)).on_attach =
            Some(Rc::new(callback));
        self
    }

    /// Registers the callback invoked just before a mounted viewport
    /// detaches, while its controller still exposes the position.
    /// Configure before mounting the view. Silent destruction of a widget
    /// tree does not invoke application callbacks.
    #[must_use]
    pub fn with_on_detach(mut self, callback: impl Fn(&Self) + 'static) -> Self {
        Rc::make_mut(self.lifecycle.get_or_insert_with(Rc::default)).on_detach =
            Some(Rc::new(callback));
        self
    }

    /// Starts another PageView position with the same static configuration.
    /// It does not share metrics, pending motions, or restoration state.
    #[doc(hidden)]
    #[must_use]
    pub fn fork_page_position(&self) -> Self {
        let source = self.state.borrow();
        let mut position = Self::new();
        position.lifecycle = self.lifecycle.clone();
        {
            let mut state = position.state.borrow_mut();
            state.keep_scroll_offset = source.keep_scroll_offset;
            state.scrollbar_style = source.scrollbar_style;
            state.scrollbar_thumb_visibility = source.scrollbar_thumb_visibility;
        }
        position
    }

    /// Whether a live viewport currently uses this controller.
    #[must_use]
    pub fn has_clients(&self) -> bool {
        self.state.borrow().metric_attachment.is_some()
    }

    /// Verifies that this controller has a live position. In Incular the
    /// controller is also the position handle; headless metrics do not make
    /// it an attached position.
    pub fn try_position(&self) -> Result<&Self, ScrollControllerError> {
        self.has_clients()
            .then_some(self)
            .ok_or(ScrollControllerError::NoAttachedPosition)
    }

    /// Reads the current offset only while a viewport is attached.
    pub fn try_offset(&self) -> Result<f32, ScrollControllerError> {
        Ok(self.try_position()?.offset())
    }

    /// Whether the current position exposes its measured content dimensions.
    ///
    /// A fresh attachment is not ready until it publishes geometry. A
    /// measured zero scroll range is ready and differs from no dimensions.
    #[must_use]
    pub fn has_content_dimensions(&self) -> bool {
        let state = self.state.borrow();
        let measured = state
            .metric_attachment
            .map_or(state.externally_published_metrics, |live| {
                live.viewport_published && !live.pending_page_dimensions
            });
        if !measured {
            return false;
        }
        let delegate = state.drive_delegate.clone();
        drop(state);
        delegate.is_none_or(|delegate| delegate.exposes_content_dimensions())
    }

    /// Whether a scrollbar has a current position source. Unlike
    /// `has_clients`, this also accepts explicitly published host geometry.
    #[doc(hidden)]
    #[must_use]
    pub fn has_scrollbar_position(&self) -> bool {
        let state = self.state.borrow();
        state.metric_attachment.is_some() || state.externally_published_metrics
    }

    /// Whether the active metric writer is a PageView rather than a
    /// different scrollable reusing this underlying controller.
    #[doc(hidden)]
    #[must_use]
    pub fn has_page_client(&self) -> bool {
        self.state
            .borrow()
            .metric_attachment
            .is_some_and(|attachment| attachment.page_view)
    }

    /// The live PageView's usable viewport extent. Fresh and zero-sized
    /// positions defer page commands instead of using an older viewport.
    #[doc(hidden)]
    #[must_use]
    pub fn live_page_viewport_extent(&self) -> Option<f32> {
        let state = self.state.borrow();
        state
            .metric_attachment
            .filter(|attachment| attachment.page_view && attachment.viewport_published)
            .map(|_| state.viewport_extent)
            .filter(|extent| *extent > 0.0)
    }

    pub(crate) fn notify_viewport_lifecycle(&self, attached: bool) {
        if let Some(lifecycle) = &self.lifecycle {
            let callback = if attached {
                &lifecycle.on_attach
            } else {
                &lifecycle.on_detach
            };
            if let Some(callback) = callback {
                callback(self);
            }
        }
    }

    /// Attaches `owner` as the controller's metric driver, failing when
    /// another attachment is live. An occupied controller rejects every
    /// newcomer — there is no re-acquire and no overwrite — so geometry
    /// always has exactly one writer. The returned handle is the only
    /// key that releases; keep it for the attachment's lifetime.
    /// Framework-internal: viewport layouts call this through their
    /// tree's lease map, never directly per frame.
    #[doc(hidden)]
    pub fn try_attach(&self, owner: MetricOwner) -> Result<MetricAttachment, AttachmentConflict> {
        self.try_attach_viewport(owner, false)
    }

    /// Claims a viewport. For a fresh page position, metrics used to pick the
    /// first children are provisional until those children have been laid out.
    #[doc(hidden)]
    pub fn try_attach_viewport(
        &self,
        owner: MetricOwner,
        pending_page_dimensions: bool,
    ) -> Result<MetricAttachment, AttachmentConflict> {
        self.try_attach_position(owner, pending_page_dimensions.then_some(true))
    }

    /// Claims a regular viewport, or a PageView with the given pending
    /// content-dimensions flag. A page handoff can already know its page
    /// without having published the replacement viewport's geometry.
    #[doc(hidden)]
    pub fn try_attach_position(
        &self,
        owner: MetricOwner,
        page_position: Option<bool>,
    ) -> Result<MetricAttachment, AttachmentConflict> {
        self.try_claim_position(owner, page_position, false)
    }

    /// Claims a newly created scroll view position, reapplying the startup
    /// offset instead of reusing the previous view's released pixels.
    #[doc(hidden)]
    pub fn try_attach_fresh_scroll_position(
        &self,
        owner: MetricOwner,
    ) -> Result<MetricAttachment, AttachmentConflict> {
        self.try_claim_position(owner, None, true)
    }

    fn try_claim_position(
        &self,
        owner: MetricOwner,
        page_position: Option<bool>,
        fresh_scroll_position: bool,
    ) -> Result<MetricAttachment, AttachmentConflict> {
        let mut state = self.state.borrow_mut();
        if let Some(live) = state.metric_attachment {
            return Err(AttachmentConflict::for_owner(live));
        }
        if fresh_scroll_position && state.mounted_position_before {
            // Initial layout starts from the leading edge. Publication will
            // apply the request, giving restoration and explicit overrides
            // their usual precedence over the configured startup position.
            if state.offset != 0. {
                state.offset = 0.;
                state.revision += 1;
            }
            if state.pending_initial_offset.is_none() {
                state.pending_initial_offset = state
                    .configured_initial_scroll_offset
                    .map(InitialOffset::Pixels);
            }
        }
        state.mounted_position_before = true;
        let stored = StoredAttachment::mint(owner.tree(), page_position);
        state.startup_pixel_owner = fresh_scroll_position.then_some(stored.id);
        state.metric_attachment = Some(stored);
        state.externally_published_metrics = false;
        Ok(MetricAttachment::new(self.clone(), stored))
    }

    /// Returns the widget-tree id currently owning metric publication,
    /// if any. Diagnostic only: naming the owner grants no power to
    /// release it. Framework-internal.
    #[doc(hidden)]
    #[must_use]
    pub fn metric_owner(&self) -> Option<u64> {
        self.state.borrow().metric_attachment.map(|live| live.tree)
    }

    /// The identity of the attached scroll position, Flutter's
    /// `ScrollController.position`, or `None` while detached. A newly
    /// attached viewport gets a new identity, and so does replacing the
    /// view's physics with a policy that
    /// [should update](crate::ScrollPhysics::should_update) the position:
    /// like Flutter, the new position keeps the old one's pixels, extents
    /// and running activity.
    #[must_use]
    pub fn position_id(&self) -> Option<u64> {
        self.state
            .borrow()
            .metric_attachment
            .map(|live| live.position)
    }

    /// Returns the live attachment's identity, if any. Diagnostic only:
    /// trees match this against their leases to report which viewport
    /// owns the controller. Framework-internal.
    #[doc(hidden)]
    #[must_use]
    pub fn attachment_id(&self) -> Option<u64> {
        self.state.borrow().metric_attachment.map(|live| live.id)
    }
}

impl ScrollController {
    /// Applies a sliver viewport's in-layout correction before its new
    /// content extents are known. This is Flutter's `ViewportOffset.correctBy`:
    /// it neither clamps against stale metrics nor sends a scroll event.
    #[doc(hidden)]
    pub fn apply_layout_correction_by(&self, delta: f32) -> bool {
        if !delta.is_finite() {
            return false;
        }
        let mut state = self.state.borrow_mut();
        let offset = state.offset + delta;
        if !offset.is_finite() || offset == state.offset {
            return false;
        }
        state.offset = offset;
        state.pending_restored_offset = None;
        state.revision += 1;
        true
    }

    /// Starts idle recovery after a viewport has accepted a layout correction
    /// and published its final dimensions. Trial offsets must not schedule motion.
    #[doc(hidden)]
    pub fn settle_after_layout_correction(&self) {
        let scheduled = {
            let mut state = self.state.borrow_mut();
            if state.fixed_viewport_offset
                || state.metric_attachment.is_none()
                || state.activity_active
                || state.pending_animation.is_some()
                || state.pending_ballistic.is_some()
                || state.pending_settle
                || (state.min_offset..=state.max_offset).contains(&state.offset)
            {
                false
            } else {
                state.pending_settle = true;
                state.springing_back = true;
                true
            }
        };
        if scheduled {
            self.changes.notify();
        }
    }

    /// Flutter `ScrollPosition.jumpTo`: moves the offset without animation.
    ///
    /// When the position changes outside an open activity bracket, one
    /// `Start`, `Update` and `End` follow, as Flutter's `jumpTo` dispatches
    /// them. A mounted drag or driven animation ends before that programmatic
    /// bracket. Other internal activity owners keep their established
    /// takeover ordering. A position attached to a viewport is not clamped: beyond an
    /// extent it is sprung back on the viewport's next frame, as Flutter's
    /// `goBallistic(0)` does. Without an attached viewport nothing would
    /// spring it back, so it is clamped. Returns whether the offset changed.
    pub fn jump_to(&self, offset: f32) -> bool {
        if !offset.is_finite() || self.is_fixed_viewport_offset() {
            return false;
        }
        if let Some(targets) = self.nested_command_targets(offset) {
            for (position, _) in &targets {
                position.end_activity();
            }
            let mut moved = false;
            for (position, target) in targets {
                if position.has_clients() {
                    moved |= position.jump_to_position(target);
                }
            }
            return moved;
        }
        self.interrupt_active_activity_for_jump();
        self.jump_to_position(offset)
    }

    /// Jumps like [`Self::jump_to`], but rejects an unattached controller
    /// before changing its position, activity, or pending work.
    pub fn try_jump_to(&self, offset: f32) -> Result<bool, ScrollControllerError> {
        Ok(self.try_position()?.jump_to(offset))
    }

    fn nested_command_targets(&self, offset: f32) -> Option<Vec<(Self, f32)>> {
        let coordinator = {
            let state = self.state.borrow();
            state
                .nested_outer
                .clone()
                .or_else(|| state.nested_body.clone())?
        };
        coordinator.command_targets(self, offset)
    }

    /// Changes just this position, without re-entering a nested coordinator.
    #[doc(hidden)]
    pub fn jump_to_position(&self, offset: f32) -> bool {
        if !offset.is_finite() || self.is_fixed_viewport_offset() {
            return false;
        }
        // A jump replaces animations and springs that have not started yet.
        let (bracket_open, replaced) = {
            let mut state = self.state.borrow_mut();
            let replaced = state.pending_animation.take();
            state.pending_settle = false;
            state.pending_idle_snap = false;
            state.pending_ballistic = None;
            (state.activity_active, replaced)
        };
        let (moved, value, previous, persistence, spring_back) = {
            let mut state = self.state.borrow_mut();
            let attached = state.metric_attachment.is_some();
            let value = if attached {
                offset
            } else {
                offset.clamp(state.min_offset, state.max_offset)
            };
            let previous = state.offset;
            let moved = value != previous;
            if moved {
                state.offset = value;
                state.pending_restored_offset = None;
                state.revision += 1;
            }
            let in_range = (state.min_offset..=state.max_offset).contains(&state.offset);
            let persistence = (moved && in_range)
                .then(|| state.restoration_for_motion())
                .flatten();
            let spring_back = attached && !in_range;
            state.pending_settle = spring_back;
            state.springing_back = spring_back;
            (moved, value, previous, persistence, spring_back)
        };
        if moved {
            self.imply_velocity(value - previous);
            persist_scroll_offset(persistence, value);
            self.notify_position_changed();
            if !bracket_open {
                self.dispatch_programmatic_notification(ScrollNotificationType::Start, 0.);
            }
            // The position and Start callbacks can synchronously move us
            // again. Report the current position relative to the original
            // offset, not to the aborted intermediate target.
            self.dispatch_programmatic_notification(
                ScrollNotificationType::Update,
                self.offset() - previous,
            );
            if !bracket_open {
                self.dispatch_programmatic_notification(ScrollNotificationType::End, 0.);
            }
        }
        if spring_back {
            // Wake the runtime so the attached viewport starts the spring.
            self.changes.notify();
        }
        // A completion can wake an executor. Publish the new offset and
        // release all controller borrows before alerting it.
        drop(replaced);
        moved
    }

    /// Records a jump of `delta` as Flutter's `forcePixels` does: until the
    /// frame after it ends, the jump counts as velocity for
    /// [`recommend_deferred_loading`](Self::recommend_deferred_loading).
    fn imply_velocity(&self, delta: f32) {
        let schedule = {
            let mut state = self.state.borrow_mut();
            state.implied_velocity = delta;
            !std::mem::replace(&mut state.implied_velocity_reset_scheduled, true)
        };
        if schedule {
            let state = Rc::downgrade(&self.state);
            incular_animation::scheduler::add_post_frame_callback(move |_| {
                if let Some(state) = state.upgrade() {
                    let mut state = state.borrow_mut();
                    state.implied_velocity = 0.;
                    state.implied_velocity_reset_scheduled = false;
                }
            });
        }
    }

    /// Flutter `ScrollActivity.velocity`: the velocity of the activity
    /// driving this position, in logical pixels per second. Zero while idle
    /// and during drags, which Flutter reports as having no velocity.
    #[must_use]
    pub fn activity_velocity(&self) -> f32 {
        self.state.borrow().effective_activity_velocity()
    }

    /// Flutter `ScrollPosition.recommendDeferredLoading`: asks the physics
    /// the attached viewport last published whether the activity velocity,
    /// plus the distance of a jump in the current frame, is fast enough to
    /// defer expensive work. `physical_longest_side` is the longest side of
    /// the view in physical pixels (Flutter's `View.of(context)`).
    #[must_use]
    pub fn recommend_deferred_loading(&self, physical_longest_side: f32) -> bool {
        let (physics, implied) = {
            let state = self.state.borrow();
            (
                state.last_physics.unwrap_or_default(),
                state.implied_velocity,
            )
        };
        physics.recommend_deferred_loading_at(
            self.activity_velocity() + implied,
            physical_longest_side,
            || self.metrics(),
        )
    }

    /// Evaluates the owning viewport's policy, including its resolved axis
    /// and device scale even if the first child builds before layout
    /// publishes position dimensions.
    #[doc(hidden)]
    #[must_use]
    pub fn recommend_deferred_loading_for_view(
        &self,
        physics: ScrollPhysics,
        direction: incular_config::AxisDirection,
        physical_longest_side: f32,
    ) -> bool {
        let implied = self.state.borrow().implied_velocity;
        physics.recommend_deferred_loading_at(
            self.activity_velocity() + implied,
            physical_longest_side,
            || crate::ScrollMetrics {
                axis: direction.axis(),
                axis_direction: direction,
                device_pixel_ratio: physics.device_pixel_ratio(),
                ..self.metrics()
            },
        )
    }

    /// Flutter `ScrollPosition.correctPixels`: a layout-time correction of the
    /// offset. It clamps to the content bounds, reports a bare `Update`, and
    /// never starts a spring, because the viewport that asks for it is the
    /// one laying out the content. Returns whether the offset changed.
    pub fn correct_to(&self, offset: f32) -> bool {
        if !offset.is_finite() || self.is_fixed_viewport_offset() {
            return false;
        }
        let (moved, delta, persistence) = {
            let mut state = self.state.borrow_mut();
            let value = offset.clamp(state.min_offset, state.max_offset);
            let previous = state.offset;
            let moved = value != previous;
            if moved {
                state.offset = value;
                state.pending_restored_offset = None;
                state.pending_settle = false;
                state.pending_idle_snap = false;
                state.springing_back = false;
                state.revision += 1;
            }
            let persistence = moved.then(|| state.restoration_for_motion()).flatten();
            (moved, value - previous, persistence)
        };
        if moved {
            persist_scroll_offset(persistence, self.state.borrow().offset);
            self.dispatch_scroll_notification(ScrollNotificationType::Update, delta, 0.);
        }
        moved
    }

    /// Saves the present offset for restoration after a layout corrected it
    /// without a scroll event.
    pub(crate) fn persist_offset(&self) {
        let (restoration, offset) = {
            let mut state = self.state.borrow_mut();
            (state.restoration_for_motion(), state.offset)
        };
        persist_scroll_offset(restoration, offset);
    }

    /// Flutter's implicit reveal jumps to the target, then starts the
    /// snap position's zero-velocity ballistic if the target is between
    /// pages or fixed items. It does not change an explicit Rust jump.
    #[doc(hidden)]
    pub fn reveal_at(&self, offset: f32) {
        if !self.jump_to(offset) {
            return;
        }
        let scheduled = {
            let mut state = self.state.borrow_mut();
            state
                .last_physics
                .is_some_and(|physics| state.queue_idle_snap(physics))
        };
        if scheduled {
            self.changes.notify();
        }
    }

    /// Whether the attached viewport has a pending settling simulation.
    #[must_use]
    pub fn has_pending_settle(&self) -> bool {
        let state = self.state.borrow();
        state.pending_settle || state.pending_idle_snap || state.pending_ballistic.is_some()
    }

    #[doc(hidden)]
    #[must_use]
    pub fn has_pending_idle_snap(&self) -> bool {
        let state = self.state.borrow();
        state.pending_idle_snap && !state.pending_settle && state.pending_ballistic.is_none()
    }

    /// Takes a pending ballistic simulation from the current position,
    /// whether to recover from overscroll, settle a paged position, or
    /// run a delegate's handoff. The owning viewport starts the simulation.
    #[doc(hidden)]
    pub fn take_pending_settle(&self) -> Option<FlingSimulation> {
        let mut state = self.state.borrow_mut();
        let snap = std::mem::take(&mut state.pending_idle_snap);
        if let Some((velocity, physics)) = state.pending_ballistic.take() {
            state.pending_settle = false;
            return crate::coordinator::clamped_ballistic(
                physics,
                state.offset,
                velocity,
                state.min_offset,
                state.max_offset,
            );
        }
        let physics = state.last_physics.unwrap_or_default();
        if std::mem::take(&mut state.pending_settle) {
            state.springing_back = true;
            physics.ballistic_simulation(state.offset, 0., state.min_offset, state.max_offset)
        } else if snap && !state.activity_active && state.pending_animation.is_none() {
            physics.release_simulation(
                state.offset,
                0.,
                state.min_offset,
                state.max_offset,
                state.viewport_extent,
            )
        } else {
            None
        }
    }

    /// Requests a programmatic position before the viewport has established
    /// its extents.  This is useful for retained page/tab controllers: the
    /// request is applied on the first layout pass instead of being clamped
    /// away when `max_offset` is still zero.
    pub fn deferred_jump_to(&self, offset: f32) -> bool {
        if !offset.is_finite() || self.is_fixed_viewport_offset() {
            return false;
        }
        let mut state = self.state.borrow_mut();
        state.pending_jump_offset = Some(offset);
        state.revision = state.revision.checked_add(1).expect("revision exhausted");
        true
    }
    pub fn scroll_by(&self, delta: f32) -> bool {
        self.jump_to(self.offset() + delta)
    }

    /// Flutter `ScrollController.animateTo`: moves the offset to `offset`
    /// over `duration` along `curve`. A laid-out position opens its scroll
    /// notification bracket immediately. The owning viewport starts the
    /// clock on its next frame, replacing any fling, drag-end
    /// ballistic or earlier animation; a pointer going down on the viewport,
    /// a drag, or a [`jump_to`](Self::jump_to) stops it. Like Flutter's
    /// `DrivenScrollActivity`, the motion stops at a content edge it reaches.
    ///
    /// A zero duration or a target within the attached position's physical
    /// tolerance jumps immediately. Returns `false` for a non-finite offset.
    pub fn animate_to(
        &self,
        offset: f32,
        duration: std::time::Duration,
        curve: incular_animation::Curve,
    ) -> bool {
        self.queue_animation(offset, duration, curve, None)
    }

    /// Starts a driven scroll like [`animate_to`](Self::animate_to), with a
    /// future that ends when this particular request finishes or is replaced.
    pub fn animate_to_completion(
        &self,
        offset: f32,
        duration: std::time::Duration,
        curve: incular_animation::Curve,
    ) -> ScrollAnimationCompletion {
        if !offset.is_finite() || duration.is_zero() {
            self.animate_to(offset, duration, curve);
            return ScrollAnimationCompletion::ready();
        }
        let (completion, signal) = ScrollAnimationCompletion::pending();
        self.queue_animation(offset, duration, curve, Some(signal));
        completion
    }

    /// Animates an attached position, returning its completion handle.
    /// An unattached controller neither starts nor queues an animation.
    pub fn try_animate_to(
        &self,
        offset: f32,
        duration: std::time::Duration,
        curve: incular_animation::Curve,
    ) -> Result<ScrollAnimationCompletion, ScrollControllerError> {
        Ok(self
            .try_position()?
            .animate_to_completion(offset, duration, curve))
    }

    /// Runs an absolute position simulation on this mounted scroll position.
    /// The returned future completes when the simulation settles, tries to
    /// pass an edge, or is interrupted. A detached position does not start a drive.
    /// Reduced motion completes without advancing an arbitrary simulation
    /// whose destination is not known in advance.
    pub fn animate_with_simulation(
        &self,
        simulation: impl incular_animation::Simulation + 'static,
    ) -> ScrollAnimationCompletion {
        self.queue_simulation_drive(Box::new(simulation), None, None)
    }

    /// Like [`animate_with_simulation`](Self::animate_with_simulation), but
    /// lets the app transform or stop each motion sample before scroll
    /// bounds are applied (Flutter's `DrivenScrollActivity.applyMoveTo`).
    pub fn animate_with_simulation_and_move(
        &self,
        simulation: impl incular_animation::Simulation + 'static,
        move_to: impl Fn(ScrollDriveSample) -> ScrollDriveMove + 'static,
    ) -> ScrollAnimationCompletion {
        self.queue_simulation_drive(Box::new(simulation), Some(Box::new(move_to)), None)
    }

    /// A drive towards an item, which knows where reduced motion lands.
    pub(crate) fn queue_item_drive(
        &self,
        progress: Box<dyn incular_animation::Simulation>,
        move_to: ScrollDriveMoveCallback,
        land: Box<dyn FnOnce()>,
    ) -> ScrollAnimationCompletion {
        self.queue_simulation_drive(progress, Some(move_to), Some(land))
    }

    fn queue_simulation_drive(
        &self,
        simulation: Box<dyn incular_animation::Simulation>,
        move_to: Option<ScrollDriveMoveCallback>,
        land: Option<Box<dyn FnOnce()>>,
    ) -> ScrollAnimationCompletion {
        if self.state.borrow().metric_attachment.is_none() {
            return ScrollAnimationCompletion::ready();
        }
        let (completion, signal) = ScrollAnimationCompletion::pending();
        self.replace_pending_drive(
            ScrollDriveRequest::Simulation {
                simulation,
                move_to,
                land,
            },
            Some(signal),
            false,
        );
        completion
    }

    pub(crate) fn queue_animation(
        &self,
        offset: f32,
        duration: std::time::Duration,
        curve: incular_animation::Curve,
        completion: Option<ScrollAnimationSignal>,
    ) -> bool {
        if !offset.is_finite() || self.is_fixed_viewport_offset() {
            return false;
        }
        if duration.is_zero() {
            return self.jump_to(offset);
        }
        if let Some(targets) = self.nested_command_targets(offset) {
            for (position, target) in targets {
                position.queue_position_animation(
                    target,
                    duration,
                    curve.clone(),
                    completion.as_ref().map(ScrollAnimationSignal::fork),
                    true,
                );
            }
            return true;
        }
        self.queue_position_animation(offset, duration, curve, completion, false)
    }

    fn queue_position_animation(
        &self,
        offset: f32,
        duration: std::time::Duration,
        curve: incular_animation::Curve,
        completion: Option<ScrollAnimationSignal>,
        exact_target: bool,
    ) -> bool {
        let near_position = {
            let state = self.state.borrow();
            if exact_target {
                state.offset == offset
            } else {
                state.metric_attachment.is_some()
                    && state.last_physics.is_some_and(|physics| {
                        let distance = physics.tolerance().distance;
                        offset == state.offset
                            || (offset > state.offset - distance
                                && offset < state.offset + distance)
                    })
            }
        };
        if near_position {
            // ScrollPosition.animateTo uses jumpTo when it is already
            // within tolerance. In particular it stops the old driver
            // even when the requested jump will not change the pixels.
            self.end_activity();
            self.jump_to_position(offset);
            return true;
        }
        self.replace_pending_drive(
            ScrollDriveRequest::Offset(ScrollAnimation {
                target: offset,
                duration,
                curve,
            }),
            completion,
            exact_target,
        );
        true
    }

    fn replace_pending_drive(
        &self,
        motion: ScrollDriveRequest,
        completion: Option<ScrollAnimationSignal>,
        exact_target: bool,
    ) {
        let (replaced, publish_start) = {
            let mut state = self.state.borrow_mut();
            state.pending_idle_snap = false;
            if exact_target || matches!(motion, ScrollDriveRequest::Simulation { .. }) {
                state.pending_settle = false;
                state.pending_ballistic = None;
            }
            let replaced = state
                .pending_animation
                .replace(PendingScrollAnimation { motion, completion });
            let publish_start = !exact_target
                && state.metric_attachment.is_some()
                && state.last_physics.is_some()
                && state.activity_end_depth == 0;
            (replaced, publish_start)
        };
        // Establish the activity before listeners run, while leaving its
        // ticker untouched. Replacements share this bracket, except when
        // requested by the End/idle callbacks of an activity still closing.
        if publish_start {
            self.begin_driven_activity();
        }
        self.changes.notify();
        drop(replaced);
    }

    /// Whether a driven scroll request is waiting for the owning
    /// viewport's next frame.
    #[must_use]
    pub fn has_pending_animation(&self) -> bool {
        self.state.borrow().pending_animation.is_some()
    }

    /// Takes the waiting [`animate_to`](Self::animate_to) request.
    /// Framework-internal: the viewport that owns the controller starts it.
    #[doc(hidden)]
    pub fn take_pending_animation(&self) -> Option<ScrollAnimation> {
        self.take_tracked_animation().map(|(motion, _)| motion)
    }

    /// Transfers the request's completion to the owning viewport's driver.
    #[doc(hidden)]
    pub fn take_tracked_animation(
        &self,
    ) -> Option<(ScrollAnimation, Option<ScrollAnimationSignal>)> {
        let pending = self
            .state
            .borrow_mut()
            .pending_animation
            .take_if(|pending| matches!(pending.motion, ScrollDriveRequest::Offset(_)))?;
        let ScrollDriveRequest::Offset(motion) = pending.motion else {
            unreachable!()
        };
        Some((motion, pending.completion))
    }

    /// Transfers either animation source to the owning viewport.
    #[doc(hidden)]
    pub fn take_tracked_drive(
        &self,
    ) -> Option<(ScrollDriveRequest, Option<ScrollAnimationSignal>)> {
        let pending = self.state.borrow_mut().pending_animation.take()?;
        Some((pending.motion, pending.completion))
    }
}
