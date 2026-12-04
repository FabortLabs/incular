use std::cell::RefCell;

use incular_core::time::Instant;

use crate::{
    controller::{ScrollController, ScrollState},
    notifications::{ScrollDragDetails, ScrollNotificationType},
    physics::{BoundaryPhysics, ScrollDelta, ScrollPhysics, clamping_position},
    restoration::persist_scroll_offset,
};

/// Advances the activity identity without reuse: exhaustion panics
/// explicitly rather than wrapping, so a generation can never alias an
/// earlier activity — the same policy as attachment identities. The
/// 64-bit space makes exhaustion unreachable in practice; the panic
/// exists so wraparound can never silently break stale-token safety.
fn next_activity_generation(state: &mut ScrollState) -> u64 {
    match state.activity_generation.checked_add(1) {
        Some(next) => {
            state.activity_generation = next;
            next
        }
        None => {
            panic!("scroll activity identity space exhausted: refusing to reuse a generation")
        }
    }
}

/// Keeps an animation requested during End queued until the old activity
/// has finished publishing its idle direction. Unwinding cannot strand it.
struct ActivityEndDelivery<'a>(&'a RefCell<ScrollState>);

impl Drop for ActivityEndDelivery<'_> {
    fn drop(&mut self) {
        self.0.borrow_mut().activity_end_depth -= 1;
    }
}

/// Which driver owns an activity token. Metric-attachment ownership
/// stays separate: this names the input/animation driver holding the
/// bracket, never who may publish geometry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ActivityOrigin {
    /// A scrollbar thumb drag owns the bracket.
    Scrollbar,
    /// One wheel/trackpad sample owns its complete bracket.
    Wheel,
    /// An accepted touch drag owns the bracket for its stream.
    Drag,
    /// A programmatic [`ScrollController::animate_to`] owns the bracket
    /// (Flutter's `DrivenScrollActivity`).
    Animation,
    /// A custom position driven from outside its own pointer stream.
    /// It explicitly interrupts any earlier contact on this position.
    External,
}

/// Flutter's one ScrollDragController serves every accepted touch contact
/// on a position. Its distance threshold and last-movement time belong to
/// the activity, not to the individual recognizer feeding it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ScrollDragMotion {
    generation: u64,
    offset_since_last_stop: Option<f32>,
    last_non_stationary: Option<Instant>,
}

impl ScrollController {
    /// Applies the start threshold once for the current physical drag,
    /// including updates contributed by secondary contacts.
    #[doc(hidden)]
    pub fn adjust_scroll_drag_start(
        &self,
        offset: f32,
        timestamp: Option<Instant>,
        threshold: Option<f32>,
    ) -> f32 {
        use std::time::Duration;
        let (Some(timestamp), Some(threshold)) = (timestamp, threshold) else {
            return offset;
        };
        let mut state = self.state.borrow_mut();
        let generation = state.activity_generation;
        let motion = state.drag_motion.get_or_insert(ScrollDragMotion {
            generation,
            offset_since_last_stop: Some(0.),
            last_non_stationary: None,
        });
        if motion.generation != generation {
            *motion = ScrollDragMotion {
                generation,
                offset_since_last_stop: Some(0.),
                last_non_stationary: None,
            };
        }
        if offset == 0. {
            if motion.offset_since_last_stop.is_none()
                && motion.last_non_stationary.is_some_and(|previous| {
                    timestamp.saturating_duration_since(previous) > Duration::from_millis(50)
                })
            {
                motion.offset_since_last_stop = Some(0.);
            }
            return 0.;
        }
        motion.last_non_stationary = Some(timestamp);
        let Some(previous) = motion.offset_since_last_stop else {
            return offset;
        };
        let distance = previous + offset;
        if distance.abs() <= threshold {
            motion.offset_since_last_stop = Some(distance);
            return 0.;
        }
        motion.offset_since_last_stop = None;
        if offset.abs() > 24. {
            offset
        } else {
            (threshold / 3.).min(offset.abs()) * offset.signum()
        }
    }
}

impl ScrollState {
    fn reports_scrolling(&self) -> bool {
        self.activity_active || self.wheel_scrolling_depth != 0
    }

    fn accepts_viewport_drag(&self) -> bool {
        self.last_physics
            .unwrap_or_default()
            .should_accept_user_offset(self.offset, self.min_offset, self.max_offset)
    }
}

/// Flutter publishes the wheel's scrolling flag before forcePixels, but
/// does not open its notification bracket until afterward. An actual
/// activity can still take ownership during either observer callback.
struct WheelScrolling {
    controller: ScrollController,
    active: bool,
}

impl WheelScrolling {
    fn begin(controller: &ScrollController) -> Self {
        let notify = {
            let mut state = controller.state.borrow_mut();
            let notify = !state.reports_scrolling();
            state.wheel_scrolling_depth += 1;
            notify
        };
        let scope = Self {
            controller: controller.clone(),
            active: true,
        };
        if notify {
            controller.notify_scrolling_changed(true);
        }
        scope
    }

