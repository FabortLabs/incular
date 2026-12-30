//! Typed, retained-local drag/drop bindings.
//!
//! A `DragDropContext` is generic over the payload and shared explicitly by
//! its [`Draggable`] sources and [`DragTarget`]s. There is no process-global
//! payload registry or untyped public `Any`: a target can only observe a
//! payload from the same typed context. A context exposes an optional
//! [`DragFeedback`] snapshot so an application can present it through its
//! existing `Overlay` while this crate remains navigation-independent.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::Axis;
use incular_core::{Offset, PRIMARY_POINTER_BUTTON, Size};

use crate::gestures::{HitTestBehavior, PointerDeviceKind, Velocity};
use crate::tree::RetainedState;
use crate::{
    BuildContext, ExcludeSemantics, IgnorePointer, OverlayPortal, Positioned, Stack, Widget,
};

#[derive(Clone)]
pub struct DragFeedback {
    pub position: Offset,
    pub child: Widget,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DragSessionId(u64);

impl DragSessionId {
    pub(crate) fn next() -> Self {
        thread_local! {
            static NEXT: Cell<u64> = const { Cell::new(0) };
        }
        NEXT.with(|next| {
            let value = next.get().checked_add(1).expect("too many drag sessions");
            next.set(value);
            Self(value)
        })
    }
}

/// Bridge from widgets to a mounted navigation Overlay. This keeps an
/// avatar in the real overlay entry order, independently of its source.
#[doc(hidden)]
#[derive(Clone)]
pub struct DragFeedbackHost(Rc<dyn Fn(Widget) -> DragFeedbackEntry>);

impl DragFeedbackHost {
    #[must_use]
    pub fn new(insert: impl Fn(Widget) -> DragFeedbackEntry + 'static) -> Self {
        Self(Rc::new(insert))
    }

    fn insert(&self, child: Widget) -> DragFeedbackEntry {
        (self.0)(child)
    }
}

/// A live overlay entry owned by a drag session.
#[doc(hidden)]
pub struct DragFeedbackEntry(Option<Box<dyn FnOnce()>>);

impl DragFeedbackEntry {
    #[must_use]
    pub fn new(remove: impl FnOnce() + 'static) -> Self {
        Self(Some(Box::new(remove)))
    }
}

impl Drop for DragFeedbackEntry {
    fn drop(&mut self) {
        if let Some(remove) = self.0.take() {
            remove();
        }
    }
}

struct DragState<T> {
    id: DragSessionId,
    source: Rc<Cell<u64>>,
    payload: Option<T>,
    anchor: Offset,
    position: Offset,
    pointer: Offset,
    feedback: Option<Widget>,
    feedback_entry: Option<ManagedDragFeedback>,
    source_mounted: bool,
}

struct ManagedDragFeedback {
    _entry: DragFeedbackEntry,
    revision: Rc<Cell<u64>>,
}

/// Typed local state shared by related drag sources and targets.
pub struct DragDropContext<T> {
    state: Rc<RefCell<Vec<DragState<T>>>>,
}
impl<T> Clone for DragDropContext<T> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
        }
    }
}
impl<T> Default for DragDropContext<T> {
    fn default() -> Self {
        Self::new()
    }
}
impl<T> DragDropContext<T> {
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: Rc::new(RefCell::new(Vec::new())),
        }
    }
    /// Returns the most recently started live feedback in this context.
    #[must_use]
    pub fn feedback(&self) -> Option<DragFeedback> {
        self.state.borrow().iter().rev().find_map(|drag| {
            drag.feedback.clone().map(|child| DragFeedback {
                position: drag.position - drag.anchor,
                child,
            })
        })
    }
    #[must_use]
    pub fn is_dragging(&self) -> bool {
        !self.state.borrow().is_empty()
    }
    fn id(&self) -> usize {
        Rc::as_ptr(&self.state) as usize
    }

    fn feedback_layers_for_source(
        &self,
        source: &Rc<Cell<u64>>,
        ignoring_pointer: bool,
        ignoring_semantics: bool,
    ) -> Vec<DragAvatarPlacement> {
        self.state
            .borrow()
            .iter()
            .filter(|drag| Rc::ptr_eq(&drag.source, source) && drag.feedback_entry.is_none())
            .filter_map(|drag| drag.feedback_placement(ignoring_pointer, ignoring_semantics))
            .collect()
    }
}

impl<T> DragState<T> {
    fn feedback_placement(
        &self,
        ignoring_pointer: bool,
        ignoring_semantics: bool,
    ) -> Option<DragAvatarPlacement> {
        let feedback = self.feedback.clone()?;
        let child = ExcludeSemantics::new(IgnorePointer::new(feedback).ignoring(ignoring_pointer))
            .excluding(ignoring_semantics)
            .into();
        Some(DragAvatarPlacement {
            id: self.id,
            position: self.position,
            anchor: self.anchor,
            child,
        })
    }
}

struct DragAvatarPlacement {
    id: DragSessionId,
    position: Offset,
    anchor: Offset,
    child: Widget,
}

impl DragAvatarPlacement {
    fn in_overlay(&self, view_to_overlay: incular_core::Transform) -> Widget {
        let origin = view_to_overlay.transform_point(self.position) - self.anchor;
        Widget::from(
            Positioned::new(self.child.clone())
                .left(origin.x)
                .top(origin.y),
        )
        .with_key(self.id.0)
    }
}

/// Where a drag currently is, as the retained tree needs it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragPosition {
    /// The point hit-tested for targets: the axis-restricted pointer plus
    /// `feedback_offset` (Flutter `globalPosition + feedbackOffset`).
    pub hit_point: Offset,
    /// The feedback's top-left (Flutter `_lastOffset`).
    pub feedback_origin: Offset,
}

