//! Correlated absolute pan/zoom input, distinct from OS aggregate callbacks.

use super::*;
use crate::raw_input::PointerPanZoomDetails;
use incular_gestures::{
    DEFAULT_TRACKPAD_SCROLL_TO_SCALE_FACTOR, DragCallbacks, FlingLimits, PointerDeviceKind,
    PointerPanZoomEvent, PointerPanZoomPhase, TrackpadDragAxis, TrackpadDragRecognizer,
};

struct PanZoomListenerRouteEntry {
    element: ElementId,
    world_to_local: Option<PointerLocalTransform>,
}

impl PanZoomListenerRouteEntry {
    fn local_motion(&self, position: Offset, delta: Offset) -> (Offset, Offset) {
        match &self.world_to_local {
            Some(PointerLocalTransform::Affine(affine)) => (
                affine.transform_point(position),
                affine.transform_vector(delta),
            ),
            Some(PointerLocalTransform::Projective(matrix)) => {
                incular_gestures::project_pointer_motion(**matrix, position, delta)
            }
            None => (position, delta),
        }
    }
}

enum Recognizer {
    Scale,
    SharedDrag(TrackpadDragAxis),
    Drag(Box<TrackpadDragRecognizer>),
    Viewport(Box<ViewportPanDrag>),
}

/// Ownership is separate from the recognizer so an end or cancellation can
/// retire only this stream's activity, including after a reentrant callback.
struct ViewportPanDrag {
    recognizer: TrackpadDragRecognizer,
    controller: ScrollController,
    attachment: u64,
    physics: ScrollPhysics,
    activity: Rc<RefCell<Option<OwnedActivity>>>,
    release_sample: Rc<Cell<Option<ScrollDragRelease>>>,
}

impl ViewportPanDrag {
    fn finish(&self, release: bool) {
        let activity = self.activity.borrow_mut().take();
        let recorded = self.release_sample.take();
        if activity.is_some_and(OwnedActivity::finish)
            && self.controller.attachment_id() == Some(self.attachment)
            && self.controller.current_activity_id().is_none()
        {
            let velocity = if release {
                recorded.map_or(0., |sample| sample.velocity)
            } else {
                0.
            };
            self.controller.request_ballistic(velocity, self.physics);
        }
    }
}

struct Member {
    element: ElementId,
    id: GestureArenaMember,
    recognizer: Recognizer,
}

pub(super) struct ActivePanZoom {
    target: ElementId,
    members: Vec<Member>,
    listeners: Vec<PanZoomListenerRouteEntry>,
    last_pan: Offset,
}

impl ActivePanZoom {
    pub(super) fn contains_element(&self, element: ElementId) -> bool {
        self.members.iter().any(|member| member.element == element)
    }

    pub(super) fn contains_scale(&self, element: ElementId) -> bool {
        self.members.iter().any(|member| {
            member.element == element && matches!(member.recognizer, Recognizer::Scale)
        })
    }
}

pub(super) struct ApplicationDragBinding {
    pub(super) axis: TrackpadDragAxis,
    callbacks: DragCallbacks,
    down: Option<Rc<dyn Fn(incular_gestures::DragDownDetails)>>,
    cancel: Option<Rc<dyn Fn()>>,
}

impl ApplicationDragBinding {
    fn take_axis(callbacks: &mut GestureCallbacks, axis: TrackpadDragAxis) -> Self {
        let (down, start, update, end, cancel) = match axis {
            TrackpadDragAxis::Horizontal => (
                callbacks.on_horizontal_drag_down.take(),
                callbacks.on_horizontal_drag_start.take(),
                callbacks.on_horizontal_drag_update.take(),
                callbacks.on_horizontal_drag_end.take(),
                callbacks.on_horizontal_drag_cancel.take(),
            ),
            TrackpadDragAxis::Vertical => (
                callbacks.on_vertical_drag_down.take(),
                callbacks.on_vertical_drag_start.take(),
                callbacks.on_vertical_drag_update.take(),
                callbacks.on_vertical_drag_end.take(),
                callbacks.on_vertical_drag_cancel.take(),
            ),
            TrackpadDragAxis::Pan => (
                callbacks.on_pan_down.take(),
                callbacks.on_pan_start.take(),
                callbacks.on_pan_update.take(),
                callbacks.on_pan_end.take(),
                callbacks.on_pan_cancel.take(),
            ),
        };
        Self {
            axis,
            callbacks: DragCallbacks {
                on_start: start,
                on_update: update,
                on_end: end,
            },
            down,
            cancel,
        }
    }
}