    fn finish(mut self) {
        self.retire();
        self.controller.notify_scrolling_changed(false);
    }

    fn retire(&mut self) {
        if std::mem::take(&mut self.active) {
            let mut state = self.controller.state.borrow_mut();
            state.wheel_scrolling_depth -= 1;
            if !state.reports_scrolling() {
                state.activity_user_direction = 0;
            }
        }
    }
}

impl Drop for WheelScrolling {
    fn drop(&mut self) {
        self.retire();
    }
}

impl ScrollController {
    /// Whether this position reports scrolling to its observers.
    #[must_use]
    pub fn is_scrolling(&self) -> bool {
        self.state.borrow().reports_scrolling()
    }

    /// Observes transitions of the position's scrolling state. Unlike
    /// bubbled ScrollNotifications, another listener cannot consume these.
    /// An instantaneous in-range jump from idle leaves the state unchanged.
    /// Silent driver teardown does not deliver a notification from Drop.
    #[must_use]
    pub fn add_scrolling_listener(
        &self,
        listener: impl Fn() + 'static,
    ) -> incular_core::ChangeNotifierSubscription {
        let notifier = self
            .state
            .borrow_mut()
            .activity_changes
            .get_or_insert_with(incular_core::ChangeNotifier::new)
            .clone();
        notifier.add_listener(listener)
    }

    /// Whether the position has any live scrolling-state observers.
    #[doc(hidden)]
    #[must_use]
    pub fn has_scrolling_listeners(&self) -> bool {
        let notifier = self.state.borrow().activity_changes.clone();
        notifier.is_some_and(|notifier| notifier.has_listeners())
    }

    fn notify_scrolling_changed(&self, expected: bool) {
        let notifier = {
            let state = self.state.borrow();
            if state.reports_scrolling() != expected {
                return;
            }
            state.activity_changes.clone()
        };
        if let Some(notifier) = notifier {
            notifier.notify_listeners();
        }
    }

    /// Begins a user-driven scroll activity and emits one `Start` event.
    /// Repeated pointer/wheel samples in the same gesture do not emit
    /// duplicate starts.
    pub fn begin_activity(&self) -> bool {
        self.begin_activity_with_drive(false)
    }

    pub(crate) fn begin_driven_activity(&self) {
        self.begin_activity_with_drive(true);
    }

    fn begin_activity_with_drive(&self, driven: bool) -> bool {
        let (started, notify) = {
            let mut state = self.state.borrow_mut();
            if state.activity_active {
                (false, false)
            } else {
                let notify = !state.reports_scrolling();
                state.activity_active = true;
                state.activity_has_drag_contact = false;
                state.activity_is_driven = driven;
                next_activity_generation(&mut state);
                (true, notify)
            }
        };
        if started {
            if notify {
                self.notify_scrolling_changed(true);
            }
            if self.current_activity_id().is_some() {
                self.dispatch_notification(ScrollNotificationType::Start, 0., 0.);
            }
        }
        started
    }

    /// Starts — or takes over — the activity bracket, returning a token
    /// identifying exactly this ownership. From idle this behaves like
    /// [`begin_activity`](Self::begin_activity) with one `Start`. When
    /// another activity is already running, ownership passes to the new
    /// token with no duplicate `Start`: the bracket continues under new
    /// ownership, and only the current token's
    /// [`finish`](OwnedActivity::finish) may close it. A boolean saying
    /// whether `Start` was emitted cannot express this — the token's
    /// generation distinguishes a later activity on the same controller.
    pub fn start_owned_activity(&self, origin: ActivityOrigin) -> OwnedActivity {
        self.start_owned_activity_with_details(origin, None, false)
    }

    /// Hands the synchronous notification bracket to the animated ticker.
    #[doc(hidden)]
    pub fn start_owned_driven_activity(&self) -> OwnedActivity {
        self.start_owned_activity_with_details(ActivityOrigin::Animation, None, true)
    }

    /// Opens a bracket on acceptance of a physical drag.
    #[doc(hidden)]
    pub fn start_owned_drag_activity(&self, details: ScrollDragDetails) -> OwnedActivity {
        let details = matches!(details, ScrollDragDetails::Start { .. }).then_some(details);
        self.start_owned_activity_with_details(ActivityOrigin::Drag, details, false)
    }