pub trait RetainedDragSource {
    fn context_id(&self) -> usize;
    fn allows_buttons(&self, buttons: u32) -> bool {
        buttons == PRIMARY_POINTER_BUTTON
    }
    fn haptic_feedback_on_start(&self) -> bool {
        false
    }
    /// Flutter `Draggable.affinity`: the axis the gesture must move along to
    /// start a drag, `None` for any direction.
    fn affinity(&self) -> Option<Axis> {
        None
    }
    /// False once `maxSimultaneousDrags` drags are active.
    fn can_start(&self) -> bool {
        true
    }
    /// Flutter `DelayedMultiDragGestureRecognizer.delay`: the drag starts only
    /// after the press has lasted this long. `None` starts on movement.
    /// A finger may need a delay where a mouse does not.
    fn start_delay(&self, _kind: PointerDeviceKind) -> Option<Duration> {
        None
    }
    /// Computes the drag offset while the source's mounted context is live.
    fn anchor(&self, context: &BuildContext<'_>, position: Offset, local: Offset) -> Offset;
    fn root_overlay(&self) -> bool;
    /// Starts the avatar with the already-resolved feedback anchor.
    fn start(
        &self,
        session: DragSessionId,
        position: Offset,
        anchor: Offset,
        feedback_host: Option<DragFeedbackHost>,
    );
    /// Stops issuing callbacks that require the source to still be mounted.
    fn source_detached(&self, session: DragSessionId);
    fn update(&self, session: DragSessionId, position: Offset) -> Option<DragPosition>;
    /// The drag ended; `accepted` when a target took the payload.
    fn finish(&self, session: DragSessionId, accepted: bool, velocity: Velocity);
    fn cancel(&self, session: DragSessionId);
}
pub trait RetainedDragTarget {
    fn context_id(&self) -> usize;
    /// Offers the drag at the feedback's top-left.
    fn enter(&self, session: DragSessionId, offset: Offset) -> bool;
    /// `offset` is the feedback's top-left.
    fn update(&self, session: DragSessionId, offset: Offset);
    fn leave(&self, session: DragSessionId);
    fn drop_payload(&self, session: DragSessionId, offset: Offset);
    /// Whether [`Self::moved`] has a listener. The tree maps the pointer into
    /// the target only then.
    fn wants_position(&self) -> bool {
        false
    }
    /// Follows `update` with the pointer in the target's own coordinates.
    fn moved(&self, _session: DragSessionId, _local: Offset, _size: Size) {}
}

/// Where a drag is over a [`DragTarget`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragTargetMove<T> {
    pub data: T,
    /// The pointer in the target's own coordinates.
    pub local_position: Offset,
    /// The target's size.
    pub size: Size,
}

/// Flutter `DragAnchorStrategy`: where the feedback sits relative to the
/// pointer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DragAnchorStrategy {
    /// `childDragAnchorStrategy` (the default): the feedback starts where the
    /// child is and keeps the pointer's offset within it.
    #[default]
    Child,
    /// `pointerDragAnchorStrategy`: the feedback's top-left follows the
    /// pointer.
    Pointer,
}

/// Flutter `DraggableDetails`, reported when a drag ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DraggableDetails {
    /// Whether a [`DragTarget`] accepted the payload.
    pub was_accepted: bool,
    /// The release velocity, restricted to the draggable's axis.
    pub velocity: Velocity,
    /// The feedback's top-left when the drag ended.
    pub offset: Offset,
}

type DragFeedbackBuilder<T> = Rc<dyn Fn(Option<T>) -> Option<Widget>>;
type DragAnchorBuilder = Rc<dyn for<'a> Fn(&BuildContext<'a>, Offset, Offset) -> Offset>;