impl WidgetTree {
    /// A pure application drag shares one recognizer across its contacts
    /// and across physical and absolute trackpad input. Mixed detectors,
    /// drag-and-drop and scrolling keep their existing specialized routes.
    pub(super) fn shared_application_drag(
        &self,
        element: ElementId,
        callbacks: &GestureCallbacks,
    ) -> Option<ApplicationDragBinding> {
        if !matches!(
            self.elements
                .get(element.0)
                .map(|element| element.widget.kind()),
            Some(WidgetKind::Gesture { .. })
        ) || callbacks.only_accept_drag_on_threshold
            || callbacks.on_scale_start.is_some()
            || callbacks.on_scale_update.is_some()
            || callbacks.on_scale_end.is_some()
            || callbacks.has_force_press()
        {
            return None;
        }
        let horizontal = callbacks.on_horizontal_drag_down.is_some()
            || callbacks.on_horizontal_drag_start.is_some()
            || callbacks.on_horizontal_drag_update.is_some()
            || callbacks.on_horizontal_drag_end.is_some()
            || callbacks.on_horizontal_drag_cancel.is_some();
        let vertical = callbacks.on_vertical_drag_down.is_some()
            || callbacks.on_vertical_drag_start.is_some()
            || callbacks.on_vertical_drag_update.is_some()
            || callbacks.on_vertical_drag_end.is_some()
            || callbacks.on_vertical_drag_cancel.is_some();
        let pan = callbacks.on_pan_down.is_some()
            || callbacks.on_pan_start.is_some()
            || callbacks.on_pan_update.is_some()
            || callbacks.on_pan_end.is_some()
            || callbacks.on_pan_cancel.is_some();
        let axis = match (horizontal, vertical, pan) {
            (true, false, false) => TrackpadDragAxis::Horizontal,
            (false, true, false) => TrackpadDragAxis::Vertical,
            (false, false, true) => TrackpadDragAxis::Pan,
            _ => return None,
        };
        let mut remaining = callbacks.clone();
        let binding = ApplicationDragBinding::take_axis(&mut remaining, axis);
        (!remaining.has_pointer_recognizer()).then_some(binding)
    }

    pub(super) fn shared_drag(
        &mut self,
        window: u64,
        element: ElementId,
        binding: ApplicationDragBinding,
        behavior: incular_core::DragStartBehavior,
    ) -> &mut incular_gestures::MonodragGestureRecognizer {
        let transform = self
            .render_id(element)
            .and_then(|render| self.pointer_world_to_local(render));
        let settings = self.gesture_settings_at(element);
        let drag = self
            .input
            .shared_drags
            .entry((window, element, binding.axis))
            .or_insert_with(|| {
                TrackpadDragRecognizer::new(binding.axis, binding.callbacks)
                    .with_pending_callbacks(binding.down, binding.cancel)
                    .with_drag_start_behavior(behavior)
            });
        drag.set_gesture_settings(settings);
        if let Some(transform) = transform {
            drag.set_local_transform(transform);
        }
        drag
    }

    /// Routes one absolute trackpad stream to mounted scale and drag
    /// recognizers. Its hit path is captured on Start. This is not the
    /// independent OS aggregate gesture route.
    pub fn dispatch_pointer_pan_zoom_in_window(
        &mut self,
        window: u64,
        event: PointerPanZoomEvent,
    ) -> Option<ElementId> {
        self.dispatch_pointer_pan_zoom_with_delta(window, event, None)
    }