    fn start_owned_activity_with_details(
        &self,
        origin: ActivityOrigin,
        details: Option<ScrollDragDetails>,
        driven: bool,
    ) -> OwnedActivity {
        // Commit the identity first, then notify: the token below owns
        // the open bracket before any listener runs, so a panic
        // unwinding through `Start` releases its claim instead of
        // stranding an open flag no token owns. A reentrant takeover
        // bumps past this generation, making this token stale — its
        // eventual drop then cannot cancel the newer activity.
        #[cfg(debug_assertions)]
        let displaced_drag;
        let (started, notify, generation) = {
            let mut state = self.state.borrow_mut();
            #[cfg(debug_assertions)]
            {
                displaced_drag = state.drag_allocation.take();
            }
            let started = !state.activity_active;
            let notify = !state.reports_scrolling();
            if origin == ActivityOrigin::External && state.activity_active {
                state.interrupted_drag_generation = Some(state.activity_generation);
            }
            state.activity_active = true;
            state.activity_has_drag_contact = details.is_some();
            state.activity_is_driven = driven;
            state.activity_drag_blocks_children = matches!(
                details,
                Some(ScrollDragDetails::Start { kind, .. })
                    if kind != Some(incular_core::PointerDeviceKind::Trackpad)
            ) && (state.min_offset..=state.max_offset)
                .contains(&state.offset);
            let generation = next_activity_generation(&mut state);
            (started, notify, generation)
        };
        #[cfg(debug_assertions)]
        let allocation = {
            use incular_core::memory::allocations::ObjectLifetime;
            // Observers may read or mutate the position. Never emit a
            // diagnostic while its state is mutably borrowed.
            drop(displaced_drag);
            if details.is_some() {
                let mut drag = ObjectLifetime::new_if_observed("widgets", "ScrollDragController");
                {
                    let mut state = self.state.borrow_mut();
                    if state.activity_active
                        && state.activity_generation == generation
                        && state.activity_has_drag_contact
                    {
                        state.drag_allocation = drag.take();
                    }
                }
                drop(drag);
            }
            ObjectLifetime::new_if_observed("widgets", "ScrollActivity")
        };
        let token = OwnedActivity {
            controller: self.clone(),
            generation,
            origin,
            #[cfg(debug_assertions)]
            allocation,
        };
        #[cfg(debug_assertions)]
        if token.allocation.is_some() && !token.is_current() {
            return token;
        }
        if started {
            if notify {
                self.notify_scrolling_changed(true);
            }
            if self.current_activity_id().is_some() {
                let details = details.filter(|_| token.is_current());
                self.dispatch_with_drag_details(ScrollNotificationType::Start, 0., 0., 0., details);
            }
        }
        token
    }

    /// The identity of the currently open bracket, if any. A read-only
    /// handle for observers: comparing identities distinguishes a later
    /// activity on the same controller without owning cleanup.
    #[must_use]
    pub fn current_activity_id(&self) -> Option<ActivityId> {
        let state = self.state.borrow();
        state.activity_active.then(|| ActivityId {
            generation: state.activity_generation,
        })
    }

    /// Whether the mounted position's current physics allow a user drag.
    #[doc(hidden)]
    #[must_use]
    pub fn accepts_viewport_drag(&self) -> bool {
        self.state.borrow().accepts_viewport_drag()
    }

    /// A recognized physical drag suppresses child hits until canceled,
    /// released, or transferred outside the scroll extents.
    #[doc(hidden)]
    #[must_use]
    pub fn drag_suppresses_child_hits(&self) -> bool {
        let state = self.state.borrow();
        state.activity_active
            && state.activity_has_drag_contact
            && state.activity_drag_blocks_children
            && state.accepts_viewport_drag()
    }

    /// Ends a user-driven scroll activity and emits one `End` event.
    pub fn end_activity(&self) -> bool {
        self.end_owned_or_current_activity(None, None)
    }

    /// An announced drive owns hit testing even before it has a ticker.
    #[doc(hidden)]
    #[must_use]
    pub fn has_announced_pending_drive(&self) -> bool {
        let state = self.state.borrow();
        state.activity_active && state.activity_is_driven && state.pending_animation.is_some()
    }

    /// Holds an announced drive that has not been adopted by the viewport's
    /// ticker yet. The pending completion is released outside the state borrow.
    #[doc(hidden)]
    pub fn hold_pending_driven_activity(&self) {
        let (generation, canceled) = {
            let mut state = self.state.borrow_mut();
            if !state.activity_active || !state.activity_is_driven {
                return;
            }
            let Some(canceled) = state.pending_animation.take() else {
                return;
            };
            (state.activity_generation, canceled)
        };
        self.end_owned_or_current_activity(Some(generation), None);
        drop(canceled);
    }

    pub(crate) fn interrupt_active_activity_for_jump(&self) {
        let generation = {
            let mut state = self.state.borrow_mut();
            if state.metric_attachment.is_none()
                || !state.activity_active
                || !(state.activity_has_drag_contact || state.activity_is_driven)
            {
                return;
            }
            let generation = state.activity_generation;
            if state.activity_has_drag_contact {
                state.interrupted_drag_generation = Some(generation);
            }
            generation
        };
        // Flutter's jumpTo goes idle before publishing the separate
        // programmatic bracket. Old pointer or ticker ownership is stale.
        self.end_owned_or_current_activity(Some(generation), None);
    }