/// Typed retained drag source. Its payload stays within its supplied
/// `DragDropContext`, and may be previewed by an application overlay through
/// `DragDropContext::feedback`.
///
/// The drag starts once the pointer moves past the touch slop in any
/// direction (Flutter `ImmediateMultiDragGestureRecognizer`), or along
/// `affinity` when set.
#[derive(Clone)]
pub struct Draggable<T: Clone + 'static> {
    context: DragDropContext<T>,
    payload: Option<T>,
    child: Widget,
    hit_test_behavior: HitTestBehavior,
    child_when_dragging: Option<Widget>,
    feedback: Option<DragFeedbackBuilder<T>>,
    ignoring_feedback_pointer: bool,
    ignoring_feedback_semantics: bool,
    root_overlay: bool,
    axis: Option<Axis>,
    affinity: Option<Axis>,
    allowed_buttons_filter: Option<Rc<dyn Fn(u32) -> bool>>,
    feedback_offset: Offset,
    drag_anchor_strategy: DragAnchorStrategy,
    drag_anchor: Option<DragAnchorBuilder>,
    max_simultaneous_drags: Option<usize>,
    start_delay: Option<Duration>,
    touch_start_delay: Option<Duration>,
    haptic_feedback_on_start: bool,
    on_start: Option<Rc<dyn Fn(T)>>,
    on_drag_started: Option<Rc<dyn Fn()>>,
    on_end: Option<Rc<dyn Fn(T)>>,
    on_cancel: Option<Rc<dyn Fn(T)>>,
    on_drag_update: Option<Rc<dyn Fn(Offset)>>,
    on_drag_end: Option<Rc<dyn Fn(DraggableDetails)>>,
    on_drag_completed: Option<Rc<dyn Fn()>>,
    on_draggable_canceled: Option<Rc<dyn Fn(Velocity, Offset)>>,
}
impl<T: Clone + 'static> Draggable<T> {
    #[must_use]
    pub fn new(context: DragDropContext<T>, payload: T, child: impl Into<Widget>) -> Self {
        Self::with_data(context, Some(payload), child.into())
    }

    /// Creates a drag source with no payload. A target can still accept the
    /// drag, but its typed move and drop handlers are not called.
    #[must_use]
    pub fn without_data(context: DragDropContext<T>, child: impl Into<Widget>) -> Self {
        Self::with_data(context, None, child.into())
    }

    fn with_data(context: DragDropContext<T>, payload: Option<T>, child: Widget) -> Self {
        Self {
            context,
            payload,
            child,
            hit_test_behavior: HitTestBehavior::DeferToChild,
            child_when_dragging: None,
            feedback: None,
            ignoring_feedback_pointer: true,
            ignoring_feedback_semantics: true,
            root_overlay: false,
            axis: None,
            affinity: None,
            allowed_buttons_filter: None,
            feedback_offset: Offset::ZERO,
            drag_anchor_strategy: DragAnchorStrategy::Child,
            drag_anchor: None,
            max_simultaneous_drags: None,
            start_delay: None,
            touch_start_delay: None,
            haptic_feedback_on_start: false,
            on_start: None,
            on_drag_started: None,
            on_end: None,
            on_cancel: None,
            on_drag_update: None,
            on_drag_end: None,
            on_drag_completed: None,
            on_draggable_canceled: None,
        }
    }
    #[must_use]
    pub fn feedback(mut self, builder: impl Fn(T) -> Widget + 'static) -> Self {
        self.feedback = Some(Rc::new(move |data| data.map(&builder)));
        self
    }
    /// Shows the same feedback regardless of whether this source carries data.
    #[must_use]
    pub fn feedback_widget(mut self, widget: impl Into<Widget>) -> Self {
        let widget = widget.into();
        self.feedback = Some(Rc::new(move |_| Some(widget.clone())));
        self
    }
    /// Whether empty parts of the source opt into pointer hit testing.
    #[must_use]
    pub fn hit_test_behavior(mut self, behavior: HitTestBehavior) -> Self {
        self.hit_test_behavior = behavior;
        self
    }
    #[must_use]
    pub const fn configured_hit_test_behavior(&self) -> HitTestBehavior {
        self.hit_test_behavior
    }
    /// Whether the drag avatar ignores pointer hits. Defaults to true.
    #[must_use]
    pub fn ignoring_feedback_pointer(mut self, ignoring: bool) -> Self {
        self.ignoring_feedback_pointer = ignoring;
        self
    }
    /// Whether the drag avatar is excluded from accessibility. Defaults to true.
    #[must_use]
    pub fn ignoring_feedback_semantics(mut self, ignoring: bool) -> Self {
        self.ignoring_feedback_semantics = ignoring;
        self
    }
    /// Shown in place of the child while a drag is active.
    #[must_use]
    pub fn child_when_dragging(mut self, child: impl Into<Widget>) -> Self {
        self.child_when_dragging = Some(child.into());
        self
    }
    /// Displays feedback in the root overlay rather than the nearest overlay.
    #[must_use]
    pub fn root_overlay(mut self, root: bool) -> Self {
        self.root_overlay = root;
        self
    }
    /// Restricts the feedback's movement to one axis (Flutter `axis`).
    #[must_use]
    pub fn axis(mut self, axis: Axis) -> Self {
        self.axis = Some(axis);
        self
    }
    /// Starts the drag only for movement along this axis (Flutter
    /// `affinity`), leaving the other axis to enclosing scrollables.
    #[must_use]
    pub fn affinity(mut self, axis: Axis) -> Self {
        self.affinity = Some(axis);
        self
    }
    /// Filters the entire button mask of an initiating press. By default
    /// only the primary button, without any other buttons, starts a drag.
    #[must_use]
    pub fn allowed_buttons_filter(mut self, filter: impl Fn(u32) -> bool + 'static) -> Self {
        self.allowed_buttons_filter = Some(Rc::new(filter));
        self
    }
    /// Offsets the point hit-tested for targets from the pointer.
    #[must_use]
    pub fn feedback_offset(mut self, offset: Offset) -> Self {
        self.feedback_offset = offset;
        self
    }
    #[must_use]
    pub fn drag_anchor_strategy(mut self, strategy: DragAnchorStrategy) -> Self {
        self.drag_anchor_strategy = strategy;
        self.drag_anchor = None;
        self
    }

    /// Resolves a custom anchor once when a drag begins. Receives the mounted
    /// source context and the original press in view and source-local
    /// coordinates. The returned offset is relative to the feedback's origin.
    #[must_use]
    pub fn drag_anchor_with(
        mut self,
        anchor: impl for<'a> Fn(&BuildContext<'a>, Offset, Offset) -> Offset + 'static,
    ) -> Self {
        self.drag_anchor = Some(Rc::new(anchor));
        self
    }
    /// Limits concurrent drags; `0` disables dragging. Unlimited by default.
    #[must_use]
    pub fn max_simultaneous_drags(mut self, max: usize) -> Self {
        self.max_simultaneous_drags = Some(max);
        self
    }
    /// Starts the drag at once with a mouse or pen, but only after a finger
    /// has been held for `delay`, so that a swipe still scrolls. Flutter needs
    /// a different widget for each of the two.
    #[must_use]
    pub fn touch_start_delay(mut self, delay: Duration) -> Self {
        self.touch_start_delay = Some(delay);
        self
    }
    /// Starts the drag only after the press has been held for `delay` within
    /// slop (Flutter `LongPressDraggable` uses `kLongPressTimeout`).
    #[must_use]
    pub fn start_delay(mut self, delay: Duration) -> Self {
        self.start_delay = Some(delay);
        self
    }
    /// Reports start with the payload when one is present.
    #[must_use]
    pub fn on_start(mut self, callback: impl Fn(T) + 'static) -> Self {
        self.on_start = Some(Rc::new(callback));
        self
    }
    /// Flutter `onDragStarted`, including for a drag without data.
    #[must_use]
    pub fn on_drag_started(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_drag_started = Some(Rc::new(callback));
        self
    }
    /// Called when the pointer is released, whether or not a target
    /// accepted the payload; not called when the pointer is cancelled.
    #[must_use]
    pub fn on_end(mut self, callback: impl Fn(T) + 'static) -> Self {
        self.on_end = Some(Rc::new(callback));
        self
    }
    /// Called when the platform cancels the pointer during a drag.
    #[must_use]
    pub fn on_cancel(mut self, callback: impl Fn(T) + 'static) -> Self {
        self.on_cancel = Some(Rc::new(callback));
        self
    }
    /// Flutter `onDragUpdate`: the restricted movement since the last update.
    /// Reports the original pointer delta when the avatar actually moves.
    /// Restricting an axis changes the movement, not the reported delta.
    #[must_use]
    pub fn on_drag_update(mut self, callback: impl Fn(Offset) + 'static) -> Self {
        self.on_drag_update = Some(Rc::new(callback));
        self
    }
    /// Flutter `onDragEnd`: every finished drag, including cancelled ones.
    #[must_use]
    pub fn on_drag_end(mut self, callback: impl Fn(DraggableDetails) + 'static) -> Self {
        self.on_drag_end = Some(Rc::new(callback));
        self
    }
    /// Flutter `onDragCompleted`: a target accepted the payload.
    #[must_use]
    pub fn on_drag_completed(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_drag_completed = Some(Rc::new(callback));
        self
    }
    /// Flutter `onDraggableCanceled`: the drag ended without a target
    /// accepting it, with the release velocity and feedback top-left.
    #[must_use]
    pub fn on_draggable_canceled(mut self, callback: impl Fn(Velocity, Offset) + 'static) -> Self {
        self.on_draggable_canceled = Some(Rc::new(callback));
        self
    }
}
#[derive(Clone)]
struct DragSourceCallbacks<T: Clone + 'static> {
    on_end: Option<Rc<dyn Fn(T)>>,
    on_cancel: Option<Rc<dyn Fn(T)>>,
    on_drag_update: Option<Rc<dyn Fn(Offset)>>,
    on_drag_end: Option<Rc<dyn Fn(DraggableDetails)>>,
    on_drag_completed: Option<Rc<dyn Fn()>>,
    on_draggable_canceled: Option<Rc<dyn Fn(Velocity, Offset)>>,
}

impl<T: Clone + 'static> Draggable<T> {
    fn live_callbacks(&self) -> DragSourceCallbacks<T> {
        DragSourceCallbacks {
            on_end: self.on_end.clone(),
            on_cancel: self.on_cancel.clone(),
            on_drag_update: self.on_drag_update.clone(),
            on_drag_end: self.on_drag_end.clone(),
            on_drag_completed: self.on_drag_completed.clone(),
            on_draggable_canceled: self.on_draggable_canceled.clone(),
        }
    }
}

struct MountedDragSource<T: Clone + 'static> {
    active: Cell<usize>,
    /// Changes the drag-dependent child and identifies the source's avatars.
    revision: Rc<Cell<u64>>,
    callbacks: RefCell<DragSourceCallbacks<T>>,
}

impl<T: Clone + 'static> RetainedState for MountedDragSource<T> {
    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}
}