    /// A physical packet may already have a normalized motion delta.
    #[doc(hidden)]
    pub fn dispatch_pointer_pan_zoom_with_delta(
        &mut self,
        window: u64,
        event: PointerPanZoomEvent,
        measured_delta: Option<Offset>,
    ) -> Option<ElementId> {
        let key = GestureArenaKey::pointer_pan_zoom(window, event.device, event.pointer);
        if event.phase == PointerPanZoomPhase::Start {
            self.cancel_pointer_pan_zoom(key);
            self.begin_pointer_pan_zoom(key, event)?;
        }
        let stream = self.input.active_pan_zoom.get_mut(&key)?;
        let (pan, pan_delta) = if let PointerPanZoomPhase::Update { pan, .. } = event.phase {
            let previous = std::mem::replace(&mut stream.last_pan, pan);
            (pan, measured_delta.unwrap_or(pan - previous))
        } else {
            (Offset::ZERO, Offset::ZERO)
        };
        let target = stream.target;
        let count = stream.members.len();
        let stream = self.input.active_pan_zoom.get(&key)?;
        for entry in &stream.listeners {
            let Some(callbacks) = self.listener_callbacks(entry.element) else {
                continue;
            };
            let callback = match event.phase {
                PointerPanZoomPhase::Start => callbacks.on_pointer_pan_zoom_start,
                PointerPanZoomPhase::Update { .. } => callbacks.on_pointer_pan_zoom_update,
                PointerPanZoomPhase::End => callbacks.on_pointer_pan_zoom_end,
            };
            if let Some(callback) = callback {
                let (local_position, _) = entry.local_motion(event.position, Offset::ZERO);
                let (local_pan, local_pan_delta) =
                    if matches!(event.phase, PointerPanZoomPhase::Update { .. }) {
                        entry.local_motion(pan, pan_delta)
                    } else {
                        (Offset::ZERO, Offset::ZERO)
                    };
                callback(PointerPanZoomDetails {
                    event,
                    pan_delta,
                    local_position,
                    local_pan,
                    local_pan_delta,
                });
            }
        }
        for index in 0..count {
            let member = &mut self.input.active_pan_zoom.get_mut(&key)?.members[index];
            let Some(status) = self.input.gesture_arena.disposition(key, member.id) else {
                continue;
            };
            if matches!(
                status,
                GestureDisposition::Rejected | GestureDisposition::Cancelled
            ) {
                continue;
            }
            let element = member.element;
            let id = member.id;
            match &mut member.recognizer {
                Recognizer::Scale => {
                    let scroll_gain =
                        self.elements.get(element.0).and_then(|mounted| {
                            match mounted.widget.kind() {
                                WidgetKind::Gesture { callbacks, .. }
                                    if callbacks.trackpad_scroll_causes_scale =>
                                {
                                    Some(
                                        callbacks
                                            .trackpad_scroll_to_scale_factor
                                            .unwrap_or(DEFAULT_TRACKPAD_SCROLL_TO_SCALE_FACTOR),
                                    )
                                }
                                _ => None,
                            }
                        });
                    let Some(scale) = self.input.scale_gestures.get_mut(&element) else {
                        continue;
                    };
                    scale.set_trackpad_scroll_to_scale(scroll_gain);
                    let observed = scale.observe_pan_zoom(event);
                    let details = if scale.wants_acceptance() {
                        self.accept_scale(window, element, observed)
                    } else if status == GestureDisposition::Accepted {
                        observed
                    } else {
                        None
                    };
                    if let Some(details) = details
                        && let Some(scale) = self.input.scale_gestures.get(&element)
                    {
                        scale.dispatch(details);
                    }
                }
                Recognizer::SharedDrag(axis) => {
                    let wants = self
                        .input
                        .shared_drags
                        .get_mut(&(window, element, *axis))
                        .is_some_and(|pan| pan.observe(event) && pan.wants_acceptance());
                    if wants {
                        let entries = self.input.gesture_arena.accept(key, id);
                        self.apply_pan_zoom_entries(key, &entries, false);
                    }
                }
                Recognizer::Drag(drag) => {
                    if drag.observe(event) && drag.wants_acceptance() {
                        let entries = self.input.gesture_arena.accept(key, id);
                        self.apply_pan_zoom_entries(key, &entries, false);
                    }
                }
                Recognizer::Viewport(drag) => {
                    let observed = drag.recognizer.observe(event);
                    if event.phase == PointerPanZoomPhase::End {
                        drag.finish(true);
                    } else if observed && drag.recognizer.wants_acceptance() {
                        let entries = self.input.gesture_arena.accept(key, id);
                        self.apply_pan_zoom_entries(key, &entries, false);
                    }
                }
            }
        }
        if event.phase == PointerPanZoomPhase::Start {
            let entries = self.input.gesture_arena.close_sole_member(key);
            self.apply_pan_zoom_entries(key, &entries, true);
        } else if event.phase == PointerPanZoomPhase::End {
            self.cancel_pointer_pan_zoom(key);
        }
        Some(target)
    }