    fn end_owned_or_current_activity(
        &self,
        generation: Option<u64>,
        details: Option<ScrollDragDetails>,
    ) -> bool {
        #[cfg(debug_assertions)]
        let drag;
        let (closed, had_direction, save) = {
            let mut state = self.state.borrow_mut();
            if !state.activity_active
                || generation.is_some_and(|generation| state.activity_generation != generation)
            {
                return false;
            }
            state.activity_end_depth = state
                .activity_end_depth
                .checked_add(1)
                .expect("scroll activity End notification nesting exhausted");
            state.activity_active = false;
            #[cfg(debug_assertions)]
            {
                drag = state.drag_allocation.take();
            }
            let had_direction = std::mem::take(&mut state.activity_user_direction) != 0;
            let (pixels, revision) = (state.offset, state.revision);
            let in_range = (state.min_offset..=state.max_offset).contains(&pixels);
            let viewport = state.viewport_extent;
            let save = state.restoration.as_mut().and_then(|restoration| {
                let dirty = std::mem::take(&mut restoration.dirty);
                (restoration.viewport && dirty && in_range).then(|| {
                    let mut snapshot = restoration.clone();
                    snapshot.viewport_extent = viewport;
                    (snapshot, pixels, revision)
                })
            });
            (state.activity_generation, had_direction, save)
        };
        let _delivery = ActivityEndDelivery(&self.state);
        self.dispatch_with_drag_details(ScrollNotificationType::End, 0., 0., 0., details);
        if let Some((restoration, pixels, revision)) = save {
            let still_current = {
                let state = self.state.borrow();
                state.revision == revision
                    && state.restoration.as_ref().is_some_and(|current| {
                        current.viewport
                            && current.key == restoration.key
                            && current.scope.same_location(&restoration.scope)
                    })
            };
            if still_current {
                persist_scroll_offset(Some(restoration), pixels);
            }
        }
        self.notify_scrolling_changed(false);
        if had_direction {
            // An End listener may open a replacement activity. Never inject
            // an idle sample into that newer owner's notification bracket.
            let still_closed = {
                let state = self.state.borrow();
                !state.activity_active && state.activity_generation == closed
            };
            if still_closed {
                self.dispatch_notification(ScrollNotificationType::UserScroll, 0., 0.);
            }
        }
        #[cfg(debug_assertions)]
        drop(drag);
        true
    }

    /// Logical user-scroll direction, not the most recent programmatic offset
    /// change: -1 toward the leading edge, 1 toward the trailing edge, 0 idle.
    /// Used by floating slivers to decide whether a scroll may expose them.
    #[doc(hidden)]
    #[must_use]
    pub fn user_scroll_direction_sign(&self) -> i8 {
        let (direction, coordinator) = {
            let state = self.state.borrow();
            (
                state.activity_user_direction,
                state
                    .nested_outer
                    .clone()
                    .or_else(|| state.drive_delegate.as_ref()?.nested_coordinator()),
            )
        };
        if direction != 0 {
            direction
        } else {
            coordinator.map_or(0, |coordinator| coordinator.active_direction_sign())
        }
    }

    /// Direction available to the next layout, including a wheel sample
    /// whose notification activity has already ended.
    #[doc(hidden)]
    #[must_use]
    pub fn layout_user_scroll_direction_sign(&self) -> i8 {
        let active = self.user_scroll_direction_sign();
        if active != 0 {
            return active;
        }
        let state = self.state.borrow();
        state
            .wheel_layout_direction
            .filter(|(revision, _)| *revision == state.revision)
            .map_or(0, |(_, direction)| direction)
    }

    /// Publishes a changed drag direction before its offset/overscroll.
    /// Returns false if a notification listener replaced the current owner.
    pub(crate) fn update_activity_user_direction(&self, delta: f32) -> bool {
        if !delta.is_finite() || delta == 0. {
            return true;
        }
        let generation = {
            let mut state = self.state.borrow_mut();
            let direction = if delta > 0. { 1 } else { -1 };
            if !state.activity_active || state.activity_user_direction == direction {
                return true;
            }
            state.activity_user_direction = direction;
            state.activity_generation
        };
        self.dispatch_notification(ScrollNotificationType::UserScroll, delta, 0.);
        let state = self.state.borrow();
        state.activity_active && state.activity_generation == generation
    }