struct DragSourceBinding<T: Clone + 'static> {
    context: DragDropContext<T>,
    payload: Option<T>,
    feedback: Option<DragFeedbackBuilder<T>>,
    ignoring_feedback_pointer: bool,
    ignoring_feedback_semantics: bool,
    root_overlay: bool,
    axis: Option<Axis>,
    affinity: Option<Axis>,
    allowed_buttons_filter: Option<Rc<dyn Fn(u32) -> bool>>,
    feedback_offset: Offset,
    drag_anchor_strategy: DragAnchorStrategy,
    drag_anchor: Option<DragAnchorBuilder>,
    max_simultaneous_drags: Option<usize>,
    start_delay: Option<Duration>,
    touch_start_delay: Option<Duration>,
    haptic_feedback_on_start: bool,
    on_start: Option<Rc<dyn Fn(T)>>,
    on_drag_started: Option<Rc<dyn Fn()>>,
    mount: Rc<MountedDragSource<T>>,
}
impl<T: Clone + 'static> DragSourceBinding<T> {
    /// Flutter `_restrictAxis`.
    fn restrict(&self, offset: Offset) -> Offset {
        match self.axis {
            None => offset,
            Some(Axis::Horizontal) => Offset::new(offset.x, 0.),
            Some(Axis::Vertical) => Offset::new(0., offset.y),
        }
    }
    fn set_active(&self, active: usize) {
        self.mount.active.set(active);
        self.mount
            .revision
            .set(self.mount.revision.get().wrapping_add(1));
    }
    fn end(&self, session: DragSessionId, accepted: bool, velocity: Velocity) -> Option<bool> {
        let drag = {
            let mut state = self.context.state.borrow_mut();
            let index = state.iter().position(|drag| drag.id == session)?;
            state.remove(index)
        };
        let offset = drag.position - drag.anchor;
        let source_mounted = drag.source_mounted;
        // Removing an overlay entry notifies the owning overlay. Drop the
        // entry without holding the context's mutable drag-state borrow.
        drop(drag);
        self.set_active(self.mount.active.get().saturating_sub(1));
        if source_mounted {
            let callback = self.mount.callbacks.borrow().on_drag_end.clone();
            if let Some(callback) = callback {
                callback(DraggableDetails {
                    was_accepted: accepted,
                    velocity,
                    offset,
                });
            }
        }
        if accepted {
            let callback = self.mount.callbacks.borrow().on_drag_completed.clone();
            if let Some(callback) = callback {
                callback();
            }
        } else {
            let callback = self.mount.callbacks.borrow().on_draggable_canceled.clone();
            if let Some(callback) = callback {
                callback(velocity, offset);
            }
        }
        Some(source_mounted)
    }

    fn overlay_avatar(&self, session: DragSessionId, revision: Rc<Cell<u64>>) -> Widget {
        let weak = Rc::downgrade(&self.context.state);
        let ignoring_pointer = self.ignoring_feedback_pointer;
        let ignoring_semantics = self.ignoring_feedback_semantics;
        Widget::stateful_builder(revision, move |_| {
            let Some(state) = weak.upgrade() else {
                return crate::SizedBox::shrink().into();
            };
            let avatar = state
                .borrow()
                .iter()
                .find(|drag| drag.id == session)
                .and_then(|drag| drag.feedback_placement(ignoring_pointer, ignoring_semantics));
            let Some(avatar) = avatar else {
                return crate::SizedBox::shrink().into();
            };
            // This portal is inside the actual owning Overlay entry, not
            // below the draggable. It tracks the host's paint coordinates
            // even if the source moves or unmounts.
            OverlayPortal::new(crate::SizedBox::shrink())
                .presentation(incular_config::TransientPresentation::Overlay)
                .show(true)
                .overlay_child_geometry_builder(move |_, geometry| {
                    let view_to_overlay = geometry
                        .and_then(|geometry| geometry.view_to_overlay)
                        .unwrap_or(incular_core::Transform::IDENTITY);
                    Stack::new([avatar.in_overlay(view_to_overlay)]).into()
                })
                .into()
        })
    }
}
impl<T: Clone + 'static> RetainedDragSource for DragSourceBinding<T> {
    fn context_id(&self) -> usize {
        self.context.id()
    }
    fn allows_buttons(&self, buttons: u32) -> bool {
        self.allowed_buttons_filter
            .as_ref()
            .map_or(buttons == PRIMARY_POINTER_BUTTON, |filter| filter(buttons))
    }
    fn affinity(&self) -> Option<Axis> {
        self.affinity
    }
    fn start_delay(&self, kind: PointerDeviceKind) -> Option<Duration> {
        self.start_delay.or(self
            .touch_start_delay
            .filter(|_| kind == PointerDeviceKind::Touch))
    }
    fn haptic_feedback_on_start(&self) -> bool {
        // A finger that held still feels when the drag starts.
        self.haptic_feedback_on_start || self.touch_start_delay.is_some()
    }
    fn can_start(&self) -> bool {
        self.max_simultaneous_drags
            .is_none_or(|max| self.mount.active.get() < max)
    }
    fn anchor(&self, context: &BuildContext<'_>, position: Offset, local: Offset) -> Offset {
        if let Some(resolve) = &self.drag_anchor {
            return resolve(context, position, local);
        }
        match self.drag_anchor_strategy {
            DragAnchorStrategy::Child => local,
            DragAnchorStrategy::Pointer => Offset::ZERO,
        }
    }

    fn root_overlay(&self) -> bool {
        self.root_overlay
    }

    fn start(
        &self,
        session: DragSessionId,
        position: Offset,
        anchor: Offset,
        feedback_host: Option<DragFeedbackHost>,
    ) {
        self.set_active(self.mount.active.get() + 1);
        let feedback = self
            .feedback
            .as_ref()
            .and_then(|builder| builder(self.payload.clone()));
        let has_feedback = feedback.is_some();
        self.context.state.borrow_mut().push(DragState {
            id: session,
            source: self.mount.revision.clone(),
            payload: self.payload.clone(),
            anchor,
            position,
            pointer: position,
            feedback,
            feedback_entry: None,
            source_mounted: true,
        });
        if has_feedback && let Some(host) = feedback_host {
            let revision = Rc::new(Cell::new(0));
            let entry = host.insert(self.overlay_avatar(session, revision.clone()));
            if let Some(drag) = self
                .context
                .state
                .borrow_mut()
                .iter_mut()
                .find(|drag| drag.id == session)
            {
                drag.feedback_entry = Some(ManagedDragFeedback {
                    _entry: entry,
                    revision,
                });
            }
        }
        if let Some(callback) = &self.on_drag_started {
            callback();
        }
        if let (Some(callback), Some(payload)) = (&self.on_start, &self.payload) {
            callback(payload.clone());
        }
    }
    fn source_detached(&self, session: DragSessionId) {
        if let Some(drag) = self
            .context
            .state
            .borrow_mut()
            .iter_mut()
            .find(|drag| drag.id == session)
        {
            drag.source_mounted = false;
        }
    }

    fn update(&self, session: DragSessionId, pointer: Offset) -> Option<DragPosition> {
        let (delta, moved, position, feedback_origin, source_mounted) = {
            let mut state = self.context.state.borrow_mut();
            let drag = state.iter_mut().find(|drag| drag.id == session)?;
            let delta = pointer - drag.pointer;
            let old = drag.position;
            drag.pointer = pointer;
            drag.position = old + self.restrict(delta);
            let moved = drag.position != old;
            if moved && drag.feedback.is_some() {
                // A managed entry animates independently. Only fallback
                // feedback needs to rebuild the draggable's own subtree.
                let revision = drag
                    .feedback_entry
                    .as_ref()
                    .map_or(&self.mount.revision, |entry| &entry.revision);
                revision.set(revision.get().wrapping_add(1));
            }
            (
                delta,
                moved,
                drag.position,
                drag.position - drag.anchor,
                drag.source_mounted,
            )
        };
        if moved && source_mounted {
            let callback = self.mount.callbacks.borrow().on_drag_update.clone();
            if let Some(callback) = callback {
                callback(delta);
            }
        }
        Some(DragPosition {
            hit_point: position + self.feedback_offset,
            feedback_origin,
        })
    }
    fn finish(&self, session: DragSessionId, accepted: bool, velocity: Velocity) {
        let velocity = Velocity::new(self.restrict(velocity.pixels_per_second));
        if self.end(session, accepted, velocity) == Some(true) {
            let callback = self.mount.callbacks.borrow().on_end.clone();
            if let (Some(callback), Some(payload)) = (callback, &self.payload) {
                callback(payload.clone());
            }
        }
    }
    fn cancel(&self, session: DragSessionId) {
        if self.end(session, false, Velocity::ZERO) == Some(true) {
            let callback = self.mount.callbacks.borrow().on_cancel.clone();
            if let (Some(callback), Some(payload)) = (callback, &self.payload) {
                callback(payload.clone());
            }
        }
    }
}
impl<T: Clone + 'static> From<Draggable<T>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Draggable<T>) -> Self {
        let initial_callbacks = value.live_callbacks();
        Widget::mount_scoped_builder(
            move |_| MountedDragSource {
                active: Cell::new(0),
                revision: Rc::new(Cell::new(0)),
                callbacks: RefCell::new(initial_callbacks.clone()),
            },
            move |mount, _| mount.build(value.clone()),
        )
    }
}