    fn begin_pointer_pan_zoom(
        &mut self,
        key: GestureArenaKey,
        event: PointerPanZoomEvent,
    ) -> Option<()> {
        let hit = self.pointer_hit_test(event.position);
        let gestures = hit.coincident_gestures();
        let listeners: Vec<_> = self
            .listener_ids(hit.raw())
            .into_iter()
            .filter(|element| {
                self.listener_callbacks(*element).is_some_and(|callbacks| {
                    callbacks.on_pointer_pan_zoom_start.is_some()
                        || callbacks.on_pointer_pan_zoom_update.is_some()
                        || callbacks.on_pointer_pan_zoom_end.is_some()
                })
            })
            .map(|element| PanZoomListenerRouteEntry {
                element,
                world_to_local: self
                    .render_id(element)
                    .and_then(|id| self.pointer_listener_mapping(id)),
            })
            .collect();
        let target = hit
            .target()
            .and_then(|render| self.element_for_render(render))
            .or_else(|| gestures.first().copied())
            .or_else(|| listeners.first().map(|entry| entry.element))?;
        let mut members = Vec::new();
        for element in self.gesture_route_elements(target, gestures) {
            let Some(callbacks) = self.gesture_callbacks(element) else {
                continue;
            };
            let admits_drag = callbacks.allows_pointer_device(PointerDeviceKind::Trackpad);
            if admits_drag && let Some(binding) = self.shared_application_drag(element, &callbacks)
            {
                let axis = binding.axis;
                self.shared_drag(key.window, element, binding, callbacks.drag_start_behavior);
                members.push(Member {
                    element,
                    id: self.input.gesture_arena.add(key, false),
                    recognizer: Recognizer::SharedDrag(axis),
                });
                continue;
            }
            let transform = self
                .render_id(element)
                .and_then(|render| self.pointer_world_to_local(render));
            let settings = self.gesture_settings_at(element);
            for (axis, down, start, update, end, cancel) in [
                (
                    TrackpadDragAxis::Vertical,
                    callbacks.on_vertical_drag_down,
                    callbacks.on_vertical_drag_start,
                    callbacks.on_vertical_drag_update,
                    callbacks.on_vertical_drag_end,
                    callbacks.on_vertical_drag_cancel,
                ),
                (
                    TrackpadDragAxis::Horizontal,
                    callbacks.on_horizontal_drag_down,
                    callbacks.on_horizontal_drag_start,
                    callbacks.on_horizontal_drag_update,
                    callbacks.on_horizontal_drag_end,
                    callbacks.on_horizontal_drag_cancel,
                ),
                (
                    TrackpadDragAxis::Pan,
                    callbacks.on_pan_down,
                    callbacks.on_pan_start,
                    callbacks.on_pan_update,
                    callbacks.on_pan_end,
                    callbacks.on_pan_cancel,
                ),
            ] {
                if !admits_drag
                    || (down.is_none()
                        && start.is_none()
                        && update.is_none()
                        && end.is_none()
                        && cancel.is_none())
                {
                    continue;
                }
                let mut drag = TrackpadDragRecognizer::new(
                    axis,
                    DragCallbacks {
                        on_start: start,
                        on_update: update,
                        on_end: end,
                    },
                )
                .with_drag_start_behavior(callbacks.drag_start_behavior)
                .with_pending_callbacks(down, cancel);
                drag.set_gesture_settings(settings);
                if let Some(transform) = transform {
                    drag.set_local_transform(transform);
                }
                members.push(Member {
                    element,
                    id: self.input.gesture_arena.add(key, false),
                    recognizer: Recognizer::Drag(Box::new(drag)),
                });
            }
            if callbacks.on_scale_start.is_some()
                || callbacks.on_scale_update.is_some()
                || callbacks.on_scale_end.is_some()
            {
                let scale = self.input.scale_gestures.entry(element).or_insert_with(|| {
                    ScaleGestureDetector::with_callbacks(
                        callbacks.on_scale_update,
                        callbacks.on_scale_start,
                        callbacks.on_scale_end,
                    )
                    .with_drag_start_behavior(callbacks.drag_start_behavior)
                });
                scale.set_gesture_settings(settings);
                if let Some(transform) = transform {
                    scale.set_local_transform(transform);
                }
                members.push(Member {
                    element,
                    id: self.input.gesture_arena.add(key, true),
                    recognizer: Recognizer::Scale,
                });
            }
        }
        // Correlated trackpad pans join the same gesture arena as raw
        // listeners, scale and application drags. A viewport with no
        // accepted user range does not contend or acquire an activity.
        for (element, controller, axis, reverse, physics) in self.scrollable_viewport_chain(target)
        {
            if !self
                .viewport_scroll_behavior(element)
                .accepts_drag(PointerDeviceKind::Trackpad)
                || !physics.should_accept_user_offset(
                    controller.offset(),
                    controller.min_offset(),
                    controller.max_offset(),
                )
            {
                continue;
            }
            let Some(attachment) = controller.attachment_id() else {
                continue;
            };
            let pan = self
                .trackpad_viewport_drag(element, controller, attachment, axis, reverse, physics);
            members.push(Member {
                element,
                id: self.input.gesture_arena.add(key, false),
                recognizer: Recognizer::Viewport(Box::new(pan)),
            });
        }
        if members.is_empty() && listeners.is_empty() {
            return None;
        }
        self.input.active_pan_zoom.insert(
            key,
            ActivePanZoom {
                target,
                members,
                listeners,
                last_pan: Offset::ZERO,
            },
        );
        Some(())
    }