    /// Applies an ordinary pointer-wheel signal. Unlike a drag, the wheel
    /// clamps even with bouncing physics, never reports the clipped remainder
    /// as overscroll, and opens a bracket only when it moves the position.
    #[doc(hidden)]
    pub fn apply_pointer_scroll(&self, mut physics: ScrollPhysics, delta: f32) -> ScrollDelta {
        physics.boundary = BoundaryPhysics::Clamping;
        let (previous, revision, generation, active, result) = {
            let state = self.state.borrow();
            let result = physics.apply_delta_in_viewport(
                state.offset,
                delta,
                state.min_offset,
                state.max_offset,
                state.viewport_extent,
            );
            (
                state.offset,
                state.revision,
                state.activity_generation,
                state.activity_active,
                result,
            )
        };
        if delta == 0. || result.position == previous || !result.accepted {
            return result;
        }
        if active {
            // Flutter pointerScroll first ends the interrupted activity.
            // A replacement opened by an End listener has priority.
            self.end_activity();
        }
        let unclaimed = || {
            let state = self.state.borrow();
            !state.activity_active
                && state.activity_generation == generation
                && state.revision == revision
        };
        let superseded = || ScrollDelta {
            position: self.offset(),
            ..ScrollDelta::default()
        };
        if !unclaimed() {
            return superseded();
        }
        // The direction is observable before forcePixels. Start and Update
        // both observe the committed position, not the previous one.
        self.dispatch_notification(ScrollNotificationType::UserScroll, delta, 0.);
        if !unclaimed() {
            return superseded();
        }
        let scrolling = WheelScrolling::begin(self);
        if !unclaimed() {
            scrolling.finish();
            return superseded();
        }
        let committed = {
            let mut state = self.state.borrow_mut();
            state.offset = result.position;
            state.pending_restored_offset = None;
            state.revision += 1;
            state.activity_user_direction = if delta > 0. { 1 } else { -1 };
            state.wheel_layout_direction = Some((state.revision, state.activity_user_direction));
            state.revision
        };
        self.notify_position_changed();
        {
            let state = self.state.borrow();
            if state.revision != committed
                || state.activity_active
                || state.activity_generation != generation
            {
                drop(state);
                scrolling.finish();
                return superseded();
            }
        }
        let sample = self.start_owned_activity(ActivityOrigin::Wheel);
        if sample.is_current() && self.revision() == committed {
            let persistence = self.state.borrow_mut().restoration_for_motion();
            persist_scroll_offset(persistence, result.position);
        }
        if sample.is_current() && self.revision() == committed {
            self.dispatch_scroll_notification(ScrollNotificationType::Update, result.consumed, 0.);
        }
        sample.finish();
        scrolling.finish();
        ScrollDelta {
            overscroll: 0.,
            ..result
        }
    }

    /// Emits a user-scroll direction sample. The first sample implicitly
    /// starts the activity, matching Flutter's start/update/user-scroll event
    /// ordering while keeping input adapters small.
    pub fn notify_user_scroll(&self, delta: f32) -> bool {
        if !delta.is_finite() || delta.abs() <= f32::EPSILON {
            return false;
        }
        self.begin_activity();
        self.dispatch_notification(ScrollNotificationType::UserScroll, delta, 0.);
        true
    }
}

/// A token identifying one activity ownership on a controller.
///
/// Created only by
/// [`ScrollController::start_owned_activity`]; only the still-current
/// token may close the bracket. Stale tokens — a newer activity took
/// over, or the bracket already closed — finish silently without
/// touching the newer activity. Dropping a live token aborts its
/// bracket silently when still current (teardown policy, never a
/// notification from `Drop`); dropping a stale token changes nothing.
/// Read-only identity of one activity ownership: comparable and
/// copyable, owning no cleanup. Observers inspect activity identity
/// through this value — never through another RAII owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ActivityId {
    generation: u64,
}

/// Snapshot of one owner-checked drive: the offset and revision the
/// driver itself committed, captured under the state lock before any
/// notification ran. Drivers record this — never a post-callback read —
/// as the expected position, so application changes made by `Update`
/// listeners cannot be mistaken for driver motion on the next step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OwnedDrive {
    /// Committed offset immediately after this drive's own write.
    pub offset: f32,
    /// State revision immediately after this drive's own write.
    pub revision: u64,
}

/// Non-cloneable proof of activity ownership: exactly one driver owns
/// the cleanup authority. Cloning is refused structurally so a copy can
/// never become a second cleanup owner; observers use [`ActivityId`].
#[derive(Debug)]
pub struct OwnedActivity {
    controller: ScrollController,
    generation: u64,
    origin: ActivityOrigin,
    #[cfg(debug_assertions)]
    allocation: Option<incular_core::memory::allocations::ObjectLifetime>,
}

impl PartialEq for OwnedActivity {
    fn eq(&self, other: &Self) -> bool {
        self.controller == other.controller
            && self.generation == other.generation
            && self.origin == other.origin
    }
}

#[derive(Clone, Copy)]
enum ClampedDriveMode {
    DirectDelta,
    BallisticDelta,
    AbsoluteSample,
}

impl OwnedActivity {
    /// The bracketed controller.
    #[must_use]
    pub fn controller(&self) -> &ScrollController {
        &self.controller
    }

    /// This token's generation. Increasing generations mark takeovers;
    /// only the latest generation on an open bracket is current.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// This token's read-only identity for observers.
    #[must_use]
    pub fn id(&self) -> ActivityId {
        ActivityId {
            generation: self.generation,
        }
    }

    /// Which driver owns this token. Diagnostic only.
    #[must_use]
    pub fn origin(&self) -> ActivityOrigin {
        self.origin
    }

    /// Whether this token still owns the open bracket.
    #[must_use]
    pub fn is_current(&self) -> bool {
        let state = self.controller.state.borrow();
        state.activity_active && state.activity_generation == self.generation
    }