impl<T: Clone + 'static> MountedDragSource<T> {
    fn build(self: &Rc<Self>, value: Draggable<T>) -> Widget {
        // An active avatar retains its starting payload and feedback. Source
        // callbacks and the replacement child still belong to the live mount.
        self.callbacks.replace(value.live_callbacks());
        let revision = self.revision.clone();
        let child = match value.child_when_dragging {
            None => value.child,
            Some(when_dragging) => {
                let mount = self.clone();
                let child = value.child;
                Widget::stateful_builder(revision.clone(), move |_| {
                    if mount.active.get() == 0 {
                        child.clone()
                    } else {
                        when_dragging.clone()
                    }
                })
            }
        };
        // Flutter `Draggable` inserts the feedback into the `Overlay` at the
        // pointer while a drag is active. The framework presents it through an
        // overlay portal over the child, positioned at the feedback's top-left
        // with separately configurable pointer and semantics exclusions.
        let child = if value.feedback.is_some() {
            let context = value.context.clone();
            let source = revision.clone();
            Widget::stateful_builder(revision.clone(), move |_| {
                let portal = OverlayPortal::new(child.clone())
                    .presentation(incular_config::TransientPresentation::Overlay)
                    .root_overlay(value.root_overlay);
                let avatars = context.feedback_layers_for_source(
                    &source,
                    value.ignoring_feedback_pointer,
                    value.ignoring_feedback_semantics,
                );
                if avatars.is_empty() {
                    portal.into()
                } else {
                    portal
                        .show(true)
                        .overlay_child_geometry_builder(move |_, geometry| {
                            let view_to_overlay = geometry
                                .and_then(|geometry| geometry.view_to_overlay)
                                .unwrap_or(incular_core::Transform::IDENTITY);
                            Stack::new(
                                avatars
                                    .iter()
                                    .map(|avatar| avatar.in_overlay(view_to_overlay)),
                            )
                            .into()
                        })
                        .into()
                }
            })
        } else {
            child
        };
        Widget::draggable(
            Rc::new(DragSourceBinding {
                context: value.context,
                payload: value.payload,
                feedback: value.feedback,
                ignoring_feedback_pointer: value.ignoring_feedback_pointer,
                ignoring_feedback_semantics: value.ignoring_feedback_semantics,
                root_overlay: value.root_overlay,
                axis: value.axis,
                affinity: value.affinity,
                allowed_buttons_filter: value.allowed_buttons_filter,
                feedback_offset: value.feedback_offset,
                drag_anchor_strategy: value.drag_anchor_strategy,
                drag_anchor: value.drag_anchor,
                max_simultaneous_drags: value.max_simultaneous_drags,
                start_delay: value.start_delay,
                touch_start_delay: value.touch_start_delay,
                haptic_feedback_on_start: value.haptic_feedback_on_start,
                on_start: value.on_start,
                on_drag_started: value.on_drag_started,
                mount: self.clone(),
            }),
            value.hit_test_behavior,
            child,
        )
    }
}

/// Payloads a [`DragTarget`] builder sees (Flutter `_candidateAvatars` and
/// `_rejectedAvatars`), with the revision that rebuilds the child when either
/// list changes.
struct MountedDragTarget<T: Clone + 'static> {
    candidates: RefCell<Vec<(DragSessionId, Option<T>)>>,
    rejected: RefCell<Vec<(DragSessionId, Option<T>)>>,
    revision: Rc<Cell<u64>>,
    callbacks: RefCell<DragTargetCallbacks<T>>,
}

impl<T: Clone + 'static> RetainedState for MountedDragTarget<T> {
    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}
}

impl<T: Clone + 'static> MountedDragTarget<T> {
    fn changed(&self) {
        self.revision.set(self.revision.get().wrapping_add(1));
    }
}

/// The payload and current feedback origin offered to a drag target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragTargetDetails<T> {
    pub data: T,
    pub offset: Offset,
}

#[derive(Clone)]
enum DragAdmission<T> {
    Payload(Rc<dyn Fn(Option<T>) -> bool>),
    Details(Rc<dyn Fn(DragTargetDetails<T>) -> bool>),
}

type NullableDragTargetBuilder<T> = Rc<dyn Fn(Vec<Option<T>>, Vec<Option<T>>) -> Widget>;

