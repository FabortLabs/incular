use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

use incular_core::{ArenaId, Offset, PointerDeviceKind, time::Instant};

use crate::{
    controller::{ScrollController, ScrollState},
    metrics::ScrollMetrics,
};

type ScrollNotificationListener = Rc<dyn Fn(ScrollNotification) -> bool>;
pub(crate) type ScrollNotificationListeners = Rc<Vec<(u64, ScrollNotificationListener)>>;

/// Kind of normalized notification emitted by a [`ScrollController`].
///
/// The payload deliberately stays renderer-independent, so the same stream
/// can feed widgets, accessibility, tests, or an inspector panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScrollNotificationType {
    Start,
    Update,
    Overscroll,
    End,
    UserScroll,
    Metrics,
}

/// Physical gesture data for notifications driven directly by a drag.
/// Logical scrolling still uses the notification's own offset and delta.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScrollDragDetails {
    Start {
        source_time: Option<Instant>,
        global_position: Offset,
        local_position: Offset,
        kind: Option<PointerDeviceKind>,
    },
    Update {
        source_time: Option<Instant>,
        global_position: Offset,
        local_position: Offset,
        delta: Offset,
        primary_delta: Option<f32>,
        kind: PointerDeviceKind,
    },
    End {
        global_position: Offset,
        local_position: Offset,
        velocity: Offset,
        primary_velocity: Option<f32>,
    },
}

/// The retained viewport that dispatched a bubbling scroll notification.
/// It does not keep the viewport alive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScrollNotificationContext {
    tree: u64,
    viewport: ArenaId,
}

impl ScrollNotificationContext {
    #[doc(hidden)]
    #[must_use]
    pub const fn from_viewport(tree: u64, viewport: ArenaId) -> Self {
        Self { tree, viewport }
    }

    #[doc(hidden)]
    #[must_use]
    pub const fn viewport_in(self, tree: u64) -> Option<ArenaId> {
        if self.tree == tree {
            Some(self.viewport)
        } else {
            None
        }
    }
}

/// A scroll event paired with the complete current viewport metrics.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollNotification {
    pub kind: ScrollNotificationType,
    pub metrics: ScrollMetrics,
    pub delta: f32,
    pub overscroll: f32,
    /// The ballistic velocity (pixels per second, toward the end positive)
    /// with which a fling overscrolled; zero for drags and other kinds
    /// (Flutter's `OverscrollNotification.velocity`).
    pub velocity: f32,
    /// Where the drag driving this notification is, in the scrollable's
    /// coordinates; `None` when no drag drives it (Flutter's `dragDetails`
    /// position on `ScrollUpdateNotification` and `OverscrollNotification`).
    pub drag_position: Option<incular_core::Offset>,
    /// None for wheel, programmatic, and ballistic motion or metrics changes.
    pub drag_details: Option<ScrollDragDetails>,
    /// Nested viewport depth. Direct controller subscriptions observe depth
    /// zero; a widget bubbling adapter can increase it while forwarding.
    pub depth: usize,
    /// Source of the event when delivered through the widget tree. Direct
    /// controller listeners have no widget context.
    pub context: Option<ScrollNotificationContext>,
}

/// A geometry change from a viewport, not a scroll activity notification.
/// Typed widget listeners see this separately from [`ScrollNotification`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollMetricsNotification {
    pub metrics: ScrollMetrics,
    pub depth: usize,
    pub context: Option<ScrollNotificationContext>,
}

impl ScrollMetricsNotification {
    /// Adapts a geometry snapshot for an observer's scroll event stream.
    #[must_use]
    pub fn as_scroll_update(self) -> ScrollNotification {
        ScrollNotification {
            kind: ScrollNotificationType::Update,
            metrics: self.metrics,
            delta: 0.,
            overscroll: 0.,
            velocity: 0.,
            drag_position: None,
            drag_details: None,
            depth: self.depth,
            context: self.context,
        }
    }
}

/// RAII subscription returned by [`ScrollController::add_listener`].
pub struct ScrollNotificationSubscription {
    state: Weak<RefCell<ScrollState>>,
    id: u64,
}