    /// Moves one live owned drive to the new handle for the same viewport.
    /// The ticker remains the same and neither handle emits Start or End.
    /// A newer application command on either handle wins over the handoff.
    #[doc(hidden)]
    pub fn try_retarget_drive(
        &mut self,
        previous: &crate::MetricAttachment,
        next: &crate::MetricAttachment,
        expected: OwnedDrive,
    ) -> Option<OwnedDrive> {
        self.try_retarget_kinetic(previous, next, expected, ActivityOrigin::Animation)
    }

    /// Moves an owned drag's already released fling to a compatible handle
    /// without starting a new simulation or opening a new bracket.
    #[doc(hidden)]
    pub fn try_retarget_released_fling(
        &mut self,
        previous: &crate::MetricAttachment,
        next: &crate::MetricAttachment,
        expected: OwnedDrive,
    ) -> Option<OwnedDrive> {
        self.try_retarget_kinetic(previous, next, expected, ActivityOrigin::Drag)
    }

    fn try_retarget_kinetic(
        &mut self,
        previous: &crate::MetricAttachment,
        next: &crate::MetricAttachment,
        expected: OwnedDrive,
        origin: ActivityOrigin,
    ) -> Option<OwnedDrive> {
        let replacement = next.controller();
        let driven = origin == ActivityOrigin::Animation;
        if self.origin != origin
            || &self.controller != previous.controller()
            || &self.controller == replacement
        {
            return None;
        }
        let generation;
        let committed;
        {
            let mut old = self.controller.state.borrow_mut();
            let mut new = replacement.state.borrow_mut();
            if !old.activity_active
                || old.activity_is_driven != driven
                || (!driven && (old.pending_settle || old.pending_ballistic.is_some()))
                || old.activity_generation != self.generation
                || old
                    .metric_attachment
                    .is_none_or(|live| live.id != previous.id())
                || old.offset != expected.offset
                || old.revision != expected.revision
                || old.pending_animation.is_some()
                || old.activity_has_drag_contact
                || old.activity_end_depth != 0
                || old.drive_delegate.is_some()
                || new.reports_scrolling()
                || new.activity_end_depth != 0
                || new.pending_animation.is_some()
                || new.pending_jump_offset.is_some()
                || new.pending_settle
                || new.pending_ballistic.is_some()
                || new.drive_delegate.is_some()
                || new
                    .metric_attachment
                    .is_none_or(|live| live.id != next.id())
            {
                return None;
            }
            generation = next_activity_generation(&mut new);
            old.activity_active = false;
            old.activity_is_driven = false;
            new.activity_active = true;
            new.activity_is_driven = driven;
            new.activity_has_drag_contact = false;
            new.activity_drag_blocks_children = false;
            new.activity_user_direction = std::mem::take(&mut old.activity_user_direction);
            new.activity_velocity = old
                .activity_velocity
                .take()
                .filter(|(owner, _)| *owner == self.generation)
                .map(|(_, velocity)| (generation, velocity));
            if new.offset != old.offset {
                new.offset = old.offset;
                new.revision += 1;
            }
            committed = OwnedDrive {
                offset: new.offset,
                revision: new.revision,
            };
        }
        self.controller = replacement.clone();
        self.generation = generation;
        Some(committed)
    }

    /// Continues an already accepted drag on a replacement position handle.
    /// Neither handle should emit a second Start or a premature End.
    #[doc(hidden)]
    pub fn try_retarget_drag(
        &mut self,
        previous: &crate::MetricAttachment,
        next: &crate::MetricAttachment,
    ) -> bool {
        let replacement = next.controller();
        if self.origin != ActivityOrigin::Drag
            || &self.controller != previous.controller()
            || &self.controller == replacement
        {
            return false;
        }
        let generation;
        #[cfg(debug_assertions)]
        let displaced_drag;
        {
            let mut old = self.controller.state.borrow_mut();
            let mut new = replacement.state.borrow_mut();
            if !old.activity_active
                || !old.activity_has_drag_contact
                || old.activity_is_driven
                || old.activity_generation != self.generation
                || old
                    .metric_attachment
                    .is_none_or(|live| live.id != previous.id())
                || old.drag_update_details.is_some()
                || old.activity_end_depth != 0
                || old.drive_delegate.is_some()
                || new.reports_scrolling()
                || new.activity_end_depth != 0
                || new.pending_animation.is_some()
                || new.pending_jump_offset.is_some()
                || new.pending_settle
                || new.pending_ballistic.is_some()
                || new.drive_delegate.is_some()
                || new
                    .metric_attachment
                    .is_none_or(|live| live.id != next.id())
            {
                return false;
            }
            generation = next_activity_generation(&mut new);
            old.activity_active = false;
            old.activity_has_drag_contact = false;
            new.activity_active = true;
            new.activity_has_drag_contact = true;
            new.activity_drag_blocks_children =
                std::mem::take(&mut old.activity_drag_blocks_children);
            new.activity_user_direction = std::mem::take(&mut old.activity_user_direction);
            new.drag_motion = old.drag_motion.take().and_then(|mut motion| {
                if motion.generation != self.generation {
                    return None;
                }
                motion.generation = generation;
                Some(motion)
            });
            new.drag_position = old.drag_position.take();
            new.activity_velocity = old
                .activity_velocity
                .take()
                .filter(|(owner, _)| *owner == self.generation)
                .map(|(_, velocity)| (generation, velocity));
            #[cfg(debug_assertions)]
            {
                displaced_drag =
                    std::mem::replace(&mut new.drag_allocation, old.drag_allocation.take());
            }
            if new.offset != old.offset {
                new.offset = old.offset;
                new.revision += 1;
            }
        }
        self.controller = replacement.clone();
        self.generation = generation;
        #[cfg(debug_assertions)]
        drop(displaced_drag);
        true
    }