#[derive(Clone)]
enum DragTargetBuilder<T> {
    Typed(Rc<dyn Fn(Vec<T>, Vec<T>) -> Widget>),
    Nullable(NullableDragTargetBuilder<T>),
}

/// Typed drop target for the same local `DragDropContext` as its sources.
///
/// A target is entered by every drag target under the pointer, innermost first,
/// up to the first one that accepts the payload (Flutter `DragTarget`). A
/// target that rejects the payload is still entered: it receives `on_update`
/// and `on_leave`, but not the drop.
#[derive(Clone)]
pub struct DragTarget<T: Clone + 'static> {
    context: DragDropContext<T>,
    child: Widget,
    hit_test_behavior: HitTestBehavior,
    builder: Option<DragTargetBuilder<T>>,
    on_will_accept: Option<DragAdmission<T>>,
    on_enter: Option<Rc<dyn Fn(T)>>,
    on_leave: Option<Rc<dyn Fn(Option<T>)>>,
    on_update: Option<Rc<dyn Fn(T, Offset)>>,
    on_drop: Option<Rc<dyn Fn(T)>>,
    on_accept_with_details: Option<Rc<dyn Fn(T, Offset)>>,
    on_move: Option<Rc<dyn Fn(DragTargetMove<T>)>>,
}
impl<T: Clone + 'static> DragTarget<T> {
    #[must_use]
    pub fn new(context: DragDropContext<T>, child: impl Into<Widget>) -> Self {
        Self {
            context,
            child: child.into(),
            hit_test_behavior: HitTestBehavior::Translucent,
            builder: None,
            on_will_accept: None,
            on_enter: None,
            on_leave: None,
            on_update: None,
            on_drop: None,
            on_accept_with_details: None,
            on_move: None,
        }
    }
    /// Flutter `DragTarget.builder`: builds the child from the candidate
    /// payloads (accepted by `on_will_accept`) and the rejected payloads, and
    /// rebuilds whenever either list changes. Only present payloads are
    /// included. To observe payload-less drags, use [Self::nullable_builder].
    #[must_use]
    pub fn builder(
        context: DragDropContext<T>,
        builder: impl Fn(Vec<T>, Vec<T>) -> Widget + 'static,
    ) -> Self {
        Self {
            builder: Some(DragTargetBuilder::Typed(Rc::new(builder))),
            ..Self::new(context, crate::SizedBox::shrink())
        }
    }
    /// Builds from both hover lists, preserving entries for drags without data.
    #[must_use]
    pub fn nullable_builder(
        context: DragDropContext<T>,
        builder: impl Fn(Vec<Option<T>>, Vec<Option<T>>) -> Widget + 'static,
    ) -> Self {
        Self {
            builder: Some(DragTargetBuilder::Nullable(Rc::new(builder))),
            ..Self::new(context, crate::SizedBox::shrink())
        }
    }
    /// Tests a present payload. A drag without data is rejected if this
    /// predicate is installed; use [Self::on_will_accept_optional] to decide
    /// whether to accept it.
    #[must_use]
    pub fn on_will_accept(self, callback: impl Fn(T) -> bool + 'static) -> Self {
        self.on_will_accept_optional(move |data| data.is_some_and(&callback))
    }
    /// Accepts or rejects a drag, including one with no payload.
    ///
    /// # Panics
    /// Panics if a details-based acceptance predicate is already configured.
    #[must_use]
    pub fn on_will_accept_optional(
        mut self,
        callback: impl Fn(Option<T>) -> bool + 'static,
    ) -> Self {
        assert!(
            !matches!(self.on_will_accept, Some(DragAdmission::Details(_))),
            "a DragTarget cannot use both payload and details acceptance predicates"
        );
        self.on_will_accept = Some(DragAdmission::Payload(Rc::new(callback)));
        self
    }
    /// Decides using the payload and the feedback's top-left at target entry.
    /// A drag without data is rejected without calling this predicate.
    ///
    /// # Panics
    /// Panics if a payload-based acceptance predicate is already configured.
    #[must_use]
    pub fn on_will_accept_with_details(
        mut self,
        callback: impl Fn(DragTargetDetails<T>) -> bool + 'static,
    ) -> Self {
        assert!(
            !matches!(self.on_will_accept, Some(DragAdmission::Payload(_))),
            "a DragTarget cannot use both payload and details acceptance predicates"
        );
        self.on_will_accept = Some(DragAdmission::Details(Rc::new(callback)));
        self
    }
    /// Controls how the target joins the drag hit path. The default is
    /// translucent: the target is offered a drag without hiding targets
    /// behind it when its children did not accept the hit.
    #[must_use]
    pub fn hit_test_behavior(mut self, behavior: HitTestBehavior) -> Self {
        self.hit_test_behavior = behavior;
        self
    }
    #[must_use]
    pub const fn configured_hit_test_behavior(&self) -> HitTestBehavior {
        self.hit_test_behavior
    }
    #[must_use]
    pub fn on_enter(mut self, callback: impl Fn(T) + 'static) -> Self {
        self.on_enter = Some(Rc::new(callback));
        self
    }
    #[must_use]
    pub fn on_leave(self, callback: impl Fn(T) + 'static) -> Self {
        self.on_leave_optional(move |data| {
            if let Some(data) = data {
                callback(data);
            }
        })
    }
    /// Reports departures even when the drag carries no data.
    #[must_use]
    pub fn on_leave_optional(mut self, callback: impl Fn(Option<T>) + 'static) -> Self {
        self.on_leave = Some(Rc::new(callback));
        self
    }
    /// Reports the pointer in the target's own coordinates as a drag enters
    /// and moves over it, so that one target can tell which of its parts is
    /// under the pointer. Like [`Self::on_update`], a target that rejects the
    /// payload hears it too.
    #[must_use]
    pub fn on_move(mut self, callback: impl Fn(DragTargetMove<T>) + 'static) -> Self {
        self.on_move = Some(Rc::new(callback));
        self
    }
    /// Flutter `onMove`: the payload and the feedback's top-left.
    #[must_use]
    pub fn on_update(mut self, callback: impl Fn(T, Offset) + 'static) -> Self {
        self.on_update = Some(Rc::new(callback));
        self
    }
    #[must_use]
    pub fn on_drop(mut self, callback: impl Fn(T) + 'static) -> Self {
        self.on_drop = Some(Rc::new(callback));
        self
    }
    /// Flutter `onAcceptWithDetails`: the payload and the feedback's
    /// top-left where it was dropped.
    #[must_use]
    pub fn on_accept_with_details(mut self, callback: impl Fn(T, Offset) + 'static) -> Self {
        self.on_accept_with_details = Some(Rc::new(callback));
        self
    }
}
#[derive(Clone)]
struct DragTargetCallbacks<T: Clone + 'static> {
    on_will_accept: Option<DragAdmission<T>>,
    on_enter: Option<Rc<dyn Fn(T)>>,
    on_leave: Option<Rc<dyn Fn(Option<T>)>>,
    on_update: Option<Rc<dyn Fn(T, Offset)>>,
    on_drop: Option<Rc<dyn Fn(T)>>,
    on_accept_with_details: Option<Rc<dyn Fn(T, Offset)>>,
    on_move: Option<Rc<dyn Fn(DragTargetMove<T>)>>,
}