    fn trackpad_viewport_drag(
        &mut self,
        element: ElementId,
        controller: ScrollController,
        attachment: u64,
        axis: Axis,
        reverse: bool,
        physics: ScrollPhysics,
    ) -> ViewportPanDrag {
        controller.hold_pending_driven_activity();
        let held = self.hold_scroll_flings(&controller);
        let (mut callbacks, release_sample) = Self::scroll_drag_callbacks(
            ScrollDragDriver::new(&controller),
            axis,
            reverse,
            physics,
            Rc::new(std::cell::Cell::new(Some(physics.carried_momentum(held)))),
        );
        let (gesture_axis, start, update, end) = match axis {
            Axis::Horizontal => (
                TrackpadDragAxis::Horizontal,
                callbacks.on_horizontal_drag_start.take(),
                callbacks.on_horizontal_drag_update.take(),
                callbacks.on_horizontal_drag_end.take(),
            ),
            Axis::Vertical => (
                TrackpadDragAxis::Vertical,
                callbacks.on_vertical_drag_start.take(),
                callbacks.on_vertical_drag_update.take(),
                callbacks.on_vertical_drag_end.take(),
            ),
        };
        let activity = Rc::new(RefCell::new(None::<OwnedActivity>));
        let mut recognizer = TrackpadDragRecognizer::new(
            gesture_axis,
            DragCallbacks {
                on_start: Some(Rc::new({
                    let controller = controller.clone();
                    let activity = activity.clone();
                    move |details| {
                        if controller.attachment_id() == Some(attachment) {
                            let new = controller.start_owned_activity(ActivityOrigin::Drag);
                            activity.replace(Some(new));
                            if let Some(start) = &start {
                                start(details);
                            }
                        }
                    }
                })),
                on_update: Some(Rc::new({
                    let activity = activity.clone();
                    let controller = controller.clone();
                    move |details| {
                        let current = activity
                            .borrow()
                            .as_ref()
                            .is_some_and(OwnedActivity::is_current);
                        if current
                            && controller.attachment_id() == Some(attachment)
                            && let Some(update) = &update
                        {
                            update(details);
                        }
                    }
                })),
                on_end: end,
            },
        )
        .with_drag_start_behavior(self.viewport_drag_start_behavior(element));
        recognizer.set_gesture_settings(self.gesture_settings_at(element));
        if let Some(local) = self
            .render_id(element)
            .and_then(|r| self.pointer_world_to_local(r))
        {
            recognizer.set_local_transform(local);
        }
        recognizer.set_velocity_tracker(self.viewport_scroll_behavior(element).velocity_tracker);
        recognizer.set_fling_limits(FlingLimits {
            min_velocity: Some(physics.min_fling_velocity()),
            max_velocity: Some(physics.max_fling_velocity()),
            min_distance: Some(physics.min_fling_distance()),
        });
        ViewportPanDrag {
            recognizer,
            controller,
            attachment,
            physics,
            activity,
            release_sample,
        }
    }