    /// Whether a jump or an explicit external driver retired this drag contact.
    #[doc(hidden)]
    #[must_use]
    pub fn was_contact_interrupted(&self) -> bool {
        self.origin == ActivityOrigin::Drag
            && self
                .controller
                .state
                .borrow()
                .interrupted_drag_generation
                .is_some_and(|generation| self.generation <= generation)
    }

    /// The pointer has ended; the same activity may continue ballistically.
    #[doc(hidden)]
    pub fn release_drag_contact(&self) {
        let mut state = self.controller.state.borrow_mut();
        if !state.activity_active || state.activity_generation != self.generation {
            return;
        }
        state.activity_has_drag_contact = false;
        #[cfg(debug_assertions)]
        let drag = state.drag_allocation.take();
        drop(state);
        #[cfg(debug_assertions)]
        drop(drag);
    }

    /// Records this activity's current velocity in logical pixels per
    /// second (Flutter `ScrollActivity.velocity`), read back through
    /// [`ScrollController::activity_velocity`]. Ignored once the token is
    /// stale; the value lapses when the bracket closes or is taken over.
    pub fn set_velocity(&self, velocity: f32) -> bool {
        let mut state = self.controller.state.borrow_mut();
        if !(state.activity_active && state.activity_generation == self.generation) {
            return false;
        }
        state.activity_velocity = velocity.is_finite().then_some((self.generation, velocity));
        true
    }

    /// Applies `delta` to the bracketed controller's offset — clamped to
    /// the current content bounds with the same commit semantics as
    /// [`ScrollController::jump_to`] — but only while this token still
    /// owns the open bracket.
    ///
    /// The commit (offset plus revision) is captured under the state
    /// lock and returned as an [`OwnedDrive`] snapshot before the
    /// `Update` notification runs. Callers verify tenure after the
    /// callbacks return: the token still current, and offset plus
    /// revision still equal to the snapshot. A listener jump, bounds
    /// change, or takeover is then visible as a post-callback
    /// difference — never absorbed into the driver's expected position.
    ///
    /// Returns `None` without touching anything when this token is
    /// stale (a newer activity took over, or the bracket closed). A
    /// same-value drive is a no-op like [`ScrollController::jump_to`]:
    /// the unchanged snapshot, no revision bump, no notification — so a
    /// listener jumping to the already-current position never disturbs
    /// the tenure. Non-finite deltas likewise drive nothing.
    pub fn drive(&self, delta: f32) -> Option<OwnedDrive> {
        self.drive_clamped(delta, 0., ClampedDriveMode::DirectDelta)
    }

    /// [`drive`](Self::drive) for a ballistic simulation moving at
    /// `velocity` (pixels per second). When the step reaches a content
    /// bound, the part past it is reported as an `Overscroll` carrying that
    /// velocity, as Flutter's `BallisticScrollActivity` reports hitting an
    /// edge (`OverscrollNotification.velocity`).
    pub fn drive_with_velocity(&self, delta: f32, velocity: f32) -> Option<OwnedDrive> {
        self.drive_clamped(delta, velocity, ClampedDriveMode::BallisticDelta)
    }

    /// Drives an exact absolute simulation sample. Unlike the incremental
    /// fling path, an attempt beyond the edge still reports overscroll
    /// when the position is already resting on that edge.
    #[doc(hidden)]
    pub fn drive_simulation_sample(&self, position: f32, velocity: f32) -> Option<OwnedDrive> {
        self.drive_clamped(position, velocity, ClampedDriveMode::AbsoluteSample)
    }