impl<T: Clone + 'static> DragTarget<T> {
    fn live_callbacks(&self) -> DragTargetCallbacks<T> {
        DragTargetCallbacks {
            on_will_accept: self.on_will_accept.clone(),
            on_enter: self.on_enter.clone(),
            on_leave: self.on_leave.clone(),
            on_update: self.on_update.clone(),
            on_drop: self.on_drop.clone(),
            on_accept_with_details: self.on_accept_with_details.clone(),
            on_move: self.on_move.clone(),
        }
    }
}

struct DragTargetBinding<T: Clone + 'static> {
    context: DragDropContext<T>,
    hover: Rc<MountedDragTarget<T>>,
}
impl<T: Clone + 'static> DragTargetBinding<T> {
    fn payload(&self, session: DragSessionId) -> Option<Option<T>> {
        self.context
            .state
            .borrow()
            .iter()
            .find(|drag| drag.id == session)
            .map(|drag| drag.payload.clone())
    }
    fn remove_hover(&self, session: DragSessionId) -> bool {
        for entries in [&self.hover.candidates, &self.hover.rejected] {
            let mut entries = entries.borrow_mut();
            if let Some(index) = entries.iter().position(|(id, _)| *id == session) {
                entries.remove(index);
                self.hover.changed();
                return true;
            }
        }
        false
    }
}
impl<T: Clone + 'static> RetainedDragTarget for DragTargetBinding<T> {
    fn context_id(&self) -> usize {
        self.context.id()
    }
    /// Flutter `didEnter`: `onWillAccept` sorts the payload into the candidate
    /// or rejected list. Only a candidate reports `onEnter`.
    fn enter(&self, session: DragSessionId, offset: Offset) -> bool {
        let Some(payload) = self.payload(session) else {
            return false;
        };
        let admission = self.hover.callbacks.borrow().on_will_accept.clone();
        let accepts = match admission {
            None => true,
            Some(DragAdmission::Payload(callback)) => callback(payload.clone()),
            Some(DragAdmission::Details(callback)) => payload
                .clone()
                .is_some_and(|data| callback(DragTargetDetails { data, offset })),
        };
        if accepts {
            self.hover
                .candidates
                .borrow_mut()
                .push((session, payload.clone()));
            let callback = self.hover.callbacks.borrow().on_enter.clone();
            if let (Some(callback), Some(payload)) = (callback, payload) {
                callback(payload);
            }
        } else {
            self.hover.rejected.borrow_mut().push((session, payload));
        }
        self.hover.changed();
        accepts
    }
    /// Flutter `didMove`, which reaches candidates and rejected targets alike.
    fn update(&self, session: DragSessionId, offset: Offset) {
        let callback = self.hover.callbacks.borrow().on_update.clone();
        let Some(callback) = callback else {
            return;
        };
        if let Some(Some(payload)) = self.payload(session) {
            callback(payload, offset);
        }
    }
    fn wants_position(&self) -> bool {
        self.hover.callbacks.borrow().on_move.is_some()
    }
    fn moved(&self, session: DragSessionId, local_position: Offset, size: Size) {
        let callback = self.hover.callbacks.borrow().on_move.clone();
        if let (Some(callback), Some(Some(data))) = (callback, self.payload(session)) {
            callback(DragTargetMove {
                data,
                local_position,
                size,
            });
        }
    }
    /// Flutter `didLeave`.
    fn leave(&self, session: DragSessionId) {
        if !self.remove_hover(session) {
            return;
        }
        let callback = self.hover.callbacks.borrow().on_leave.clone();
        let Some(callback) = callback else {
            return;
        };
        if let Some(payload) = self.payload(session) {
            callback(payload);
        }
    }
    /// Flutter `didDrop`: the candidate leaves the candidate list and accepts.
    fn drop_payload(&self, session: DragSessionId, offset: Offset) {
        if !self.remove_hover(session) {
            return;
        }
        let Some(Some(payload)) = self.payload(session) else {
            return;
        };
        let callback = self.hover.callbacks.borrow().on_drop.clone();
        if let Some(callback) = callback {
            callback(payload.clone());
        }
        let callback = self.hover.callbacks.borrow().on_accept_with_details.clone();
        if let Some(callback) = callback {
            callback(payload, offset);
        }
    }
}
impl<T: Clone + 'static> From<DragTarget<T>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: DragTarget<T>) -> Self {
        let initial_callbacks = value.live_callbacks();
        Widget::mount_scoped_builder(
            move |_| MountedDragTarget {
                candidates: RefCell::new(Vec::new()),
                rejected: RefCell::new(Vec::new()),
                revision: Rc::new(Cell::new(0)),
                callbacks: RefCell::new(initial_callbacks.clone()),
            },
            move |target, _| target.build(value.clone()),
        )
    }
}

impl<T: Clone + 'static> MountedDragTarget<T> {
    fn build(self: &Rc<Self>, value: DragTarget<T>) -> Widget {
        // Accepted and rejected avatars belong to the mount. A changed
        // predicate applies at the next entry, not to an existing avatar.
        self.callbacks.replace(value.live_callbacks());
        let child = match value.builder {
            None => value.child,
            Some(builder) => {
                let hover = self.clone();
                Widget::stateful_builder(self.revision.clone(), move |_| match &builder {
                    DragTargetBuilder::Typed(builder) => {
                        let candidates = hover
                            .candidates
                            .borrow()
                            .iter()
                            .filter_map(|(_, data)| data.clone())
                            .collect();
                        let rejected = hover
                            .rejected
                            .borrow()
                            .iter()
                            .filter_map(|(_, data)| data.clone())
                            .collect();
                        builder(candidates, rejected)
                    }
                    DragTargetBuilder::Nullable(builder) => {
                        let candidates = hover
                            .candidates
                            .borrow()
                            .iter()
                            .map(|(_, data)| data.clone())
                            .collect();
                        let rejected = hover
                            .rejected
                            .borrow()
                            .iter()
                            .map(|(_, data)| data.clone())
                            .collect();
                        builder(candidates, rejected)
                    }
                })
            }
        };
        Widget::drag_target(
            Rc::new(DragTargetBinding {
                context: value.context,
                hover: self.clone(),
            }),
            value.hit_test_behavior,
            child,
        )
    }
}