    // Shared with touch: a scale can have both kinds of contact enrolled.
    pub(super) fn accept_scale_on_pan_zoom(&mut self, window: u64, element: ElementId) -> bool {
        let members: Vec<_> = self
            .input
            .active_pan_zoom
            .iter()
            .filter(|(key, _)| key.window == window)
            .flat_map(|(key, stream)| {
                stream.members.iter().filter_map(|member| {
                    (member.element == element && matches!(member.recognizer, Recognizer::Scale))
                        .then_some((*key, member.id))
                })
            })
            .collect();
        let mut accepted = false;
        for (key, member) in members {
            let entries = self.input.gesture_arena.accept(key, member);
            accepted |= disposition_for(&entries, member) == GestureDisposition::Accepted;
            self.apply_pan_zoom_entries(key, &entries, false);
        }
        accepted
    }

    fn apply_pan_zoom_entries(
        &mut self,
        key: GestureArenaKey,
        entries: &[GestureArenaEntry],
        default_win: bool,
    ) {
        let Some(stream) = self.input.active_pan_zoom.get_mut(&key) else {
            return;
        };
        let (Some(device), Some(pointer)) = (key.pointer_device_id(), key.pointer_id()) else {
            return;
        };
        for entry in entries {
            let Some(member) = stream
                .members
                .iter_mut()
                .find(|member| member.id == entry.member)
            else {
                continue;
            };
            match (&mut member.recognizer, entry.disposition) {
                (Recognizer::SharedDrag(axis), disposition) => {
                    if let Some(pan) =
                        self.input
                            .shared_drags
                            .get_mut(&(key.window, member.element, *axis))
                    {
                        match disposition {
                            GestureDisposition::Accepted => pan.accept_stream(key),
                            GestureDisposition::Rejected | GestureDisposition::Cancelled => {
                                pan.reject_stream(key)
                            }
                            GestureDisposition::Pending => {}
                        }
                    }
                }
                (Recognizer::Viewport(drag), GestureDisposition::Accepted) => {
                    drag.recognizer.accept()
                }
                (
                    Recognizer::Viewport(drag),
                    GestureDisposition::Rejected | GestureDisposition::Cancelled,
                ) => {
                    drag.recognizer.reject(device, pointer);
                    drag.finish(false);
                }
                (Recognizer::Drag(drag), GestureDisposition::Accepted) => drag.accept(),
                (
                    Recognizer::Drag(drag),
                    GestureDisposition::Rejected | GestureDisposition::Cancelled,
                ) => drag.reject(device, pointer),
                (
                    Recognizer::Scale,
                    GestureDisposition::Rejected | GestureDisposition::Cancelled,
                ) => {
                    if let Some(scale) = self.input.scale_gestures.get_mut(&member.element) {
                        scale.reject_pan_zoom(device, pointer);
                    }
                }
                (Recognizer::Scale, GestureDisposition::Accepted) if default_win => {
                    if let Some(scale) = self.input.scale_gestures.get_mut(&member.element) {
                        scale.accept_without_update();
                    }
                }
                _ => {}
            }
        }
    }

    /// Retires one interrupted native pan/zoom stream without synthesizing a
    /// normal release (which may otherwise start a ballistic scroll).
    #[doc(hidden)]
    pub fn cancel_pointer_pan_zoom_in_window(&mut self, window: u64, device: u64, pointer: u64) {
        self.cancel_pointer_pan_zoom(GestureArenaKey::pointer_pan_zoom(window, device, pointer));
    }

    pub(super) fn cancel_pointer_pan_zoom(&mut self, key: GestureArenaKey) {
        if !self.input.active_pan_zoom.contains_key(&key) {
            return;
        }
        let entries = self.input.gesture_arena.cancel(key);
        self.apply_pan_zoom_entries(key, &entries, false);
        self.input.active_pan_zoom.remove(&key);
        self.prune_shared_drags();
        self.remove_scale_recognizers_when_idle();
    }

    pub(super) fn prune_shared_drags(&mut self) {
        self.input.shared_drags.retain(|_, pan| pan.is_tracking());
    }
}