impl Drop for ScrollNotificationSubscription {
    fn drop(&mut self) {
        let Some(state) = self.state.upgrade() else {
            return;
        };
        let removed = {
            let state = state.borrow();
            let mut slot = state.notification_listeners.borrow_mut();
            let Some(snapshot) = slot.as_mut() else {
                return;
            };
            let Some(index) = snapshot.iter().position(|(id, _)| *id == self.id) else {
                return;
            };
            let removed = Rc::make_mut(snapshot).remove(index);
            if snapshot.is_empty() {
                *slot = None;
            }
            removed
        };
        // Dropping captured values may itself drop another subscription.
        drop(removed);
    }
}

impl ScrollController {
    /// Observes a published position change once. Unlike a scroll
    /// notification listener, this does not receive activity boundaries,
    /// direction, metrics, or a repeated jump to the current offset.
    pub fn add_position_listener(
        &self,
        listener: impl Fn() + 'static,
    ) -> incular_core::ChangeNotifierSubscription {
        self.position_notifier().add_listener(listener)
    }

    fn position_notifier(&self) -> incular_core::ChangeNotifier {
        self.state
            .borrow_mut()
            .position_changes
            .get_or_insert_with(incular_core::ChangeNotifier::new)
            .clone()
    }

    /// Disposes the controller's position listeners across all clones.
    ///
    /// Its mounted viewport still owns and scrolls its position. The
    /// viewport's separate scroll notifications still bubble normally.
    ///
    /// # Panics
    /// Panics if already disposed or called from a position listener.
    pub fn dispose(&self) {
        self.position_notifier().dispose();
        #[cfg(debug_assertions)]
        {
            let allocation = self.state.borrow_mut()._allocation.take();
            drop(allocation);
        }
    }

    /// Subscribes to normalized scroll notifications. The returned handle
    /// removes the listener when dropped. Returning `true` stops dispatch to
    /// later listeners for the same scroll activity, matching Flutter's
    /// `NotificationListener` contract.
    #[must_use]
    pub fn add_notification_listener(
        &self,
        listener: impl Fn(ScrollNotification) -> bool + 'static,
    ) -> ScrollNotificationSubscription {
        self.subscribe_notification(false, listener)
    }

    /// Receives the owning viewport's own notifications before ancestor
    /// or external listeners can stop propagation.
    #[doc(hidden)]
    #[must_use]
    pub fn add_viewport_notification_listener(
        &self,
        listener: impl Fn(ScrollNotification) -> bool + 'static,
    ) -> ScrollNotificationSubscription {
        let expected = self.attachment_id();
        let state = Rc::downgrade(&self.state);
        self.subscribe_notification(true, move |notification| {
            let live = expected.is_some_and(|expected| {
                state.upgrade().is_some_and(|state| {
                    state
                        .borrow()
                        .metric_attachment
                        .is_some_and(|live| live.id == expected)
                })
            });
            live && listener(notification)
        })
    }

    fn subscribe_notification(
        &self,
        viewport_first: bool,
        listener: impl Fn(ScrollNotification) -> bool + 'static,
    ) -> ScrollNotificationSubscription {
        let mut state = self.state.borrow_mut();
        let id = state.next_notification_listener;
        state.next_notification_listener = id
            .checked_add(1)
            .expect("scroll notification listener identity space exhausted");
        let mut slot = state.notification_listeners.borrow_mut();
        let listeners = Rc::make_mut(slot.get_or_insert_with(Rc::default));
        let listener: ScrollNotificationListener = Rc::new(listener);
        if viewport_first {
            listeners.insert(0, (id, listener));
        } else {
            listeners.push((id, listener));
        }
        drop(slot);
        ScrollNotificationSubscription {
            state: Rc::downgrade(&self.state),
            id,
        }
    }

    /// Records the position of the drag driving the next notifications, in
    /// the scrollable's coordinates, or clears it. Retained scroll views set
    /// it around each drag update.
    pub fn set_drag_position(&self, position: Option<incular_core::Offset>) {
        self.state.borrow_mut().drag_position = position;
    }

    /// Attaches physical data to a single accepted drag update. A reentrant
    /// new activity cannot inherit the old drag's details.
    #[doc(hidden)]
    pub fn with_drag_update_details<T>(
        &self,
        details: ScrollDragDetails,
        drive: impl FnOnce() -> T,
    ) -> T {
        let ScrollDragDetails::Update { local_position, .. } = details else {
            return drive();
        };
        let (previous_position, previous_details) = {
            let mut state = self.state.borrow_mut();
            let generation = state.activity_generation;
            (
                state.drag_position.replace(local_position),
                state.drag_update_details.replace((generation, details)),
            )
        };
        let _restore = DragUpdateDelivery {
            state: &self.state,
            previous_position,
            previous_details,
        };
        drive()
    }