    fn drive_clamped(
        &self,
        motion: f32,
        velocity: f32,
        mode: ClampedDriveMode,
    ) -> Option<OwnedDrive> {
        let (committed, persistence, applied, overscroll) = {
            let mut state = self.controller.state.borrow_mut();
            if !(state.activity_active && state.activity_generation == self.generation) {
                return None;
            }
            let snapshot = || OwnedDrive {
                offset: state.offset,
                revision: state.revision,
            };
            if !motion.is_finite() {
                return Some(snapshot());
            }
            let absolute = matches!(mode, ClampedDriveMode::AbsoluteSample);
            let target = if absolute {
                motion
            } else {
                state.offset + motion
            };
            let min = state.min_offset;
            let max = state.max_offset;
            let was_outside = !(min..=max).contains(&state.offset);
            let directional = matches!(mode, ClampedDriveMode::BallisticDelta);
            // A shrink can leave a moving position beyond a new edge.
            // Reject further outward movement without teleporting it; let
            // an inward sample use the normal trajectory on its way back.
            let value = if directional && was_outside {
                clamping_position(state.offset, min, max, target)
            } else {
                target.clamp(min, max)
            };
            if value == state.offset {
                if (!absolute && !(directional && was_outside)) || target == value {
                    return Some(snapshot());
                }
                (snapshot(), None, 0., target - value)
            } else {
                let previous = state.offset;
                state.offset = value;
                state.pending_restored_offset = None;
                state.revision += 1;
                (
                    OwnedDrive {
                        offset: value,
                        revision: state.revision,
                    },
                    (min..=max)
                        .contains(&value)
                        .then(|| state.restoration_for_motion())
                        .flatten(),
                    value - previous,
                    target - value,
                )
            }
        };
        persist_scroll_offset(persistence, committed.offset);
        if applied != 0. {
            self.controller
                .dispatch_notification(ScrollNotificationType::Update, applied, 0.);
        }
        if overscroll != 0. {
            self.controller
                .dispatch_overscroll_with_velocity(applied, overscroll, velocity);
        }
        Some(committed)
    }

    /// [`drive`](Self::drive) without clamping to the content bounds, for a
    /// ballistic simulation that owns the overscroll (Flutter's
    /// `BouncingScrollSimulation` and the springs back from an extent).
    /// Positions beyond the bounds are transient presentation state: they
    /// are not persisted for restoration, and an `Overscroll` notification
    /// follows the `Update` while the position is outside the bounds.
    pub fn drive_unclamped(&self, delta: f32) -> Option<OwnedDrive> {
        let (committed, persistence, applied, overscroll) = {
            let mut state = self.controller.state.borrow_mut();
            if !(state.activity_active && state.activity_generation == self.generation) {
                return None;
            }
            let snapshot = || OwnedDrive {
                offset: state.offset,
                revision: state.revision,
            };
            if !delta.is_finite() || delta == 0. {
                return Some(snapshot());
            }
            let previous = state.offset;
            let value = previous + delta;
            state.offset = value;
            state.pending_restored_offset = None;
            state.revision += 1;
            let beyond = if value < state.min_offset {
                value - state.min_offset
            } else {
                (value - state.max_offset).max(0.)
            };
            // Flutter reports `OverscrollNotification` only for boundary
            // conditions that clamp, so bouncing positions report none.
            let clamps = !matches!(
                state.last_physics.unwrap_or_default().boundary,
                BoundaryPhysics::Bouncing { .. }
            );
            let overscroll = if clamps { beyond } else { 0. };
            (
                OwnedDrive {
                    offset: value,
                    revision: state.revision,
                },
                (beyond == 0.).then(|| state.restoration_for_motion()),
                value - previous,
                overscroll,
            )
        };
        if let Some(restoration) = persistence {
            persist_scroll_offset(restoration, committed.offset);
        }
        self.controller
            .dispatch_notification(ScrollNotificationType::Update, applied, 0.);
        if overscroll != 0. {
            self.controller.dispatch_notification(
                ScrollNotificationType::Overscroll,
                applied,
                overscroll,
            );
        }
        Some(committed)
    }

    /// Closes the bracket with one `End`, but only while this token is
    /// still current. Returns whether the `End` was emitted; stale
    /// tokens return `false` without touching a newer activity or an
    /// already-closed bracket. Consuming: each token finishes at most
    /// once by construction.
    pub fn finish(self) -> bool {
        self.controller
            .end_owned_or_current_activity(Some(self.generation), None)
    }

    /// Closes the owning drag with its physical release data, without a fling.
    #[doc(hidden)]
    pub fn finish_with_drag_details(self, details: ScrollDragDetails) -> bool {
        let details = matches!(details, ScrollDragDetails::End { .. }).then_some(details);
        self.controller
            .end_owned_or_current_activity(Some(self.generation), details)
    }
}

impl Drop for OwnedActivity {
    /// Silent teardown for an unfinished token: clears the bracket
    /// without notifying, but only while this token is still current —
    /// a stale drop can never cancel a newer activity.
    fn drop(&mut self) {
        let mut state = self.controller.state.borrow_mut();
        if !state.activity_active || state.activity_generation != self.generation {
            return;
        }
        state.activity_active = false;
        state.activity_user_direction = 0;
        if let Some(restoration) = &mut state.restoration {
            restoration.dirty = false;
        }
        #[cfg(debug_assertions)]
        let drag = state.drag_allocation.take();
        drop(state);
        #[cfg(debug_assertions)]
        drop(drag);
    }
}

/// How a scroll view dismisses the virtual keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ScrollViewKeyboardDismissBehavior {
    #[default]
    Manual,
    OnDrag,
}

pub use incular_core::DragStartBehavior;