/// A draggable widget that initiates drag operations exclusively on long-press.
/// Flutter `LongPressDraggable`: a draggable that starts only after the press
/// has been held for `kLongPressTimeout` within slop, so a quick move scrolls
/// instead of dragging.
///
/// This is a separate descriptor that composes a `Draggable`. Both
/// descriptors convert to `Widget`; a delayed one cannot be implicitly
/// upcast or change the timing expected by a `Draggable` consumer.
///
/// ```compile_fail,E0308
/// use incular_widgets::{DragDropContext, Draggable, LongPressDraggable, SizedBox};
/// let delayed = LongPressDraggable::new(DragDropContext::new(), 1, SizedBox::shrink());
/// let _: Draggable<i32> = delayed;
/// ```
#[derive(Clone)]
pub struct LongPressDraggable<T: Clone + 'static> {
    draggable: Draggable<T>,
}

impl<T: Clone + 'static> LongPressDraggable<T> {
    #[must_use]
    pub fn new(context: DragDropContext<T>, payload: T, child: impl Into<Widget>) -> Self {
        Self::delayed(Draggable::new(context, payload, child))
    }
    /// See [Draggable::without_data].
    #[must_use]
    pub fn without_data(context: DragDropContext<T>, child: impl Into<Widget>) -> Self {
        Self::delayed(Draggable::without_data(context, child))
    }
    fn delayed(draggable: Draggable<T>) -> Self {
        let mut draggable =
            draggable.start_delay(incular_gestures::PointerGestureRecognizer::LONG_PRESS_TIMEOUT);
        draggable.haptic_feedback_on_start = true;
        Self { draggable }
    }
    /// Requests a selection click when a drag actually starts. Enabled by
    /// default; hosts without a haptic handler safely ignore the request.
    #[must_use]
    pub fn haptic_feedback_on_start(mut self, enabled: bool) -> Self {
        self.draggable.haptic_feedback_on_start = enabled;
        self
    }
    /// The hold required before dragging, defaulting to 500 milliseconds.
    #[must_use]
    pub fn delay(mut self, delay: Duration) -> Self {
        self.draggable = self.draggable.start_delay(delay);
        self
    }
    /// See [`Draggable::feedback`].
    #[must_use]
    pub fn feedback(mut self, builder: impl Fn(T) -> Widget + 'static) -> Self {
        self.draggable = self.draggable.feedback(builder);
        self
    }
    /// See [Draggable::feedback_widget].
    #[must_use]
    pub fn feedback_widget(mut self, widget: impl Into<Widget>) -> Self {
        self.draggable = self.draggable.feedback_widget(widget);
        self
    }
    /// See [`Draggable::allowed_buttons_filter`].
    #[must_use]
    pub fn allowed_buttons_filter(mut self, filter: impl Fn(u32) -> bool + 'static) -> Self {
        self.draggable = self.draggable.allowed_buttons_filter(filter);
        self
    }
    /// See [`Draggable::hit_test_behavior`].
    #[must_use]
    pub fn hit_test_behavior(mut self, behavior: HitTestBehavior) -> Self {
        self.draggable = self.draggable.hit_test_behavior(behavior);
        self
    }
    #[must_use]
    pub const fn configured_hit_test_behavior(&self) -> HitTestBehavior {
        self.draggable.configured_hit_test_behavior()
    }
    /// See [`Draggable::ignoring_feedback_pointer`].
    #[must_use]
    pub fn ignoring_feedback_pointer(mut self, ignoring: bool) -> Self {
        self.draggable = self.draggable.ignoring_feedback_pointer(ignoring);
        self
    }
    /// See [`Draggable::ignoring_feedback_semantics`].
    #[must_use]
    pub fn ignoring_feedback_semantics(mut self, ignoring: bool) -> Self {
        self.draggable = self.draggable.ignoring_feedback_semantics(ignoring);
        self
    }
    /// See [Draggable::drag_anchor_strategy].
    #[must_use]
    pub fn drag_anchor_strategy(mut self, strategy: DragAnchorStrategy) -> Self {
        self.draggable = self.draggable.drag_anchor_strategy(strategy);
        self
    }
    /// See [Draggable::drag_anchor_with].
    #[must_use]
    pub fn drag_anchor_with(
        mut self,
        anchor: impl for<'a> Fn(&BuildContext<'a>, Offset, Offset) -> Offset + 'static,
    ) -> Self {
        self.draggable = self.draggable.drag_anchor_with(anchor);
        self
    }
    /// See [Draggable::root_overlay].
    #[must_use]
    pub fn root_overlay(mut self, root: bool) -> Self {
        self.draggable = self.draggable.root_overlay(root);
        self
    }
    /// See [`Draggable::child_when_dragging`].
    #[must_use]
    pub fn child_when_dragging(mut self, child: impl Into<Widget>) -> Self {
        self.draggable = self.draggable.child_when_dragging(child);
        self
    }
    /// See [`Draggable::feedback_offset`].
    #[must_use]
    pub fn feedback_offset(mut self, offset: Offset) -> Self {
        self.draggable = self.draggable.feedback_offset(offset);
        self
    }
    /// See [`Draggable::max_simultaneous_drags`].
    #[must_use]
    pub fn max_simultaneous_drags(mut self, max: usize) -> Self {
        self.draggable = self.draggable.max_simultaneous_drags(max);
        self
    }
    /// See [`Draggable::on_start`].
    #[must_use]
    pub fn on_start(mut self, callback: impl Fn(T) + 'static) -> Self {
        self.draggable = self.draggable.on_start(callback);
        self
    }
    /// See [Draggable::on_drag_started].
    #[must_use]
    pub fn on_drag_started(mut self, callback: impl Fn() + 'static) -> Self {
        self.draggable = self.draggable.on_drag_started(callback);
        self
    }
    /// See [`Draggable::on_end`].
    #[must_use]
    pub fn on_end(mut self, callback: impl Fn(T) + 'static) -> Self {
        self.draggable = self.draggable.on_end(callback);
        self
    }
    /// See [`Draggable::on_cancel`].
    #[must_use]
    pub fn on_cancel(mut self, callback: impl Fn(T) + 'static) -> Self {
        self.draggable = self.draggable.on_cancel(callback);
        self
    }
    /// See [`Draggable::on_drag_end`].
    #[must_use]
    pub fn on_drag_end(mut self, callback: impl Fn(DraggableDetails) + 'static) -> Self {
        self.draggable = self.draggable.on_drag_end(callback);
        self
    }
    /// See [`Draggable::on_drag_completed`].
    #[must_use]
    pub fn on_drag_completed(mut self, callback: impl Fn() + 'static) -> Self {
        self.draggable = self.draggable.on_drag_completed(callback);
        self
    }
    /// See [`Draggable::on_draggable_canceled`].
    #[must_use]
    pub fn on_draggable_canceled(mut self, callback: impl Fn(Velocity, Offset) + 'static) -> Self {
        self.draggable = self.draggable.on_draggable_canceled(callback);
        self
    }
}

impl<T: Clone + 'static> From<LongPressDraggable<T>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: LongPressDraggable<T>) -> Self {
        value.draggable.into()
    }
}