    /// Alias matching the usual controller listener spelling.
    #[must_use]
    pub fn add_listener(
        &self,
        listener: impl Fn(ScrollNotification) -> bool + 'static,
    ) -> ScrollNotificationSubscription {
        self.add_notification_listener(listener)
    }
}

impl ScrollController {
    pub(crate) fn dispatch_notification(
        &self,
        kind: ScrollNotificationType,
        delta: f32,
        overscroll: f32,
    ) {
        if kind == ScrollNotificationType::Update && delta != 0. {
            self.notify_position_changed();
        }
        self.dispatch_scroll_notification(kind, delta, overscroll);
    }

    pub(crate) fn notify_position_changed(&self) {
        let notifier = self.state.borrow().position_changes.clone();
        if let Some(notifier) = notifier
            && notifier.has_listeners()
        {
            notifier.notify_listeners();
        }
    }

    /// Sends only the bubbling lifecycle event when the position has
    /// already been published, or was corrected silently during layout.
    pub(crate) fn dispatch_scroll_notification(
        &self,
        kind: ScrollNotificationType,
        delta: f32,
        overscroll: f32,
    ) {
        self.dispatch_with_drag_details(kind, delta, overscroll, 0., None);
    }

    pub(crate) fn dispatch_with_drag_details(
        &self,
        kind: ScrollNotificationType,
        delta: f32,
        overscroll: f32,
        velocity: f32,
        explicit: Option<ScrollDragDetails>,
    ) {
        let (drag_position, drag_details) = {
            let state = self.state.borrow();
            let details = explicit.or_else(|| {
                let (generation, details) = state.drag_update_details?;
                (state.activity_active
                    && generation == state.activity_generation
                    && matches!(
                        kind,
                        ScrollNotificationType::Update | ScrollNotificationType::Overscroll
                    ))
                .then_some(details)
            });
            (state.drag_position, details)
        };
        self.send_notification(
            kind,
            delta,
            overscroll,
            velocity,
            (drag_position, drag_details),
        );
    }

    /// A programmatic jump may occur reentrantly inside a drag callback.
    /// Its own events have no pointer data even if an activity stays open.
    pub(crate) fn dispatch_programmatic_notification(
        &self,
        kind: ScrollNotificationType,
        delta: f32,
    ) {
        self.send_notification(kind, delta, 0., 0., (None, None));
    }

    fn send_notification(
        &self,
        kind: ScrollNotificationType,
        delta: f32,
        overscroll: f32,
        velocity: f32,
        (drag_position, drag_details): (Option<Offset>, Option<ScrollDragDetails>),
    ) {
        self.dispatch(ScrollNotification {
            kind,
            metrics: self.metrics(),
            delta,
            overscroll,
            velocity,
            drag_position,
            drag_details,
            depth: 0,
            context: None,
        });
    }

    /// An `Overscroll` from a fling moving at `velocity`.
    pub(crate) fn dispatch_overscroll_with_velocity(
        &self,
        delta: f32,
        overscroll: f32,
        velocity: f32,
    ) {
        self.dispatch_with_drag_details(
            ScrollNotificationType::Overscroll,
            delta,
            overscroll,
            velocity,
            None,
        );
    }

    fn dispatch(&self, notification: ScrollNotification) {
        // Take the snapshot before notifying either listener set. A callback
        // may edit the registry or dispatch again: the outer dispatch keeps
        // its original order, while a nested dispatch sees the current set.
        let listeners = self.state.borrow().notification_listeners.borrow().clone();
        self.changes.notify();
        if let Some(listeners) = listeners {
            for (_, listener) in listeners.iter() {
                if listener(notification) {
                    break;
                }
            }
        }
    }
}

struct DragUpdateDelivery<'a> {
    state: &'a RefCell<ScrollState>,
    previous_position: Option<Offset>,
    previous_details: Option<(u64, ScrollDragDetails)>,
}

impl Drop for DragUpdateDelivery<'_> {
    fn drop(&mut self) {
        let mut state = self.state.borrow_mut();
        state.drag_position = self.previous_position;
        state.drag_update_details = self.previous_details;
    }
}
