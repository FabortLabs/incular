//! Gesture, button, compositor, scrolling, and scrollbar interaction.

use super::rendering::{
    fitted_transform, resolve_transform, transform_around, transform_around_alignment,
};
use super::*;
use crate::advanced_scrolling::{
    ScrollbarFadeCommand, animate_scrollbar_track_page, scrollbar_rect_contains,
};

/// Flutter `ScrollDragController.momentumRetainStationaryDurationThreshold`.
const MOMENTUM_RETAIN_STATIONARY_DURATION: std::time::Duration =
    std::time::Duration::from_millis(20);
/// Flutter `ScrollDragController.momentumRetainVelocityThresholdFactor`.
const MOMENTUM_RETAIN_VELOCITY_THRESHOLD_FACTOR: f32 = 0.5;

#[derive(Clone, Copy)]
enum WheelRouting<'a> {
    /// Incular's low-level scroll command can transfer unused distance.
    Distance { flip_axes: bool },
    /// A physical discrete sample belongs to the first resolver claimant.
    Signal(WheelAxes<'a>),
}

#[derive(Clone, Copy)]
enum WheelAxes<'a> {
    Precomputed(bool),
    Keyboard {
        state: &'a incular_core::HardwareKeyboardState,
        shift_hint: bool,
    },
}

// A single view, a two-axis grid or an inner/outer pair needs no heap
// storage. Deeper chains still snapshot every viewport in hit order
// before a controller callback can change any position.
type ViewportChain =
    smallvec::SmallVec<[(ElementId, ScrollController, Axis, bool, ScrollPhysics); 2]>;

/// The scrollable that claims a wheel event: its element, controller,
/// physics, claimed delta, and the nested controllers along its path.
type PointerScrollClaim = (
    ElementId,
    ScrollController,
    ScrollPhysics,
    f32,
    Option<Vec<ScrollController>>,
);

impl WidgetTree {
    /// Routes one OS-recognized aggregate trackpad gesture. The native gesture
    /// has already been recognized, so the retained arena resolves only widget
    /// ownership: the deepest eligible detector wins for the complete phased
    /// stream. Pointer and trackpad streams cannot collide because their arena
    /// sources are distinct.
    pub fn dispatch_trackpad_gesture_in_window(
        &mut self,
        window: u64,
        position: Offset,
        event: TrackpadGesture,
    ) -> Option<ElementId> {
        self.dispatch_raw_trackpad_gesture(position, event);
        let key = GestureArenaKey::trackpad(window, event.device(), event.kind());
        match event.phase() {
            Some(TrackpadGesturePhase::Started) => {
                self.cancel_trackpad_gesture_stream(key);
                let hit = self
                    .hit_test(position)
                    .and_then(|render| self.element_for_render(render))?;
                let candidates = self
                    .gesture_ancestors(hit)
                    .into_iter()
                    .filter(|&element| self.has_trackpad_gesture_callback(element))
                    .collect::<Vec<_>>();
                let winner = *candidates.first()?;
                let winner_member = self.input.gesture_arena.add(key, false);
                for _ in 1..candidates.len() {
                    self.input.gesture_arena.add(key, false);
                }
                let entries = self.input.gesture_arena.accept(key, winner_member);
                debug_assert_eq!(
                    disposition_for(&entries, winner_member),
                    GestureDisposition::Accepted
                );
                self.input
                    .active_trackpad_gestures
                    .insert(key, ActiveTrackpadGesture { element: winner });
                self.dispatch_trackpad_gesture_to(winner, event);
                Some(winner)
            }
            Some(TrackpadGesturePhase::Updated) => {
                let element = self.input.active_trackpad_gestures.get(&key)?.element;
                if !self.elements.contains(element.0) {
                    self.cancel_trackpad_gesture_stream(key);
                    return None;
                }
                self.dispatch_trackpad_gesture_to(element, event);
                Some(element)
            }
            Some(TrackpadGesturePhase::Ended | TrackpadGesturePhase::Cancelled) => {
                let element = self.input.active_trackpad_gestures.get(&key)?.element;
                if self.elements.contains(element.0) {
                    self.dispatch_trackpad_gesture_to(element, event);
                }
                self.cancel_trackpad_gesture_stream(key);
                Some(element)
            }
            None => {
                // Smart magnify and pressure have no native begin/end phase in
                // Winit. Resolve each aggregate event independently rather than
                // inventing a contact lifetime.
                self.cancel_trackpad_gesture_stream(key);
                let hit = self
                    .hit_test(position)
                    .and_then(|render| self.element_for_render(render))?;
                let candidates = self
                    .gesture_ancestors(hit)
                    .into_iter()
                    .filter(|&element| self.has_trackpad_gesture_callback(element))
                    .collect::<Vec<_>>();
                let winner = *candidates.first()?;
                let mut winner_member = None;
                for element in candidates {
                    let member = self.input.gesture_arena.add(key, false);
                    if element == winner {
                        winner_member = Some(member);
                    }
                }
                let member = winner_member.expect("winner joins aggregate gesture arena");
                let entries = self.input.gesture_arena.accept(key, member);
                debug_assert_eq!(
                    disposition_for(&entries, member),
                    GestureDisposition::Accepted
                );
                self.dispatch_trackpad_gesture_to(winner, event);
                let _ = self.input.gesture_arena.cancel(key);
                Some(winner)
            }
        }
    }

    fn has_trackpad_gesture_callback(&self, element: ElementId) -> bool {
        matches!(
            self.elements.get(element.0).map(|e| e.widget.kind()),
            Some(WidgetKind::Gesture { callbacks, .. })
                if callbacks.on_trackpad_gesture.is_some()
                    && callbacks.allows_pointer_device(crate::raw_input::PointerDeviceKind::Trackpad)
        )
    }

    fn dispatch_trackpad_gesture_to(&self, element: ElementId, event: TrackpadGesture) {
        let Some(WidgetKind::Gesture { callbacks, .. }) =
            self.elements.get(element.0).map(|e| e.widget.kind())
        else {
            return;
        };
        if let Some(callback) = callbacks.on_trackpad_gesture.as_ref() {
            callback(event);
        }
    }

    fn cancel_trackpad_gesture_stream(&mut self, key: GestureArenaKey) {
        let _ = self.input.gesture_arena.cancel(key);
        self.input.active_trackpad_gestures.remove(&key);
    }

    /// Allocates an opaque callback action. The runtime owns dispatch, while
    /// the tree uses this shared sequence for lazy children mounted during
    /// layout so IDs can never collide with eagerly prepared buttons.
    pub fn allocate_action(&mut self) -> ActionId {
        let action = ActionId(self.next_action);
        self.next_action = self
            .next_action
            .checked_add(1)
            .expect("widget action identity space exhausted");
        action
    }
    pub fn take_pending_handlers(&mut self) -> Vec<(ActionId, Rc<dyn Fn()>)> {
        std::mem::take(&mut self.pending_handlers)
    }
    #[must_use]
    pub fn action_ancestor(&self, mut id: ElementId) -> Option<(ElementId, ActionId)> {
        loop {
            if let Some(action) = self.action_for_element(id) {
                return (action.0 != 0).then_some((id, action));
            }
            id = self.parent(id)?;
        }
    }
    #[must_use]
    pub fn button_ancestor(&self, mut id: ElementId) -> Option<(ElementId, Option<ActionId>)> {
        loop {
            if let Some(WidgetKind::Button(spec)) =
                self.elements.get(id.0).map(|element| element.widget.kind())
            {
                if !spec.enabled {
                    return None;
                }
                return Some((id, (spec.action.0 != 0).then_some(spec.action)));
            }
            id = self.parent(id)?;
        }
    }
    /// Requests retained pointer capture for an already active gesture member.
    /// The returned token is window-local and is released automatically on up,
    /// cancellation, or unmount. This is the portable guarantee; platform
    /// adapters may additionally request native OS capture.
    pub fn request_pointer_capture(
        &mut self,
        window: u64,
        pointer: u64,
        element: ElementId,
    ) -> Option<PointerCapture> {
        let key = self.unique_pointer_stream(window, pointer, element)?;
        self.input.pointer_captures.insert(key, element);
        Some(PointerCapture { key })
    }
    /// Device-exact pointer capture for raw/device-rich input consumers.
    pub fn request_pointer_capture_for_device(
        &mut self,
        window: u64,
        device: u64,
        pointer: u64,
        element: ElementId,
    ) -> Option<PointerCapture> {
        let key = GestureArenaKey::pointer_device(window, device, pointer);
        let member = self.input.active_gestures.get(&key).is_some_and(|active| {
            active
                .members
                .iter()
                .any(|candidate| candidate.element == element)
        }) || self
            .input
            .raw_gesture_streams
            .get(&key)
            .is_some_and(|active| {
                active
                    .members
                    .iter()
                    .any(|candidate| candidate.element == element)
            });
        member.then(|| {
            self.input.pointer_captures.insert(key, element);
            PointerCapture { key }
        })
    }
    /// Returns the retained target currently captured for a window/pointer.
    #[must_use]
    pub fn pointer_capture_target(&self, window: u64, pointer: u64) -> Option<ElementId> {
        let mut matches = self
            .input
            .pointer_captures
            .iter()
            .filter_map(|(key, target)| {
                (key.window == window && key.pointer_id() == Some(pointer)).then_some(*target)
            });
        let target = matches.next()?;
        matches.next().is_none().then_some(target)
    }
    #[must_use]
    pub fn pointer_capture_target_for_device(
        &self,
        window: u64,
        device: u64,
        pointer: u64,
    ) -> Option<ElementId> {
        self.input
            .pointer_captures
            .get(&GestureArenaKey::pointer_device(window, device, pointer))
            .copied()
    }
    /// Releases a capture token. Releasing a token from another window or a
    /// stale pointer sequence is harmless and returns `false`.
    pub fn release_pointer_capture(&mut self, capture: PointerCapture) -> bool {
        self.input.pointer_captures.remove(&capture.key).is_some()
    }
    fn unique_pointer_stream(
        &self,
        window: u64,
        pointer: u64,
        element: ElementId,
    ) -> Option<GestureArenaKey> {
        let mut keys = self
            .input
            .active_gestures
            .iter()
            .filter_map(|(key, active)| {
                (key.window == window
                    && key.pointer_id() == Some(pointer)
                    && active
                        .members
                        .iter()
                        .any(|candidate| candidate.element == element))
                .then_some(*key)
            })
            .chain(
                self.input
                    .raw_gesture_streams
                    .iter()
                    .filter_map(|(key, active)| {
                        (key.window == window
                            && key.pointer_id() == Some(pointer)
                            && active
                                .members
                                .iter()
                                .any(|candidate| candidate.element == element))
                        .then_some(*key)
                    }),
            );
        let first = keys.next()?;
        keys.all(|key| key == first).then_some(first)
    }
    /// Dispatches a pointer event in the standalone window (identity zero).
    /// Multi-window runtimes should use [`Self::dispatch_gesture_in_window`].
    pub fn dispatch_gesture(&mut self, event: PointerEvent) -> Option<ElementId> {
        self.dispatch_gesture_in_window(0, event)
    }

    /// Synthetic drag callbacks driving one scrollable viewport. Only the
    /// viewport-axis update/end pair is installed, so cross-axis movement
    /// never accepts through this member — the arena keeps it pending for
    /// whoever else wants the stream. The callbacks move offsets and
    /// record release velocity only; bracketing lives in the retained
    /// stream entry, never in these copied closures. The physical
    /// leftover the viewport could not consume (input minus consumed,
    /// back in finger units along the viewport axis) is published on
    /// `remainder` for the tree's outward routing; a fully consuming
    /// drive publishes zero. Returns the shared release-velocity cell
    /// alongside the callbacks.
    pub(super) fn scroll_drag_callbacks(
        driver: Rc<ScrollDragDriver>,
        axis: Axis,
        reverse: bool,
        physics: ScrollPhysics,
        carried_velocity: Rc<std::cell::Cell<Option<f32>>>,
    ) -> (GestureCallbacks, Rc<Cell<Option<ScrollDragRelease>>>) {
        // The recognizer reports each update as the movement since the
        // previous event (Flutter `DragUpdateDetails.primaryDelta`), which
        // is exactly the increment to drive.
        //
        // Flutter's `ScrollDragController` also holds back the first
        // `motionStartDistanceThreshold` of a drag from rest (only
        // `BouncingScrollPhysics` has one) and eases into the motion once it
        // is broken; the state below ports `_adjustForScrollStartThreshold`.
        // The nested coordinator constructs its own ScrollDragController;
        // unlike an ordinary Position, it doesn't pass a start threshold.
        let threshold = if driver
            .controller
            .borrow()
            .nested_scroll_coordinator()
            .is_some()
        {
            None
        } else {
            physics.drag_start_distance_motion_threshold()
        };
        let last_non_stationary = Rc::new(std::cell::Cell::new(None::<Instant>));
        let start = {
            let last_non_stationary = last_non_stationary.clone();
            Rc::new(move |details: DragStartDetails| {
                last_non_stationary.set(details.source_time);
            })
        };
        let carried_for_drive = carried_velocity.clone();
        let release_driver = Rc::clone(&driver);
        let drive = Rc::new(move |details: DragUpdateDetails| {
            let primary = details.primary_delta.unwrap_or(0.);
            if primary != 0. {
                last_non_stationary.set(details.source_time);
            }
            // Flutter `ScrollDragController._maybeLoseMomentum`: a pointer
            // that sits still for more than 20 ms drops the velocity carried
            // from the fling it caught.
            if primary == 0.
                && carried_for_drive.get().is_some()
                && match (details.source_time, last_non_stationary.get()) {
                    (Some(now), Some(last)) => {
                        now.saturating_duration_since(last) > MOMENTUM_RETAIN_STATIONARY_DURATION
                    }
                    _ => true,
                }
            {
                carried_for_drive.set(None);
            }
            let controller = driver.controller.borrow().clone();
            let step = controller.adjust_scroll_drag_start(primary, details.source_time, threshold);
            if step == 0. {
                driver.remainder.set(0.);
                return;
            }
            // A reverse-only update keeps the current contact, but the
            // viewport interprets the next physical sample in its new direction.
            let reverse = controller
                .viewport_axis_context()
                .map_or(reverse, |(_, value)| value);
            let logical = if reverse { step } else { -step };
            let sample = ScrollDragDetails::Update {
                source_time: details.source_time,
                global_position: details.global_position,
                local_position: details.local_position,
                delta: details.delta,
                primary_delta: details.primary_delta,
                kind: details.kind,
            };
            // A drive delegate (NestedScrollView, DraggableScrollableSheet)
            // may take the update over, as Flutter custom positions do.
            let result = controller
                .with_drag_update_details(sample, || controller.apply_user_drag(physics, logical));
            // Back to finger units: the reversal sign is its own
            // inverse, so this is exactly input minus consumed.
            driver.remainder.set(if reverse {
                result.unconsumed
            } else {
                -result.unconsumed
            });
        });
        // Release velocity in offset space, recorded for a fling handoff.
        // Same sign convention as the drive above.
        let release = Rc::new(std::cell::Cell::new(None));
        let release_for_callback = release.clone();
        let record = Rc::new(move |details: DragEndDetails| {
            let main = details.primary_velocity.unwrap_or(0.);
            let reverse = release_driver
                .controller
                .borrow()
                .viewport_axis_context()
                .map_or(reverse, |(_, value)| value);
            let mut velocity = if reverse { main } else { -main };
            // Flutter `ScrollDragController.end`: momentum carried from a
            // caught fling joins a release in the same direction, unless that
            // release is substantially slower than the carried velocity.
            if let Some(carried) = carried_velocity.get() {
                let same_direction = velocity.signum() == carried.signum();
                let not_substantially_less =
                    velocity.abs() > carried.abs() * MOMENTUM_RETAIN_VELOCITY_THRESHOLD_FACTOR;
                if same_direction && not_substantially_less {
                    velocity += carried;
                }
            }
            release_for_callback.set(Some(ScrollDragRelease {
                velocity,
                details: ScrollDragDetails::End {
                    global_position: details.global_position,
                    local_position: details.local_position,
                    velocity: details.velocity.pixels_per_second,
                    primary_velocity: details.primary_velocity,
                },
            }));
        });
        let callbacks = match axis {
            Axis::Horizontal => GestureCallbacks {
                on_horizontal_drag_start: Some(start),
                on_horizontal_drag_update: Some(drive),
                on_horizontal_drag_end: Some(record),
                ..GestureCallbacks::default()
            },
            Axis::Vertical => GestureCallbacks {
                on_vertical_drag_start: Some(start),
                on_vertical_drag_update: Some(drive),
                on_vertical_drag_end: Some(record),
                ..GestureCallbacks::default()
            },
        };
        (callbacks, release)
    }

    fn grid_pan_callbacks(
        pan: Rc<GridPanContact>,
        horizontal: GestureCallbacks,
        vertical: GestureCallbacks,
    ) -> GestureCallbacks {
        use crate::DiagonalDragBehavior::{Weighted, WeightedContinuous, WeightedEvent};
        let start = {
            let pan = pan.clone();
            Rc::new(move |details: DragStartDetails| {
                pan.origin.set(Some(details.global_position));
                pan.locked.set(None);
                if let Some(start) = &horizontal.on_horizontal_drag_start {
                    start(details);
                }
                if let Some(start) = &vertical.on_vertical_drag_start {
                    start(details);
                }
            })
        };
        let update = {
            let horizontal_update = horizontal.on_horizontal_drag_update.clone();
            let vertical_update = vertical.on_vertical_drag_update.clone();
            Rc::new(move |details: DragUpdateDetails| {
                let mode = pan.mode.get();
                let uses_axis_lock = matches!(mode, WeightedContinuous | WeightedEvent);
                if mode == WeightedContinuous
                    || (mode == WeightedEvent && pan.locked.get().is_none())
                {
                    pan.locked
                        .set(crate::TwoDimensionalScrollable::evaluate_locked_axis(
                            pan.origin.get(),
                            details.global_position,
                        ));
                }
                if mode == WeightedContinuous {
                    pan.origin.set(Some(details.global_position));
                }
                let mut step = details.delta;
                if mode == Weighted {
                    let total = step.x.abs() + step.y.abs();
                    if total > f32::EPSILON {
                        step = Offset::new(
                            step.x * (0.5 + 0.5 * step.x.abs() / total),
                            step.y * (0.5 + 0.5 * step.y.abs() / total),
                        );
                    }
                }
                if (!uses_axis_lock || pan.locked.get() != Some(Axis::Vertical))
                    && let Some(update) = &horizontal_update
                {
                    update(DragUpdateDetails {
                        delta: Offset::new(step.x, 0.0),
                        primary_delta: Some(step.x),
                        ..details
                    });
                }
                if (!uses_axis_lock || pan.locked.get() != Some(Axis::Horizontal))
                    && let Some(update) = &vertical_update
                {
                    update(DragUpdateDetails {
                        delta: Offset::new(0.0, step.y),
                        primary_delta: Some(step.y),
                        ..details
                    });
                }
            })
        };
        let end = Rc::new(move |details: DragEndDetails| {
            let velocity = details.velocity.pixels_per_second;
            if let Some(end) = &horizontal.on_horizontal_drag_end {
                end(DragEndDetails {
                    velocity: incular_gestures::Velocity {
                        pixels_per_second: Offset::new(velocity.x, 0.0),
                    },
                    primary_velocity: Some(velocity.x),
                    ..details
                });
            }
            if let Some(end) = &vertical.on_vertical_drag_end {
                end(DragEndDetails {
                    velocity: incular_gestures::Velocity {
                        pixels_per_second: Offset::new(0.0, velocity.y),
                    },
                    primary_velocity: Some(velocity.y),
                    ..details
                });
            }
        });
        GestureCallbacks {
            on_pan_start: Some(start),
            on_pan_update: Some(update),
            on_pan_end: Some(end),
            ..GestureCallbacks::default()
        }
    }

    /// Scrollable viewports from `element` outward holding the live
    /// lease for the controller they render, innermost first; entry
    /// zero owns the gesture. A render merely referencing a
    /// controller drives nothing: attachment rules forbid live sharing
    /// (a second claim fails with `DuplicateScrollAttachment`), so the
    /// lease check drops failed-claim renders, unlaid-out viewports,
    /// and mid-replacement transients. Each live lease is unique, so
    /// each controller appears at most once and one record never takes
    /// two drives from a sample. Successful configurations always hold
    /// their leases, so this changes nothing for them.
    /// The scroll behavior a viewport resolved from its ambient
    /// `ScrollConfiguration`.
    pub(super) fn viewport_scroll_behavior(
        &self,
        viewport: ElementId,
    ) -> crate::scroll_behavior::ResolvedScrollBehavior {
        let Some(element) = self.elements.get(viewport.0) else {
            return Default::default();
        };
        let Some(render) = self.renders.get(element.render.0) else {
            return Default::default();
        };
        match render.object.kind() {
            RenderKind::Scroll { behavior, .. } => *behavior,
            RenderKind::SliverViewport { config } => config.behavior,
            RenderKind::ListWheelScrollView { .. }
            | RenderKind::TwoDimensionalScrollView { .. } => element
                .render_context
                .read_shared::<crate::ScrollBehavior>()
                .map_or_else(Default::default, |behavior| behavior.resolve()),
            _ => Default::default(),
        }
    }

    pub(super) fn scrollable_viewport_chain(&self, element: ElementId) -> ViewportChain {
        self.scrollable_viewport_chain_matching(element, |_, _, _| false)
    }

    pub(super) fn keyboard_scrollable_viewport(
        &self,
        element: ElementId,
    ) -> Option<(ElementId, ScrollController, Axis, bool, ScrollPhysics)> {
        // Flutter's inner horizontal Scrollable is nearest to a grid cell.
        // ScrollAction resolves ownership first, then checks the intent axis.
        self.scrollable_viewport_chain_matching(element, |_, _, axis| axis == Axis::Horizontal)
            .into_iter()
            .next()
    }

    fn scrollable_drag_viewport_chain(&self, element: ElementId) -> ViewportChain {
        self.scrollable_viewport_chain_matching(element, |behavior, innermost, _| {
            behavior == crate::DiagonalDragBehavior::None || innermost
        })
    }

    fn scrollable_viewport_chain_matching(
        &self,
        mut element: ElementId,
        include_two_dimensional: impl Fn(crate::DiagonalDragBehavior, bool, Axis) -> bool,
    ) -> ViewportChain {
        let mut chain = ViewportChain::new();
        // Flutter reads the tolerance's device pixel ratio from the metrics.
        let device_pixel_ratio = self.environment.scale_factor as f32;
        while let Some(node) = self.elements.get(element.0) {
            let render = node.render;
            let Some(render) = self.renders.get(render.0) else {
                break;
            };
            match render.object.kind() {
                RenderKind::Scroll {
                    controller,
                    axis,
                    reverse,
                    physics,
                    ..
                } if self.viewport_lease_live(element, controller) => {
                    chain.push((
                        element,
                        controller.clone(),
                        *axis,
                        *reverse,
                        physics.with_device_pixel_ratio(device_pixel_ratio),
                    ));
                }
                RenderKind::SliverViewport { config }
                    if self.viewport_lease_live(element, &config.controller) =>
                {
                    chain.push((
                        element,
                        config.controller.clone(),
                        config.axis,
                        config.reverse,
                        config.physics.with_device_pixel_ratio(device_pixel_ratio),
                    ));
                }
                RenderKind::ListWheelScrollView { config } => {
                    let (controller, physics) = config.scroll_interaction();
                    if self.viewport_lease_live(element, controller) {
                        chain.push((
                            element,
                            controller.clone(),
                            Axis::Vertical,
                            false,
                            physics.with_device_pixel_ratio(device_pixel_ratio),
                        ));
                    }
                }
                RenderKind::TwoDimensionalScrollView { config } => {
                    let innermost = chain.is_empty();
                    for (controller, axis, reverse, physics) in config.scroll_interactions() {
                        if include_two_dimensional(config.diagonal_drag_behavior, innermost, axis)
                            && self.viewport_lease_live(element, controller)
                        {
                            chain.push((
                                element,
                                controller.clone(),
                                axis,
                                reverse,
                                physics.with_device_pixel_ratio(device_pixel_ratio),
                            ));
                        }
                    }
                }
                _ => {}
            }
            let Some(parent) = self.parent(element) else {
                break;
            };
            element = parent;
        }
        chain
    }

    /// The innermost live viewport where a read-only selection began.
    /// Snapping page positions do not consume selection edge drags.
    #[doc(hidden)]
    pub fn selection_edge_scroll_owner(
        &self,
        anchor: ElementId,
        down: Offset,
    ) -> Option<(ElementId, ScrollController)> {
        self.scrollable_viewport_chain(anchor)
            .into_iter()
            .find(|(id, controller, _, _, physics)| {
                physics.allows_selection_edge_scrolling()
                    && physics.should_accept_user_offset(
                        controller.offset(),
                        controller.min_offset(),
                        controller.max_offset(),
                    )
                    && self
                        .element_bounds(*id)
                        .is_some_and(|rect| rect.contains(down))
            })
            .map(|(id, controller, ..)| (id, controller))
    }

    /// Geometry for one selection auto-scroll step. The original pointer
    /// may be outside both dimensions, so the hit sample is clamped inside
    /// the viewport independently of the overshoot on its primary axis.
    #[doc(hidden)]
    pub fn selection_edge_scroll_geometry(
        &self,
        owner: ElementId,
        controller: &ScrollController,
        pointer: Offset,
    ) -> Option<(f32, Offset)> {
        let (element, live, axis, reverse, physics) =
            self.scrollable_viewport_chain(owner).into_iter().next()?;
        if element != owner
            || &live != controller
            || !physics.allows_selection_edge_scrolling()
            || !physics.should_accept_user_offset(
                controller.offset(),
                controller.min_offset(),
                controller.max_offset(),
            )
        {
            return None;
        }
        let bounds = self.element_bounds(owner)?;
        let right = bounds.origin.x + bounds.size.width;
        let bottom = bounds.origin.y + bounds.size.height;
        if ![
            pointer.x,
            pointer.y,
            bounds.origin.x,
            bounds.origin.y,
            right,
            bottom,
        ]
        .into_iter()
        .all(f32::is_finite)
            || right <= bounds.origin.x
            || bottom <= bounds.origin.y
        {
            return None;
        }
        let over = match axis {
            Axis::Horizontal => pointer.x - pointer.x.clamp(bounds.origin.x, right),
            Axis::Vertical => pointer.y - pointer.y.clamp(bounds.origin.y, bottom),
        }
        .clamp(-20., 20.);
        let over = if reverse { -over } else { over };
        let current = controller.offset();
        let delta =
            (current + over).clamp(controller.min_offset(), controller.max_offset()) - current;
        if delta.abs() < 1. {
            return None;
        }
        let dx = (bounds.size.width * 0.5).min(0.5);
        let dy = (bounds.size.height * 0.5).min(0.5);
        let sample = Offset::new(
            pointer.x.clamp(bounds.origin.x + dx, right - dx),
            pointer.y.clamp(bounds.origin.y + dy, bottom - dy),
        );
        Some((delta, sample))
    }

    /// The `dragStartBehavior` of a scrollable viewport element.
    pub(super) fn viewport_drag_start_behavior(&self, element: ElementId) -> DragStartBehavior {
        self.elements
            .get(element.0)
            .and_then(|node| self.renders.get(node.render.0))
            .map_or(DragStartBehavior::Start, |render| {
                match render.object.kind() {
                    RenderKind::Scroll {
                        drag_start_behavior,
                        ..
                    } => *drag_start_behavior,
                    RenderKind::SliverViewport { config } => config.drag_start_behavior,
                    RenderKind::TwoDimensionalScrollView { config } => config.drag_start_behavior,
                    _ => DragStartBehavior::Start,
                }
            })
    }

    /// Whether `element` holds this tree's live attachment for
    /// `controller`: one of its stored leases names the controller's
    /// current attachment identity. Identities are never reused, so a
    /// match proves liveness; stale leases and failed claims never match.
    pub(super) fn viewport_lease_live(
        &self,
        element: ElementId,
        controller: &ScrollController,
    ) -> bool {
        let Some(live) = controller.attachment_id() else {
            return false;
        };
        self.scroll_attachments.get(&element).is_some_and(|leases| {
            leases
                .iter()
                .any(|lease| lease.controller() == controller && lease.id() == live)
        })
    }

    fn grid_drag_mode(&self, element: ElementId) -> Option<crate::DiagonalDragBehavior> {
        let render = self.renders.get(self.elements.get(element.0)?.render.0)?;
        match render.object.kind() {
            RenderKind::TwoDimensionalScrollView { config } => Some(config.diagonal_drag_behavior),
            _ => None,
        }
    }

    /// Press-time scroll links must still name a controller on the same
    /// mounted viewport. A grid may hold two independent live leases.
    fn viewport_scroll_attachment_is_live(
        &self,
        element: ElementId,
        controller: &ScrollController,
        attachment: u64,
    ) -> bool {
        if controller.attachment_id() != Some(attachment)
            || !self.viewport_lease_live(element, controller)
        {
            return false;
        }
        let Some(render) = self
            .elements
            .get(element.0)
            .and_then(|node| self.renders.get(node.render.0))
        else {
            return false;
        };
        match render.object.kind() {
            RenderKind::Scroll {
                controller: current,
                ..
            } => current == controller,
            RenderKind::SliverViewport { config } => &config.controller == controller,
            RenderKind::ListWheelScrollView { config } => {
                config.scroll_interaction().0 == controller
            }
            RenderKind::TwoDimensionalScrollView { config } => config
                .scroll_interactions()
                .iter()
                .any(|(current, ..)| *current == controller),
            _ => false,
        }
    }

    /// Whether the captured scroll member still names the viewport and
    /// metric attachment that opened its bracket. A replacement or lease
    /// change invalidates the stream, even when the controller is reused.
    fn captured_scroll_bracket_is_live(
        &self,
        key: GestureArenaKey,
        member: GestureArenaMember,
        bracket: &ScrollBracket,
    ) -> bool {
        let Some(candidate) = self.input.active_gestures.get(&key).and_then(|active| {
            active
                .members
                .iter()
                .find(|candidate| candidate.member == member)
        }) else {
            return false;
        };
        if !self.viewport_scroll_attachment_is_live(
            candidate.element,
            &bracket.controller,
            bracket.attachment,
        ) {
            return false;
        }
        let primary_accepts = bracket.controller.accepts_viewport_drag();
        let grid_mode = self.grid_drag_mode(candidate.element);
        let Some(parallel) = &bracket.parallel_grid else {
            return primary_accepts
                && grid_mode.is_none_or(|mode| mode == crate::DiagonalDragBehavior::None);
        };
        // The outer vertical dimension owns the pan recognizer even when
        // its scroll range is empty. Flutter's inner horizontal position
        // enables that recognizer if it can scroll. Require both live
        // attachments but allow either position to accept the gesture.
        let Some(mode) = grid_mode.filter(|mode| *mode != crate::DiagonalDragBehavior::None) else {
            return false;
        };
        parallel.pan.mode.set(mode);
        bracket.outer.iter().any(|link| {
            link.attachment == parallel.attachment
                && self.viewport_scroll_attachment_is_live(
                    link.element,
                    &link.controller,
                    link.attachment,
                )
                && (primary_accepts || link.controller.accepts_viewport_drag())
        })
    }

    pub(super) fn refresh_grid_pan_contacts(
        &mut self,
        horizontal: u64,
        vertical: u64,
        mode: crate::DiagonalDragBehavior,
        retire_shared: bool,
        dimensions_rearmed_pan: bool,
    ) {
        let shared = mode != crate::DiagonalDragBehavior::None;
        let retired = self
            .input
            .scroll_brackets
            .iter()
            .filter_map(|(&key, bracket)| {
                if bracket.attachment != horizontal && bracket.attachment != vertical {
                    return None;
                }
                // Switching recognizer types or withdrawing the shared pan's
                // policy retires the stream, not just its current activity.
                if bracket.parallel_grid.is_some() != shared || (shared && retire_shared) {
                    return Some(key);
                }
                if let Some(parallel) = &bracket.parallel_grid {
                    // Flutter cancels the old scroll hold/drag when it rearms
                    // the same pan recognizer. A recognizer still competing
                    // with a child has not started its drag and stays pending.
                    if dimensions_rearmed_pan
                        && self.input.gesture_arena.disposition(key, bracket.member)
                            == Some(GestureDisposition::Accepted)
                    {
                        return Some(key);
                    }
                    parallel.pan.mode.set(mode);
                }
                None
            })
            .collect::<Vec<_>>();
        for key in retired {
            self.cancel_gesture_stream(key, true);
        }
    }

    pub(super) fn refresh_grid_extent_contacts(
        &mut self,
        horizontal: u64,
        vertical: u64,
        horizontal_accepts: bool,
        vertical_accepts: bool,
    ) {
        if horizontal_accepts && vertical_accepts {
            return;
        }
        let retired = |attachment| {
            (attachment == horizontal && !horizontal_accepts)
                || (attachment == vertical && !vertical_accepts)
        };
        let mut contacts = Vec::new();
        for (&key, bracket) in &mut self.input.scroll_brackets {
            if let Some(pan) = &bracket.parallel_grid {
                // A shared pan stays registered while its ranges are empty.
                // A pending contender can still resolve after they return,
                // but a pan that already won cannot carry its drag across.
                if retired(bracket.attachment)
                    && retired(pan.attachment)
                    && self.input.gesture_arena.disposition(key, bracket.member)
                        != Some(GestureDisposition::Pending)
                {
                    contacts.push(key);
                }
            } else {
                if bracket
                    .cross
                    .as_ref()
                    .is_some_and(|cross| retired(cross.attachment))
                {
                    bracket.cross = None;
                }
                if retired(bracket.attachment) {
                    contacts.push(key);
                }
            }
        }
        for key in contacts {
            self.retire_scroll_contact_for_extent(key);
        }
    }

    /// Opens the scroll bracket for an accepted motion action on this
    /// stream's scroll member — unless a live token already owns it.
    /// Takeover by another driver simply leaves a stale token behind;
    /// its finish stays silent while the newer activity survives. Only
    /// a closed bracket re-opens here: when someone else owns an open
    /// bracket, moves drive under it and this stream takes nothing.
    fn open_scroll_bracket(
        &mut self,
        key: GestureArenaKey,
        member: GestureArenaMember,
        details: Option<ScrollDragDetails>,
    ) {
        let Some(attachment) = self
            .input
            .scroll_brackets
            .get(&key)
            .filter(|bracket| bracket.member == member)
            .map(|bracket| bracket.attachment)
        else {
            return;
        };
        let Some(viewport) = self.input.active_gestures.get(&key).and_then(|active| {
            active
                .members
                .iter()
                .find(|candidate| candidate.member == member)
                .map(|candidate| candidate.element)
        }) else {
            return;
        };
        let strategy = self
            .viewport_scroll_behavior(viewport)
            .multitouch_drag_strategy;
        self.join_scroll_contact(key, attachment, strategy);
        let bracket = self
            .input
            .scroll_brackets
            .get_mut(&key)
            .expect("live scroll contact");
        if let Some(parallel) = &bracket.parallel_grid
            && let Some(link) = bracket
                .outer
                .iter_mut()
                .find(|link| link.attachment == parallel.attachment)
            && link.controller.current_activity_id().is_none()
        {
            link.activity = Some(details.map_or_else(
                || link.controller.start_owned_activity(ActivityOrigin::Drag),
                |details| link.controller.start_owned_drag_activity(details),
            ));
        }
        let live = bracket
            .activity
            .as_ref()
            .is_some_and(|activity| activity.is_current());
        if live || bracket.controller.current_activity_id().is_some() {
            return;
        }
        bracket.nested_header_activity = bracket
            .controller
            .nested_scroll_coordinator()
            .and_then(|scope| scope.outer())
            .filter(|outer| *outer != bracket.controller && outer.has_clients())
            .filter(|outer| outer.current_activity_id().is_none())
            .map(|outer| {
                let activity = outer.start_owned_activity(ActivityOrigin::Drag);
                (outer, activity)
            });
        if bracket.controller.current_activity_id().is_none() {
            bracket.activity = Some(details.map_or_else(
                || {
                    bracket
                        .controller
                        .start_owned_activity(ActivityOrigin::Drag)
                },
                |details| bracket.controller.start_owned_drag_activity(details),
            ));
        }
    }

    /// A scroll member whose drag starts along its bracket's cross axis
    /// drives that viewport from now on: the bracket and the member's
    /// element switch to it, so liveness, remainder routing and the
    /// release fling all follow the viewport that actually moves. Returns
    /// false if the recognizer accepted along a retired axis.
    fn adopt_cross_scroll(
        &mut self,
        key: GestureArenaKey,
        member: GestureArenaMember,
        axis: Axis,
    ) -> bool {
        let Some(bracket) = self.input.scroll_brackets.get_mut(&key) else {
            return true;
        };
        if bracket.member != member || bracket.axis == axis {
            return true;
        }
        if bracket
            .cross
            .as_ref()
            .is_none_or(|cross| cross.axis != axis)
        {
            // A press-time cross axis may still accept in the recognizer
            // after the old ancestor route has been retired. Never
            // dispatch its callbacks against either attachment.
            return false;
        }
        let cross = *bracket.cross.take().expect("checked above");
        bracket.controller = cross.controller;
        bracket.attachment = cross.attachment;
        bracket.physics = cross.physics;
        bracket.release = cross.release;
        bracket.axis = cross.axis;
        bracket.drag_driver = cross.drag_driver;
        bracket.outer = cross.outer;
        if let Some(candidate) = self.input.active_gestures.get_mut(&key).and_then(|active| {
            active
                .members
                .iter_mut()
                .find(|candidate| candidate.member == member)
        }) {
            candidate.element = cross.element;
        }
        true
    }

    /// Closes and forgets the scroll bracket for a dying stream. Only a
    /// still-current token emits `End`; anything else stays silent.
    /// Propagated outer tenures close innermost-ancestor first, then
    /// the gesture's own. Idempotent: missing entries are simply clean
    /// already.
    pub(super) fn finish_scroll_bracket(&mut self, key: GestureArenaKey) {
        if let Some((bracket, _)) = self.take_scroll_contact(key) {
            if let Some((_, activity)) = bracket.nested_header_activity {
                activity.finish();
            }
            for link in bracket.outer {
                if let Some(activity) = link.activity {
                    activity.finish();
                }
            }
            if let Some(activity) = bracket.activity {
                activity.finish();
            }
        }
    }

    /// A vanished range retires only the scroll contender. In particular,
    /// a press that has not yet resolved can still complete as a tap on a
    /// retained child. Once scrolling won, never revive the losing tap.
    pub(super) fn retire_scroll_contact_for_extent(&mut self, key: GestureArenaKey) {
        let Some(member) = self
            .input
            .scroll_brackets
            .get(&key)
            .map(|bracket| bracket.member)
        else {
            return;
        };
        if self.input.gesture_arena.disposition(key, member) == Some(GestureDisposition::Accepted) {
            self.cancel_gesture_stream(key, true);
            return;
        }
        if self.input.gesture_arena.disposition(key, member) == Some(GestureDisposition::Pending)
            && self.promote_pending_scroll_ancestor(key, member)
        {
            return;
        }
        self.finish_scroll_bracket(key);
        self.input.gesture_arena.reject(key, member);
        if let Some(active) = self.input.active_gestures.get_mut(&key) {
            active
                .members
                .retain(|candidate| candidate.member != member);
        }
    }

    fn promote_pending_scroll_ancestor(
        &mut self,
        key: GestureArenaKey,
        member: GestureArenaMember,
    ) -> bool {
        let same_axis = self.input.scroll_brackets.get(&key).and_then(|bracket| {
            bracket.outer.iter().position(|link| {
                link.axis == bracket.axis
                    && self.viewport_scroll_attachment_is_live(
                        link.element,
                        &link.controller,
                        link.attachment,
                    )
                    && link.controller.accepts_viewport_drag()
            })
        });
        if let Some(index) = same_axis {
            let bracket = self
                .input
                .scroll_brackets
                .get_mut(&key)
                .expect("pending bracket");
            let link = bracket
                .outer
                .drain(..=index)
                .next_back()
                .expect("captured ancestor");
            let driver = ScrollDragDriver::new(&link.controller);
            let (mut callbacks, release) = Self::scroll_drag_callbacks(
                driver.clone(),
                link.axis,
                link.reverse,
                link.physics,
                Rc::new(Cell::new(None)),
            );
            // The press could also have registered a perpendicular
            // contender. Keep it independent of the new same-axis owner.
            if let Some(cross) = bracket.cross.as_mut() {
                let reverse = cross
                    .controller
                    .viewport_axis_context()
                    .is_some_and(|(_, reverse)| reverse);
                let (other, release) = Self::scroll_drag_callbacks(
                    cross.drag_driver.clone(),
                    cross.axis,
                    reverse,
                    cross.physics,
                    Rc::new(Cell::new(None)),
                );
                cross.release = release;
                match cross.axis {
                    Axis::Horizontal => {
                        callbacks.on_horizontal_drag_start = other.on_horizontal_drag_start;
                        callbacks.on_horizontal_drag_update = other.on_horizontal_drag_update;
                        callbacks.on_horizontal_drag_end = other.on_horizontal_drag_end;
                    }
                    Axis::Vertical => {
                        callbacks.on_vertical_drag_start = other.on_vertical_drag_start;
                        callbacks.on_vertical_drag_update = other.on_vertical_drag_update;
                        callbacks.on_vertical_drag_end = other.on_vertical_drag_end;
                    }
                }
            }
            bracket.controller = link.controller;
            bracket.attachment = link.attachment;
            bracket.physics = link.physics;
            bracket.release = release;
            bracket.drag_driver = driver;
            self.retarget_pending_scroll_recognizer(
                key,
                member,
                link.element,
                link.physics,
                callbacks,
            );
            return true;
        }
        // An orthogonal ancestor was a separate contender at press time.
        // Keep its pending route, but withdraw the old axis immediately:
        // motion on the retired axis must not win this combined member.
        if let Some(cross) = self
            .input
            .scroll_brackets
            .get(&key)
            .and_then(|bracket| bracket.cross.as_deref())
            && self.viewport_scroll_attachment_is_live(
                cross.element,
                &cross.controller,
                cross.attachment,
            )
            && cross.controller.accepts_viewport_drag()
        {
            let (element, axis, physics) = (cross.element, cross.axis, cross.physics);
            let reverse = cross
                .controller
                .viewport_axis_context()
                .is_some_and(|(_, reverse)| reverse);
            let (callbacks, release) = Self::scroll_drag_callbacks(
                cross.drag_driver.clone(),
                axis,
                reverse,
                physics,
                Rc::new(Cell::new(None)),
            );
            let adopted = self.adopt_cross_scroll(key, member, axis);
            debug_assert!(adopted);
            if let Some(bracket) = self.input.scroll_brackets.get_mut(&key) {
                bracket.release = release;
                if bracket.grid_axis_resolution == GridAxisResolution::TwoAxes {
                    bracket.grid_axis_resolution = GridAxisResolution::RemainingAxis;
                }
            }
            self.retarget_pending_scroll_recognizer(key, member, element, physics, callbacks);
            return true;
        }
        false
    }

    fn retarget_pending_scroll_recognizer(
        &mut self,
        key: GestureArenaKey,
        member: GestureArenaMember,
        element: ElementId,
        physics: ScrollPhysics,
        mut callbacks: GestureCallbacks,
    ) {
        callbacks.drag_start_behavior = self.viewport_drag_start_behavior(element);
        if let Some(active) = self.input.active_gestures.get_mut(&key) {
            if let Some(candidate) = active
                .members
                .iter_mut()
                .find(|candidate| candidate.member == member)
            {
                candidate.element = element;
                if let Some(recognizer) = candidate.recognizer.as_mut() {
                    recognizer.set_callbacks(callbacks);
                    recognizer.set_fling_limits(FlingLimits {
                        min_velocity: Some(physics.min_fling_velocity()),
                        max_velocity: Some(physics.max_fling_velocity()),
                        min_distance: Some(physics.min_fling_distance()),
                    });
                }
            }
            if active.members.len() == 1 {
                active.element = element;
                self.input.pointer_captures.insert(key, element);
            }
        }
    }

    /// Dispatches a pointer event through the retained gesture arena for one
    /// window. Every hit-tested gesture ancestor joins the stream pending;
    /// callbacks run only after its recognizer wins (or is explicitly
    /// compatible with) that stream's arena.
    pub fn dispatch_gesture_in_window(
        &mut self,
        window: u64,
        event: PointerEvent,
    ) -> Option<ElementId> {
        self.dispatch_device_gesture_in_window(window, 0, event)
    }
    /// Device-aware pointer dispatch used by metadata-rich platform input.
    /// Native pointer numbers are only unique within their physical device, so
    /// the shared arena key carries both identities.
    pub fn dispatch_device_gesture_in_window(
        &mut self,
        window: u64,
        device: u64,
        event: PointerEvent,
    ) -> Option<ElementId> {
        self.dispatch_pointer_gesture_in_window(
            window,
            device,
            crate::raw_input::PointerDeviceKind::Unknown,
            event,
        )
    }
    /// Pointer dispatch that also carries the physical device kind, which
    /// recognizers use to pick their slop (Flutter `computeHitSlop` and
    /// `computePanSlop`). Sources that cannot report a kind use
    /// [`Self::dispatch_device_gesture_in_window`], which is `Unknown`.
    pub fn dispatch_pointer_gesture_in_window(
        &mut self,
        window: u64,
        device: u64,
        kind: crate::raw_input::PointerDeviceKind,
        event: PointerEvent,
    ) -> Option<ElementId> {
        let hit = if event.phase == incular_core::PointerPhase::Down {
            self.pointer_hit_test(event.position)
        } else {
            PointerHitTest::default()
        };
        self.dispatch_pointer_gesture_with_target(
            window,
            device,
            kind,
            0,
            incular_core::PointerSampleMetadata::EMPTY,
            event,
            false,
            hit.target(),
            hit.coincident_gestures(),
            None,
            hit.paragraph_gesture(event.phase),
        )
    }
    /// [`Self::dispatch_pointer_gesture_in_window`] over a hit test the
    /// caller already ran at `event.position`. Only a press reads it.
    pub fn dispatch_pointer_gesture_with_hit(
        &mut self,
        window: u64,
        device: u64,
        kind: crate::raw_input::PointerDeviceKind,
        event: PointerEvent,
        hit: &PointerHitTest,
    ) -> Option<ElementId> {
        self.dispatch_pointer_gesture_with_target(
            window,
            device,
            kind,
            0,
            incular_core::PointerSampleMetadata::EMPTY,
            event,
            false,
            hit.target(),
            hit.coincident_gestures(),
            None,
            hit.paragraph_gesture(event.phase),
        )
    }
    /// [`Self::dispatch_pointer_gesture_with_hit`] for a press that carries its
    /// button mask. A press made with a secondary or tertiary button competes
    /// only with that button's tap and long-press callbacks (Flutter
    /// `allowedButtonsFilter`); a press with no recognized button takes no part.
    pub fn dispatch_pointer_gesture_with_hit_buttons(
        &mut self,
        window: u64,
        device: u64,
        kind: crate::raw_input::PointerDeviceKind,
        buttons: u32,
        event: PointerEvent,
        hit: &PointerHitTest,
    ) -> Option<ElementId> {
        self.dispatch_pointer_gesture_with_target(
            window,
            device,
            kind,
            buttons,
            incular_core::PointerSampleMetadata::EMPTY,
            event,
            false,
            hit.target(),
            hit.coincident_gestures(),
            None,
            hit.paragraph_gesture(event.phase),
        )
    }
    /// [`Self::dispatch_pointer_gesture_with_hit_buttons`] for an event that
    /// carries the native sample to `GestureDetector`, preserving both
    /// mapped gesture force and any calibrated device pressure.
    /// A sample without pressure keeps force presses out of the arena.
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch_pointer_gesture_with_hit_sample(
        &mut self,
        window: u64,
        device: u64,
        kind: crate::raw_input::PointerDeviceKind,
        buttons: u32,
        sample: incular_core::PointerSampleMetadata,
        event: PointerEvent,
        hit: &PointerHitTest,
    ) -> Option<ElementId> {
        self.dispatch_pointer_gesture_with_target(
            window,
            device,
            kind,
            buttons,
            sample,
            event,
            false,
            hit.target(),
            hit.coincident_gestures(),
            None,
            hit.paragraph_gesture(event.phase),
        )
    }
    /// Routes a complete pointer sample to the retained detector arena.
    /// The sample's synthesized flag reaches drag and scale velocity tracking.
    pub fn dispatch_pointer_gesture_raw_with_hit(
        &mut self,
        window: u64,
        raw: crate::raw_input::RawPointerEvent,
        hit: &PointerHitTest,
    ) -> Option<ElementId> {
        self.dispatch_pointer_gesture_raw_with_selection_drag(window, raw, hit, None)
    }

    /// Routes the runtime's second-touch selection candidate alongside an
    /// ancestor scroll recognizer. The drag still has to win the arena.
    #[doc(hidden)]
    pub fn dispatch_pointer_gesture_raw_with_selection_drag(
        &mut self,
        window: u64,
        raw: crate::raw_input::RawPointerEvent,
        hit: &PointerHitTest,
        selection: Option<ElementId>,
    ) -> Option<ElementId> {
        self.dispatch_pointer_gesture_with_target(
            window,
            raw.device,
            raw.kind,
            raw.buttons,
            raw.sample,
            raw.legacy(),
            raw.synthesized,
            hit.target(),
            hit.coincident_gestures(),
            selection,
            hit.paragraph_gesture(raw.phase),
        )
    }

    #[doc(hidden)]
    pub fn selectable_drag_can_update(&self, window: u64, device: u64, pointer: u64) -> bool {
        let key = GestureArenaKey::pointer_device(window, device, pointer);
        self.input
            .active_gestures
            .get(&key)
            .and_then(|gesture| gesture.selectable_drag)
            .is_none_or(|drag| {
                self.input.gesture_arena.disposition(key, drag.member)
                    == Some(GestureDisposition::Accepted)
            })
    }

    /// A mouse press over an actionable literal span belongs to neither
    /// activation nor the surrounding region until its arena resolves.
    #[doc(hidden)]
    pub fn selectable_drag_defers_press(&self, window: u64, device: u64, pointer: u64) -> bool {
        let key = GestureArenaKey::pointer_device(window, device, pointer);
        self.input
            .active_gestures
            .get(&key)
            .and_then(|gesture| gesture.selectable_drag)
            .is_some_and(|drag| drag.defer_press)
    }

    fn selectable_drag_member(
        &mut self,
        key: GestureArenaKey,
        element: ElementId,
        raw: crate::raw_input::RawPointerEvent,
        horizontal_only: bool,
    ) -> ActiveGestureMember {
        let update: Rc<dyn Fn(crate::gestures::DragUpdateDetails)> = Rc::new(|_| {});
        let mut callbacks = GestureCallbacks {
            drag_start_behavior: incular_core::DragStartBehavior::Down,
            ..GestureCallbacks::default()
        };
        if horizontal_only {
            callbacks.on_horizontal_drag_update = Some(update);
        } else {
            callbacks.on_pan_update = Some(update);
        }
        let mut recognizer = PointerGestureRecognizer::new(callbacks);
        recognizer.set_gesture_settings(self.gesture_settings_at(element));
        let _ = recognizer.observe_raw(raw);
        ActiveGestureMember {
            element,
            member: self.input.gesture_arena.add(key, false),
            kind: RetainedGestureKind::Pointer,
            recognizer: Some(recognizer),
            force_press: None,
            live_tap_buttons: None,
            on_cancel: None,
        }
    }

    /// Whether a physical pointer has joined the ordinary gesture arena.
    #[doc(hidden)]
    pub fn has_active_pointer_gesture(&self, window: u64, device: u64, pointer: u64) -> bool {
        self.input
            .active_gestures
            .contains_key(&GestureArenaKey::pointer_device(window, device, pointer))
    }

    fn register_mounted_tap_contact(&mut self, element: ElementId, key: GestureArenaKey) -> bool {
        use std::collections::hash_map::Entry;
        match self.input.mounted_tap_contacts.entry(element) {
            Entry::Vacant(entry) => {
                entry.insert(MountedTapContacts {
                    primary: Some(key),
                    additional: Vec::new(),
                });
                true
            }
            Entry::Occupied(mut entry) => {
                // Once the primary lifts, its already-tracked contacts
                // must finish before a later press can become primary.
                let group = entry.get_mut();
                if group.primary == Some(key) {
                    return true;
                }
                if group.primary.is_some() && !group.additional.contains(&key) {
                    group.additional.push(key);
                }
                false
            }
        }
    }

    pub(super) fn release_mounted_tap_contact(&mut self, key: GestureArenaKey) {
        self.input.mounted_tap_contacts.retain(|_, group| {
            if group.primary == Some(key) {
                group.primary = None;
            } else {
                group.additional.retain(|contact| *contact != key);
            }
            group.primary.is_some() || !group.additional.is_empty()
        });
    }

    /// The editor around `hit` that places its caret from a press there. The
    /// runtime routes such a press, so the editor is no member of the arena.
    fn editor_taking_taps(&self, hit: ElementId) -> Option<ElementId> {
        self.text_field_ancestor(hit).filter(|&editor| {
            self.can_request_focus(editor)
                && (!self.text_field_renderer_ignores_pointer(editor)
                    || self.text_field_has_selection_gesture_builder(editor))
        })
    }

    fn release_quiet_tap_contenders(&mut self, key: GestureArenaKey, owner: ElementId) {
        let Some(group) = self.input.mounted_tap_contacts.get(&owner) else {
            return;
        };
        if group.primary != Some(key) {
            return;
        }
        let contacts = group.additional.clone();
        for contact in contacts {
            let Some(active) = self.input.active_gestures.get_mut(&contact) else {
                continue;
            };
            let Some(index) = active.quiet_taps.iter().position(|tap| *tap == owner) else {
                continue;
            };
            active.quiet_taps.remove(index);
            if active.quiet_taps.is_empty()
                && !active.yields_taps
                && let [only] = active.members.as_slice()
                && matches!(only.kind, RetainedGestureKind::SharedDrag(_))
                && self.input.gesture_arena.disposition(contact, only.member)
                    == Some(GestureDisposition::Pending)
            {
                self.accept_sole_press(contact);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch_pointer_gesture_with_target(
        &mut self,
        window: u64,
        device: u64,
        kind: crate::raw_input::PointerDeviceKind,
        buttons: u32,
        sample: incular_core::PointerSampleMetadata,
        event: PointerEvent,
        synthesized: bool,
        target: Option<RenderObjectId>,
        coincident_gestures: &[ElementId],
        selection_drag: Option<ElementId>,
        paragraph_gesture: Option<super::painting::ParagraphGestureHit>,
    ) -> Option<ElementId> {
        use incular_core::{PointerDeviceKind, PointerPhase};

        let key = GestureArenaKey::pointer_device(window, device, event.pointer);
        self.flush_single_tap_deadlines(event.time);
        if matches!(event.phase, PointerPhase::Down) {
            if self.input.active_gestures.contains_key(&key)
                || !self.input.raw_gesture_streams.contains_key(&key)
            {
                self.cancel_gesture_stream(key, true);
            }
            let hit = target
                .and_then(|render| self.element_for_render(render))
                .or_else(|| coincident_gestures.first().copied())?;
            let primary = crate::gestures::PointerButtonClass::of_press(buttons)
                == Some(crate::gestures::PointerButtonClass::Primary);
            let elements = self.gesture_route_elements(hit, coincident_gestures);
            // Fall back to the hit element itself when no gesture
            // ancestor participates: touch-drag scrolling below claims
            // otherwise-unclaimed presses on scrollable viewports.
            // Flutter's `InkWell` is a tap recognizer of its own: when the
            // press lands on an enabled button below every gesture detector
            // on the route, the button is the innermost tap competitor and
            // wins the tap arena. The outer detectors keep their drag, long
            // press and scale recognizers, which still win by moving or
            // holding past their thresholds.
            // A text editor competes the same way, and on touch it takes the
            // long press too.
            let inside_all = |inner: &ElementId| {
                primary
                    && elements
                        .iter()
                        .all(|candidate| self.is_ancestor(*candidate, *inner))
            };
            let inner_editor = self.editor_taking_taps(hit).filter(inside_all).is_some();
            let inner_tap = inner_editor
                || self
                    .button_ancestor(hit)
                    .is_some_and(|(button, _)| inside_all(&button));
            let editor_takes_long_press = inner_editor && kind == PointerDeviceKind::Touch;
            let element = elements.first().copied().unwrap_or(hit);
            let mut active = ActiveGesture {
                element,
                members: Vec::new(),
                selectable_drag: None,
                paragraph_gesture: None,
                cancelled_elements: FastHashSet::default(),
                start: event.position,
                drag_refused: false,
                quiet_taps: Vec::new(),
                yields_taps: inner_tap,
                projected_secondary_tap: false,
            };
            if primary && let Some(hit) = paragraph_gesture {
                use incular_text::TextSpanGestureKind;
                let gesture = hit.gesture.clone();
                let invoke: Rc<dyn Fn()> = Rc::new(move || gesture.invoke());
                let mut callbacks = GestureCallbacks::default();
                match hit.gesture.kind {
                    TextSpanGestureKind::Tap => callbacks.on_tap = Some(invoke),
                    TextSpanGestureKind::LongPress => callbacks.on_long_press = Some(invoke),
                    TextSpanGestureKind::DoubleTap => callbacks.on_double_tap = Some(invoke),
                }
                let mut recognizer = PointerGestureRecognizer::new(callbacks);
                recognizer.set_gesture_settings(self.gesture_settings_at(hit.owner));
                if hit.gesture.kind == TextSpanGestureKind::DoubleTap {
                    let memo = self
                        .input
                        .paragraph_tap_memories
                        .entry(hit.owner)
                        .or_default()
                        .entry(hit.span)
                        .or_insert_with(|| ParagraphTapMemory {
                            recognizer: hit.gesture.clone(),
                            memory: Default::default(),
                        });
                    if memo.recognizer != hit.gesture {
                        *memo = ParagraphTapMemory {
                            recognizer: hit.gesture,
                            memory: Default::default(),
                        };
                    }
                    recognizer.set_tap_memory(memo.memory.clone());
                }
                if let Some(local) = self
                    .render_id(hit.owner)
                    .and_then(|render| self.pointer_listener_mapping(render))
                {
                    local.configure_recognizer(&mut recognizer);
                }
                let _ = recognizer.observe_raw(crate::raw_input::RawPointerEvent {
                    synthesized,
                    ..crate::raw_input::RawPointerEvent::new(
                        event.pointer,
                        device,
                        kind,
                        buttons,
                        event.position,
                        event.phase,
                        event.time,
                    )
                });
                let member = self.input.gesture_arena.add(key, false);
                active.paragraph_gesture = Some(hit.owner);
                active.members.push(ActiveGestureMember {
                    element: hit.owner,
                    member,
                    kind: RetainedGestureKind::Pointer,
                    recognizer: Some(recognizer),
                    force_press: None,
                    live_tap_buttons: None,
                    on_cancel: None,
                });
                if kind == PointerDeviceKind::Mouse
                    && self.selectable_keyboard_region(hit.owner).is_some()
                {
                    let member = self.selectable_drag_member(
                        key,
                        hit.owner,
                        crate::raw_input::RawPointerEvent {
                            synthesized,
                            ..crate::raw_input::RawPointerEvent::new(
                                event.pointer,
                                device,
                                kind,
                                buttons,
                                event.position,
                                event.phase,
                                event.time,
                            )
                        },
                        false,
                    );
                    active.selectable_drag = Some(RuntimeSelectionDrag {
                        member: member.member,
                        defer_press: true,
                    });
                    active.members.push(member);
                }
            }
            let mut force_press_decisions = Vec::new();
            let mut eager_drags = Vec::new();
            // Renderer taps are still handled by the runtime. Register the
            // optional pressure recognizer here so it competes with ordinary
            // scroll, raw force and application gestures in the same arena.
            if primary
                && incular_gestures::ForcePressGestureRecognizer::supports_pressure_sample(sample)
                && let Some(field) = self.text_field_ancestor(hit)
                && self.text_field_has_force_selection(field)
            {
                let settings = self.gesture_settings_at(field);
                let notices = self.input.editor_force_selections.get_or_insert_default();
                let record = |starting| {
                    let notices = notices.clone();
                    move |details: incular_gestures::ForcePressDetails| {
                        notices.borrow_mut().push(EditorForceSelection {
                            field,
                            position: details.global_position,
                            starting,
                        });
                    }
                };
                let recognizer = incular_gestures::ForcePressGestureRecognizer::new()
                    .gesture_settings(settings)
                    .on_start(record(true))
                    .on_end(record(false));
                let member = self.input.gesture_arena.add(key, false);
                let local = self
                    .render_id(field)
                    .and_then(|render| self.render_world_transform(render).inverse());
                let mut force_press = ForcePressMember {
                    recognizer: incular_gestures::ArenaGestureRecognizer::new(recognizer),
                    local,
                    pointer: event.pointer,
                    editor: true,
                };
                let decision = force_press.observe(force_press_event(
                    event, device, kind, buttons, sample, local,
                ));
                force_press_decisions.push((member, decision));
                active.yields_taps = true;
                active.members.push(ActiveGestureMember {
                    element: field,
                    member,
                    kind: RetainedGestureKind::ForcePress,
                    recognizer: None,
                    force_press: Some(Box::new(force_press)),
                    live_tap_buttons: None,
                    on_cancel: None,
                });
            }
            for candidate in elements {
                let Some(callbacks) = self.gesture_callbacks(candidate) else {
                    continue;
                };
                if !callbacks.allows_pointer_device(kind) {
                    continue;
                }
                let drag_source = self.drag_source(candidate);
                let shared_drag = primary
                    .then(|| self.shared_application_drag(candidate, &callbacks))
                    .flatten();
                // A press competes only with the callbacks of its own button.
                let mut live_tap_buttons = callbacks.on_any_tap.is_some().then_some(buttons);
                let mut callbacks = if let Some(source) = &drag_source {
                    let mask = if buttons == 0 {
                        incular_core::PRIMARY_POINTER_BUTTON
                    } else {
                        buttons
                    };
                    if !source.allows_buttons(mask) {
                        continue;
                    }
                    callbacks
                } else {
                    let Some(callbacks) = callbacks.for_button_mask(buttons) else {
                        self.reject_deferred_tap_at(candidate);
                        self.interrupt_mounted_double_tap(candidate);
                        continue;
                    };
                    callbacks
                };
                if !primary && !callbacks.has_tap_callbacks() {
                    self.reject_deferred_tap_at(candidate);
                }
                let tracks_tap = callbacks.has_tap_callbacks() && !inner_tap;
                let owns_tap = tracks_tap && self.register_mounted_tap_contact(candidate, key);
                if tracks_tap && !owns_tap {
                    active.quiet_taps.push(candidate);
                }
                if !owns_tap {
                    callbacks.on_tap = None;
                    callbacks.on_tap_down = None;
                    callbacks.on_tap_up = None;
                    callbacks.on_tap_cancel = None;
                    callbacks.on_tap_move = None;
                    live_tap_buttons = None;
                }
                if callbacks.on_tap_down.is_some()
                    && buttons == incular_core::SECONDARY_POINTER_BUTTON
                    && self.projected_secondary_target(candidate).is_some()
                {
                    active.projected_secondary_tap = true;
                }
                if inner_tap {
                    callbacks.on_long_press_down = None;
                    callbacks.on_long_press_cancel = None;
                }
                if editor_takes_long_press {
                    callbacks.on_long_press = None;
                    callbacks.on_long_press_start = None;
                    callbacks.on_long_press_move_update = None;
                    callbacks.on_long_press_up = None;
                    callbacks.on_long_press_end = None;
                }
                if callbacks.has_tap_callbacks() {
                    // A new press on this detector replaces its ordinary
                    // tap candidate, even if its double recognizer ignores
                    // the new position or later rejects the second press.
                    self.input
                        .deferred_single_taps
                        .retain(|tap| tap.owner != candidate);
                }
                // A non-primary press reached the double-tap recognizer on
                // this route even though it cannot enter that arena. Reset
                // the pending pair. An admitted single above has already
                // replaced any older single belonging to this same detector.
                if !primary {
                    self.interrupt_mounted_double_tap(candidate);
                }
                if let Some(binding) = shared_drag {
                    if buttons != 0 && buttons != incular_core::PRIMARY_POINTER_BUTTON {
                        continue;
                    }
                    let member = self.input.gesture_arena.add(key, false);
                    let raw = raw_for_shared_drag(event, device, kind, buttons, synthesized);
                    let axis = binding.axis;
                    let drag =
                        self.shared_drag(window, candidate, binding, callbacks.drag_start_behavior);
                    if drag.observe_raw(raw) && drag.wants_acceptance() {
                        eager_drags.push(member);
                    }
                    active.members.push(ActiveGestureMember {
                        element: candidate,
                        member,
                        kind: RetainedGestureKind::SharedDrag(axis),
                        recognizer: None,
                        force_press: None,
                        live_tap_buttons: None,
                        on_cancel: callbacks.on_cancel.clone(),
                    });
                    continue;
                }
                if callbacks.has_pointer_recognizer() {
                    let member = self.input.gesture_arena.add(key, false);
                    let mut recognizer = PointerGestureRecognizer::new(callbacks.clone());
                    recognizer.set_gesture_settings(self.gesture_settings_at(candidate));
                    if drag_source.is_some() {
                        recognizer.set_retained_multidrag(true);
                    }
                    // Flutter's `Draggable` without an affinity uses
                    // `ImmediateMultiDragGestureRecognizer`.
                    if drag_source
                        .as_ref()
                        .is_some_and(|source| source.affinity().is_none())
                    {
                        recognizer.set_immediate_drag(true);
                    }
                    // Flutter `LongPressDraggable` and the delayed reorder
                    // listener use a `DelayedMultiDragGestureRecognizer`: one
                    // recognizer that starts the drag after the delay.
                    if let Some(delay) = drag_source
                        .as_ref()
                        .and_then(|source| source.start_delay(kind))
                    {
                        recognizer.set_delayed_drag(Some(delay));
                    }
                    if callbacks.has_double_tap_callbacks() {
                        let memory = self
                            .input
                            .tap_memories
                            .entry(candidate)
                            .or_default()
                            .clone();
                        recognizer.set_tap_memory(memory);
                    }
                    // Flutter reports local positions through the event
                    // transform of the recognizing widget.
                    if let Some(local) = self
                        .render_id(candidate)
                        .and_then(|render| self.pointer_listener_mapping(render))
                    {
                        local.configure_recognizer(&mut recognizer);
                    }
                    let _ = recognizer.observe_raw(crate::raw_input::RawPointerEvent {
                        synthesized,
                        ..crate::raw_input::RawPointerEvent::new(
                            event.pointer,
                            device,
                            kind,
                            buttons,
                            event.position,
                            event.phase,
                            event.time,
                        )
                    });
                    active.members.push(ActiveGestureMember {
                        element: candidate,
                        member,
                        kind: RetainedGestureKind::Pointer,
                        recognizer: Some(recognizer),
                        force_press: None,
                        live_tap_buttons,
                        on_cancel: callbacks.on_cancel.clone(),
                    });
                }
                if callbacks.on_scale_update.is_some()
                    || callbacks.on_scale_start.is_some()
                    || callbacks.on_scale_end.is_some()
                {
                    let on_update = callbacks.on_scale_update.clone();
                    let on_start = callbacks.on_scale_start.clone();
                    let on_end = callbacks.on_scale_end.clone();
                    let member = self.input.gesture_arena.add(key, true);
                    // Flutter's `GestureDetector` hands its own
                    // `dragStartBehavior` (default `start`) to the scale
                    // recognizer.
                    let drag_start_behavior = callbacks.drag_start_behavior;
                    let mut scale =
                        self.input
                            .scale_gestures
                            .remove(&candidate)
                            .unwrap_or_else(|| {
                                ScaleGestureDetector::with_callbacks(on_update, on_start, on_end)
                                    .with_drag_start_behavior(drag_start_behavior)
                            });
                    scale.set_gesture_settings(self.gesture_settings_at(candidate));
                    // Flutter reports local focal points through the
                    // event transform of the recognizing widget.
                    if let Some(local) = self
                        .render_id(candidate)
                        .and_then(|render| self.render_world_transform(render).inverse())
                    {
                        scale.set_local_transform(local);
                    }
                    let _ = scale.observe_raw(crate::raw_input::RawPointerEvent::new(
                        event.pointer,
                        device,
                        kind,
                        0,
                        event.position,
                        event.phase,
                        event.time,
                    ));
                    self.input.scale_gestures.insert(candidate, scale);
                    active.members.push(ActiveGestureMember {
                        element: candidate,
                        member,
                        kind: RetainedGestureKind::Scale,
                        recognizer: None,
                        force_press: None,
                        live_tap_buttons: None,
                        on_cancel: callbacks.on_cancel.clone(),
                    });
                }
                // Flutter `ForcePressGestureRecognizer.addAllowedPointer`: a
                // device without pressure sensing does not join the arena.
                if primary
                    && callbacks.has_force_press()
                    && incular_gestures::ForcePressGestureRecognizer::supports_pressure_sample(
                        sample,
                    )
                {
                    let member = self.input.gesture_arena.add(key, false);
                    let local = self
                        .render_id(candidate)
                        .and_then(|render| self.render_world_transform(render).inverse());
                    let mut force_press = ForcePressMember {
                        recognizer: incular_gestures::ArenaGestureRecognizer::new(
                            callbacks.force_press_recognizer(),
                        ),
                        local,
                        pointer: event.pointer,
                        editor: false,
                    };
                    let decision = force_press.observe(force_press_event(
                        event, device, kind, buttons, sample, local,
                    ));
                    force_press_decisions.push((member, decision));
                    active.members.push(ActiveGestureMember {
                        element: candidate,
                        member,
                        kind: RetainedGestureKind::ForcePress,
                        recognizer: None,
                        force_press: Some(Box::new(force_press)),
                        live_tap_buttons: None,
                        on_cancel: callbacks.on_cancel.clone(),
                    });
                }
            }
            // A plain hit-tested label must continue through the runtime's
            // ordinary pointer route (for buttons, editable fields, and
            // read-only text selection). Only actual recognizers create an
            // arena stream or retain pointer capture — plus the
            // scrollable viewports above the hit, which join for touch
            // dragging whether or not application recognizers are already
            // on the stream. Presence never decides: the arena does. A
            // tap releases without motion, so the tap member wins and the
            // pending scroll member is rejected silently; a drag past
            // slop accepts through whichever axis member fires, and a
            // same-axis tie goes to the earlier-registered (innermost
            // application) member. The innermost viewport owns the
            // gesture; each ancestor viewport joins the remainder chain
            // and moves only what the inner viewports could not consume.
            if primary && !self.input.scroll_brackets.contains_key(&key) {
                let mut chain = self
                    .foreground_scroll_surfaces(Some(hit), coincident_gestures)
                    .find_map(|viewport| {
                        let chain = self.scrollable_drag_viewport_chain(viewport);
                        let &(element, ref controller, _, _, physics) = chain.first()?;
                        (element == viewport
                            && self.viewport_scroll_behavior(viewport).accepts_drag(kind)
                            && physics.should_accept_user_offset(
                                controller.offset(),
                                controller.min_offset(),
                                controller.max_offset(),
                            ))
                        .then_some(chain)
                    })
                    .unwrap_or_else(|| self.scrollable_drag_viewport_chain(hit));
                chain.retain(|(viewport, ..)| {
                    self.viewport_scroll_behavior(*viewport).accepts_drag(kind)
                });
                let never = incular_scroll::Scrollability::Never;
                // A combined 2D pan is owned by the vertical scrollable,
                // but either axis can admit the shared recognizer. Once
                // admitted, it sends actual pan deltas to both positions.
                // An ordinary independent position must still admit itself.
                let shared_owner = chain
                    .iter()
                    .find(|(_, _, _, _, physics)| physics.scrollability != never)
                    .and_then(|(viewport, ..)| {
                        self.grid_drag_mode(*viewport)
                            .filter(|mode| *mode != crate::DiagonalDragBehavior::None)
                            .map(|_| *viewport)
                    });
                chain.retain(|(viewport, _, _, _, physics)| {
                    physics.scrollability != never || shared_owner == Some(*viewport)
                });
                let pan_mode = chain.first().and_then(|first| {
                    self.grid_drag_mode(first.0).filter(|&mode| {
                        mode != crate::DiagonalDragBehavior::None
                            && chain
                                .get(1)
                                .is_some_and(|second| second.0 == first.0 && second.2 != first.2)
                    })
                });
                if pan_mode.is_some() {
                    if chain[0].2 == Axis::Horizontal {
                        chain.swap(0, 1);
                    }
                    for (_, _, _, _, physics) in &mut chain[..2] {
                        if physics.scrollability == never {
                            // Override admission on this captured pan only.
                            // Keep native axis physics, semantics and wheel
                            // policy unchanged outside this recognizer.
                            *physics = physics.always_scrollable();
                        }
                    }
                }
                // A NestedScrollView body joins its coordinator (Flutter inner
                // `PrimaryScrollController`).
                let coordinated = ScrollController::bind_drag_chain(
                    chain.iter().map(|(_, controller, ..)| controller),
                );
                // Flutter `ScrollPosition.hold`: the innermost viewport's
                // caught fling velocity is what its physics may carry into
                // the next drag.
                let mut held_velocity = 0.;
                for (index, (_, controller, ..)) in chain.iter().enumerate() {
                    controller.hold_pending_driven_activity();
                    let velocity = self.hold_scroll_flings(controller);
                    if index == 0 {
                        held_velocity = velocity;
                    }
                    // The outer ballistic can hide the inner viewport from
                    // hit testing. Its stop tap still holds the whole pair.
                    if let Some(scope) = controller.nested_outer_coordinator()
                        && let Some(inner) = scope.inner()
                        && !chain.iter().any(|(_, position, ..)| *position == inner)
                    {
                        inner.hold_pending_driven_activity();
                        self.hold_scroll_flings(&inner);
                    }
                }
                // The coordinator drives its outer position itself, so the
                // pair competes as one scrollable (Flutter accepts the body
                // drag before slop: `scroll__nested_scroll_view__drag_offsets`).
                if let Some(index) = coordinated {
                    chain.remove(index);
                }
                if let Some((viewport, controller, axis, reverse, physics)) = chain.first() {
                    let (viewport, controller, axis, reverse, physics) =
                        (*viewport, controller.clone(), *axis, *reverse, *physics);
                    if active.members.is_empty()
                        && let Some(selection) = selection_drag
                        && self.is_ancestor(viewport, selection)
                    {
                        // Child wins a same-axis claim on the second touch.
                        let member = self.selectable_drag_member(
                            key,
                            selection,
                            crate::raw_input::RawPointerEvent {
                                synthesized,
                                ..crate::raw_input::RawPointerEvent::new(
                                    event.pointer,
                                    device,
                                    kind,
                                    buttons,
                                    event.position,
                                    event.phase,
                                    event.time,
                                )
                            },
                            true,
                        );
                        active.selectable_drag = Some(RuntimeSelectionDrag {
                            member: member.member,
                            defer_press: false,
                        });
                        active.members.push(member);
                    }
                    let drag_driver = ScrollDragDriver::new(&controller);
                    let carried = if controller.nested_scroll_coordinator().is_some() {
                        0.
                    } else {
                        physics.carried_momentum(held_velocity)
                    };
                    let carried_velocity =
                        Rc::new(std::cell::Cell::new((carried != 0.).then_some(carried)));
                    let (callbacks, release) = Self::scroll_drag_callbacks(
                        drag_driver.clone(),
                        axis,
                        reverse,
                        physics,
                        carried_velocity,
                    );
                    let mut callbacks = callbacks;
                    let nested =
                        |links: &[(ElementId, ScrollController, Axis, bool, ScrollPhysics)]| {
                            links
                                .iter()
                                .map(
                                    |(element, controller, axis, reverse, physics)| NestedDrive {
                                        element: *element,
                                        attachment: controller
                                            .attachment_id()
                                            .expect("chain holds live leases"),
                                        controller: controller.clone(),
                                        axis: *axis,
                                        reverse: *reverse,
                                        physics: *physics,
                                        activity: None,
                                    },
                                )
                                .collect::<Vec<_>>()
                        };
                    // Flutter gives every `Scrollable` its own axis
                    // recognizer: the innermost viewport on the other axis
                    // competes through the same member, and wins when the
                    // drag crosses slop along its axis first.
                    let mut parallel_grid = None;
                    if let Some(mode) = pan_mode
                        && let Some((_, horizontal, Axis::Horizontal, reverse, physics)) =
                            chain.get(1)
                    {
                        let (horizontal_callbacks, horizontal_release) =
                            Self::scroll_drag_callbacks(
                                ScrollDragDriver::new(horizontal),
                                Axis::Horizontal,
                                *reverse,
                                *physics,
                                Rc::new(Cell::new(None)),
                            );
                        let pan = Rc::new(GridPanContact {
                            mode: Cell::new(mode),
                            origin: Cell::new(None),
                            locked: Cell::new(None),
                        });
                        callbacks =
                            Self::grid_pan_callbacks(pan.clone(), horizontal_callbacks, callbacks);
                        parallel_grid = Some(ParallelGridDrive {
                            attachment: horizontal
                                .attachment_id()
                                .expect("grid holds a live horizontal lease"),
                            pan,
                            release: horizontal_release,
                        });
                    }
                    let cross = parallel_grid
                        .is_none()
                        .then(|| chain.iter().position(|link| link.2 != axis))
                        .flatten()
                        .map(|index| {
                            let (element, controller, cross_axis, reverse, physics) =
                                chain[index].clone();
                            let drag_driver = ScrollDragDriver::new(&controller);
                            let (cross_callbacks, release) = Self::scroll_drag_callbacks(
                                drag_driver.clone(),
                                cross_axis,
                                reverse,
                                physics,
                                Rc::new(std::cell::Cell::new(None)),
                            );
                            match cross_axis {
                                Axis::Horizontal => {
                                    callbacks.on_horizontal_drag_start =
                                        cross_callbacks.on_horizontal_drag_start;
                                    callbacks.on_horizontal_drag_update =
                                        cross_callbacks.on_horizontal_drag_update;
                                    callbacks.on_horizontal_drag_end =
                                        cross_callbacks.on_horizontal_drag_end;
                                }
                                Axis::Vertical => {
                                    callbacks.on_vertical_drag_start =
                                        cross_callbacks.on_vertical_drag_start;
                                    callbacks.on_vertical_drag_update =
                                        cross_callbacks.on_vertical_drag_update;
                                    callbacks.on_vertical_drag_end =
                                        cross_callbacks.on_vertical_drag_end;
                                }
                            }
                            Box::new(CrossScroll {
                                element,
                                attachment: controller
                                    .attachment_id()
                                    .expect("chain holds live leases"),
                                controller,
                                physics,
                                release,
                                axis: cross_axis,
                                drag_driver,
                                outer: nested(&chain[index + 1..]),
                            })
                        });
                    // Flutter's `Scrollable` hands its `dragStartBehavior`
                    // to its drag recognizer.
                    callbacks.drag_start_behavior = self.viewport_drag_start_behavior(viewport);
                    let member = self.input.gesture_arena.add(key, false);
                    let mut recognizer = PointerGestureRecognizer::new(callbacks);
                    recognizer.set_gesture_settings(self.gesture_settings_at(viewport));
                    // As with an application drag recognizer, scrollable
                    // callbacks consume its local delta. The recognizer
                    // still evaluates touch slop in physical screen units.
                    if let Some(local) = self
                        .render_id(viewport)
                        .and_then(|render| self.pointer_listener_mapping(render))
                    {
                        local.configure_recognizer(&mut recognizer);
                    }
                    // Flutter's `Scrollable` hands its physics' fling
                    // thresholds to the drag recognizer.
                    recognizer.set_velocity_tracker(
                        self.viewport_scroll_behavior(viewport).velocity_tracker,
                    );
                    recognizer.set_fling_limits(FlingLimits {
                        min_velocity: Some(physics.min_fling_velocity()),
                        max_velocity: Some(physics.max_fling_velocity()),
                        min_distance: Some(physics.min_fling_distance()),
                    });
                    let _ = recognizer.observe_raw(crate::raw_input::RawPointerEvent {
                        synthesized,
                        ..crate::raw_input::RawPointerEvent::new(
                            event.pointer,
                            device,
                            kind,
                            0,
                            event.position,
                            event.phase,
                            event.time,
                        )
                    });
                    active.members.push(ActiveGestureMember {
                        element: viewport,
                        member,
                        kind: RetainedGestureKind::Pointer,
                        recognizer: Some(recognizer),
                        force_press: None,
                        live_tap_buttons: None,
                        on_cancel: None,
                    });
                    self.input.scroll_brackets.insert(
                        key,
                        ScrollBracket {
                            member,
                            attachment: controller
                                .attachment_id()
                                .expect("chain holds live leases"),
                            controller,
                            physics,
                            release,
                            activity: None,
                            nested_header_activity: None,
                            axis,
                            drag_driver,
                            outer: nested(&chain[1..]),
                            grid_axis_resolution: if chain.len() == 2
                                && self.grid_drag_mode(viewport)
                                    == Some(crate::DiagonalDragBehavior::None)
                                && cross
                                    .as_ref()
                                    .is_some_and(|cross| cross.element == viewport)
                            {
                                GridAxisResolution::TwoAxes
                            } else {
                                GridAxisResolution::Contested
                            },
                            cross,
                            parallel_grid,
                        },
                    );
                }
            }
            if active.members.is_empty() {
                return None;
            }
            // A scroll-only stream has exactly one member (its own);
            // coexistence streams carry application members alongside.
            // A stream that yields its taps to a button claims nothing until
            // one of its drag or long-press members wins.
            let scroll_only = active.yields_taps
                || (self.input.scroll_brackets.contains_key(&key) && active.members.len() == 1);
            // Each ancestor scrollable is its own drag recognizer in
            // Flutter, so a nested scroll stream is never a sole member
            // there: it keeps competing until slop, like any contested drag.
            let nested_scroll = self.input.scroll_brackets.get(&key).is_some_and(|bracket| {
                bracket.outer.iter().any(|link| {
                    bracket
                        .parallel_grid
                        .as_ref()
                        .is_none_or(|parallel| link.attachment != parallel.attachment)
                })
            });
            // Flutter's primary tap tracks later contacts without delivering
            // tap callbacks for them. Their presence still prevents a drag
            // from winning an uncontested press before it crosses slop.
            // The editor's tap is routed by the runtime, so it is not in
            // this retained member list. A scrollable above it is not
            // uncontested and must wait for motion instead of swallowing
            // the editor's release before it can place the caret.
            let selectable_tap_competes =
                kind == PointerDeviceKind::Touch && self.selectable_text_ancestor(hit).is_some();
            let runtime_tap_competes = scroll_only
                && primary
                && (selectable_tap_competes || self.editor_taking_taps(hit).is_some());
            if (runtime_tap_competes || !active.quiet_taps.is_empty())
                && let Some(bracket) = self.input.scroll_brackets.get_mut(&key)
            {
                bracket.grid_axis_resolution = GridAxisResolution::Contested;
            }
            let runtime_passes_down = scroll_only || active.selectable_drag.is_some();
            let sole_press = active.members.len() == 1
                && !active.yields_taps
                && !nested_scroll
                && !runtime_tap_competes
                && active.quiet_taps.is_empty();
            self.input.active_gestures.insert(key, active);
            self.input.pointer_captures.insert(key, element);
            for member in eager_drags {
                let entries = self.input.gesture_arena.accept(key, member);
                self.apply_arena_entries(key, entries);
            }
            // A force press can resolve on the press itself: a press already
            // past the start pressure claims the arena (Flutter `handleEvent`
            // for the down event).
            for (member, decision) in force_press_decisions {
                match decision {
                    GestureDecision::Accept(action) => {
                        let entries = self.input.gesture_arena.accept(key, member);
                        self.apply_arena_entries(key, entries);
                        if disposition_for(&self.input.gesture_arena.entries(key), member)
                            == GestureDisposition::Accepted
                        {
                            self.dispatch_gesture_action(key, member, action);
                        }
                    }
                    GestureDecision::Reject | GestureDecision::Cancelled => {
                        self.input.gesture_arena.reject(key, member);
                        self.apply_arena_entries(key, self.input.gesture_arena.entries(key));
                    }
                    GestureDecision::Pending => {}
                }
            }
            let shared_scroll = self
                .input
                .scroll_brackets
                .get(&key)
                .filter(|bracket| {
                    bracket.cross.is_none()
                        && self.scroll_group_has_live_activity(key.window, bracket.attachment)
                })
                .map(|bracket| bracket.member);
            if let Some(member) = shared_scroll {
                self.accept_continuing_scroll_contact(key, member);
            } else if sole_press {
                self.accept_sole_press(key);
            }
            if runtime_passes_down {
                // A pending scroll-only or selectable-text press claims nothing yet: buttons,
                // fields, and hover keep working until the drag actually
                // accepts and drives. The stream and capture above still
                // stand, so later moves reach slop evaluation. With
                // application members alongside, the stream reports
                // normally — the scroll member is just one pending
                // competitor among them.
                return None;
            }
            return Some(element);
        }

        let Some(active) = self.input.active_gestures.get(&key) else {
            if matches!(event.phase, PointerPhase::Up | PointerPhase::Cancel) {
                // A suppressed tap may have no arena member, but its contact
                // still needs to leave the owning detector's sequence.
                self.release_mounted_tap_contact(key);
            }
            return None;
        };
        let element = active.element;
        if !self.elements.contains(element.0) {
            self.cancel_gesture_stream(key, true);
            return None;
        }
        self.refresh_pending_projected_secondary_taps(key);
        let dispositions = self.input.gesture_arena.entries(key);
        // Flutter installs tap and monodrag as separate members. For a
        // single detector that stores both locally, a losing tap can leave
        // its remaining drag as the default winner without passing that slop.
        // Don't bypass slop when a different detector or scroll chain
        // still participates.
        let can_resolve_local_default = event.phase == incular_core::PointerPhase::Move
            && dispositions.len() == 1
            && !self.input.scroll_brackets.contains_key(&key)
            && !self.input.raw_gesture_streams.contains_key(&key);
        let mut accepts = Vec::new();
        let mut rejects = Vec::new();
        let mut callbacks = Vec::new();
        let mut scale_updates = Vec::new();
        if let Some(active) = self.input.active_gestures.get_mut(&key) {
            for candidate in &mut active.members {
                let disposition = disposition_for(&dispositions, candidate.member);
                match candidate.kind {
                    RetainedGestureKind::Pointer => {
                        let Some(recognizer) = candidate.recognizer.as_mut() else {
                            continue;
                        };
                        let raw = crate::raw_input::RawPointerEvent {
                            synthesized,
                            ..crate::raw_input::RawPointerEvent::new(
                                event.pointer,
                                device,
                                kind,
                                buttons,
                                event.position,
                                event.phase,
                                event.time,
                            )
                        };
                        let mut decision = recognizer.observe_raw(raw);
                        if can_resolve_local_default
                            && !active.yields_taps
                            && disposition == GestureDisposition::Pending
                            && matches!(
                                decision,
                                GestureDecision::Pending | GestureDecision::Reject
                            )
                            && let Some(action) =
                                recognizer.accept_remaining_drag_after_tap_loss(&event)
                        {
                            decision = GestureDecision::Accept(action);
                        }
                        match decision {
                            GestureDecision::Accept(action) => match disposition {
                                GestureDisposition::Accepted => {
                                    callbacks.push((candidate.member, action))
                                }
                                GestureDisposition::Pending => {
                                    accepts.push(PendingAccept::Pointer(candidate.member, action))
                                }
                                GestureDisposition::Rejected | GestureDisposition::Cancelled => {}
                            },
                            GestureDecision::Reject | GestureDecision::Cancelled
                                if disposition == GestureDisposition::Pending =>
                            {
                                rejects.push(candidate.member);
                            }
                            GestureDecision::Pending
                            | GestureDecision::Reject
                            | GestureDecision::Cancelled => {}
                        }
                    }
                    RetainedGestureKind::SharedDrag(axis) => {
                        if matches!(
                            disposition,
                            GestureDisposition::Rejected | GestureDisposition::Cancelled
                        ) {
                            continue;
                        }
                        let raw = raw_for_shared_drag(event, device, kind, buttons, synthesized);
                        if let Some(drag) =
                            self.input
                                .shared_drags
                                .get_mut(&(window, candidate.element, axis))
                        {
                            if drag.observe_raw(raw) && drag.wants_acceptance() {
                                accepts.push(PendingAccept::SharedDrag(candidate.member));
                            } else if raw.phase == PointerPhase::Move
                                && raw.buttons != incular_core::PRIMARY_POINTER_BUTTON
                                && disposition == GestureDisposition::Pending
                            {
                                rejects.push(candidate.member);
                            }
                        }
                    }
                    RetainedGestureKind::ForcePress => {
                        let Some(force_press) = candidate.force_press.as_mut() else {
                            continue;
                        };
                        if matches!(
                            disposition,
                            GestureDisposition::Rejected | GestureDisposition::Cancelled
                        ) {
                            continue;
                        }
                        let local = force_press.local;
                        match force_press
                            .observe(force_press_event(event, device, kind, 0, sample, local))
                        {
                            GestureDecision::Accept(action)
                                if disposition == GestureDisposition::Pending =>
                            {
                                accepts.push(PendingAccept::Pointer(candidate.member, action));
                            }
                            GestureDecision::Reject | GestureDecision::Cancelled
                                if disposition == GestureDisposition::Pending =>
                            {
                                rejects.push(candidate.member);
                            }
                            _ => {}
                        }
                    }
                    RetainedGestureKind::Scale => {
                        // This event is routed in hit order. An earlier
                        // exclusive claim in an undecided arena will reject
                        // this pending scale member. Do not let its contact
                        // restart a previously won scale before that loss.
                        if disposition == GestureDisposition::Pending
                            && matches!(
                                accepts.first(),
                                Some(PendingAccept::Pointer(..) | PendingAccept::SharedDrag(..))
                            )
                            && !dispositions
                                .iter()
                                .any(|entry| entry.disposition == GestureDisposition::Accepted)
                        {
                            continue;
                        }
                        let Some(scale) = self.input.scale_gestures.get_mut(&candidate.element)
                        else {
                            continue;
                        };
                        if matches!(
                            disposition,
                            GestureDisposition::Rejected | GestureDisposition::Cancelled
                        ) {
                            continue;
                        }
                        let details = scale.observe_raw(crate::raw_input::RawPointerEvent {
                            synthesized,
                            ..crate::raw_input::RawPointerEvent::new(
                                event.pointer,
                                device,
                                kind,
                                0,
                                event.position,
                                event.phase,
                                event.time,
                            )
                        });
                        if scale.wants_acceptance() {
                            accepts.push(PendingAccept::Scale(candidate.element, details));
                        } else if let Some(details) = details
                            && disposition == GestureDisposition::Accepted
                        {
                            scale_updates.push((candidate.element, details));
                        }
                    }
                }
            }
        }
        let had_rejections = !rejects.is_empty();
        let mut rejected_taps = Vec::new();
        for member in rejects {
            if event.phase == PointerPhase::Move
                && let Some(candidate) = self.input.active_gestures.get(&key).and_then(|active| {
                    active
                        .members
                        .iter()
                        .find(|candidate| candidate.member == member)
                })
                && candidate.kind == RetainedGestureKind::Pointer
            {
                rejected_taps.push(candidate.element);
            }
            self.input.gesture_arena.reject(key, member);
            self.apply_arena_entries(key, self.input.gesture_arena.entries(key));
        }
        // Claims resolve in route order, innermost first, as Flutter's
        // recognizers see each event: the first to pass its slop wins.
        for accept in accepts {
            match accept {
                PendingAccept::Pointer(member, action) => {
                    let entries = self.input.gesture_arena.accept(key, member);
                    self.apply_arena_entries(key, entries);
                    if disposition_for(&self.input.gesture_arena.entries(key), member)
                        == GestureDisposition::Accepted
                    {
                        callbacks.push((member, action));
                    }
                }
                PendingAccept::SharedDrag(member) => {
                    let entries = self.input.gesture_arena.accept(key, member);
                    self.apply_arena_entries(key, entries);
                }
                PendingAccept::Scale(scale_element, observed) => {
                    if let Some(details) = self.accept_scale(key.window, scale_element, observed) {
                        scale_updates.push((scale_element, details));
                    }
                }
            }
        }
        let grid_axis_uncontested = self.input.scroll_brackets.get(&key).is_some_and(|bracket| {
            bracket.grid_axis_resolution == GridAxisResolution::RemainingAxis
        });
        if (had_rejections || grid_axis_uncontested) && event.phase == PointerPhase::Move {
            // Settle the remaining drag after explicit claims from this
            // move. A retired grid axis or a pressure recognizer can
            // leave the arena before the survivor crosses its usual slop.
            self.accept_remaining_arena_drag(key, &event);
        }
        for owner in rejected_taps {
            self.release_quiet_tap_contenders(key, owner);
        }
        for (member, action) in callbacks {
            self.dispatch_gesture_action(key, member, action);
        }
        for (scale_element, details) in scale_updates {
            if let Some(scale) = self.input.scale_gestures.get(&scale_element) {
                scale.dispatch(details);
            }
        }
        let handled = !self.input.gesture_arena.entries(key).is_empty();
        // Scroll-claimed streams consume only while actually driving:
        // a pending press still belongs to buttons and hover, while a
        // live bracket suppresses them like any active gesture.
        let editor_force_won = self.input.editor_force_selections.is_some()
            && self.input.active_gestures.get(&key).is_some_and(|active| {
                active.members.iter().any(|candidate| {
                    candidate
                        .force_press
                        .as_ref()
                        .is_some_and(|force| force.editor)
                        && self.input.gesture_arena.disposition(key, candidate.member)
                            == Some(GestureDisposition::Accepted)
                })
            });
        let claimed = if let Some(drag) = self
            .input
            .active_gestures
            .get(&key)
            .and_then(|active| active.selectable_drag)
            .filter(|drag| drag.defer_press)
        {
            // Activation or another application's recognizer must suppress the
            // deferred text press. A selection win instead flows to Runtime.
            self.input.gesture_arena.entries(key).iter().any(|entry| {
                entry.member != drag.member && entry.disposition == GestureDisposition::Accepted
            })
        } else {
            editor_force_won
                || match self.input.scroll_brackets.get(&key) {
                    Some(bracket) => self.scroll_contact_is_driving(key, bracket),
                    None => handled,
                }
        };
        // A stream that yields its taps to a button claims the pointer
        // only once one of its members has won the arena.
        let claimed = if self
            .input
            .active_gestures
            .get(&key)
            .is_some_and(|active| active.yields_taps)
        {
            claimed
                && self
                    .input
                    .gesture_arena
                    .entries(key)
                    .iter()
                    .any(|entry| entry.disposition == GestureDisposition::Accepted)
        } else {
            claimed
        };
        if matches!(event.phase, PointerPhase::Up | PointerPhase::Cancel) {
            // A physical cancellation of an accepted drag goes through
            // Monodrag._checkEnd. If there is no end sample, cancellation
            // can still settle overscroll with zero velocity.
            let cancelled = event.phase == PointerPhase::Cancel;
            self.maybe_begin_fling(key, cancelled, kind != PointerDeviceKind::Trackpad);
            self.finish_drag(key, cancelled);
            self.cancel_gesture_stream(key, cancelled);
        } else {
            self.remove_scale_recognizers_when_idle();
        }
        claimed.then_some(element)
    }

    /// Pressure-selection results, delivered after physical gesture routing.
    #[doc(hidden)]
    pub fn take_editor_force_selections(&mut self) -> Vec<EditorForceSelection> {
        self.input
            .editor_force_selections
            .as_ref()
            .map_or_else(Vec::new, |notices| {
                std::mem::take(&mut *notices.borrow_mut())
            })
    }

    /// A held editor press settled as a long press. Pressure can no longer
    /// steal this same contact after the long-press deadline.
    #[doc(hidden)]
    pub fn withdraw_pending_editor_force(&mut self, field: ElementId) {
        if self.input.editor_force_selections.is_none() {
            return;
        }
        let pending = self
            .input
            .active_gestures
            .iter()
            .filter_map(|(&key, active)| {
                active.members.iter().find_map(|candidate| {
                    (candidate.element == field
                        && candidate
                            .force_press
                            .as_ref()
                            .is_some_and(|force| force.editor)
                        && self.input.gesture_arena.disposition(key, candidate.member)
                            == Some(GestureDisposition::Pending))
                    .then_some((key, candidate.member))
                })
            })
            .collect::<Vec<_>>();
        for (key, member) in pending {
            self.input.gesture_arena.reject(key, member);
            let entries = self.input.gesture_arena.entries(key);
            self.apply_arena_entries(key, entries);
        }
    }

    /// Lets the scroll physics decide whether a live drag settles or rests.
    /// Cancellation releases with zero velocity. On a ballistic handoff,
    /// the same token avoids an extra `End`/`Start` pair and subsequent
    /// frames drive it through [`pump_scroll_flings`](Self::pump_scroll_flings).
    /// Unaccepted presses and stale brackets drop without starting a drive.
    /// Propagated outer tenures always
    /// close here with `End`: only the gesture's own viewport goes
    /// ballistic. Fling remainder routing is a separate, unbuilt
    /// policy — this transfer never carries it implicitly.
    fn maybe_begin_fling(
        &mut self,
        key: GestureArenaKey,
        cancelled: bool,
        ignores_child_pointers: bool,
    ) {
        let Some((bracket, others_remain)) = self.take_scroll_contact(key) else {
            return;
        };
        let mut header = bracket.nested_header_activity;
        let finish_header = |header: &mut Option<(ScrollController, OwnedActivity)>| {
            if let Some((_, activity)) = header.take() {
                activity.finish();
            }
        };
        for link in bracket.outer {
            if let Some(activity) = link.activity {
                if !others_remain
                    && let Some(parallel) = &bracket.parallel_grid
                    && parallel.attachment == link.attachment
                {
                    self.release_parallel_grid_axis(
                        link.controller,
                        link.physics,
                        activity,
                        parallel.release.get(),
                        cancelled,
                        ignores_child_pointers,
                    );
                } else {
                    activity.finish();
                }
            }
        }
        let Some(activity) = bracket.activity else {
            finish_header(&mut header);
            // Cancelling a held contact (for example when a child tap
            // wins) returns to a zero-velocity ballistic. In range this
            // stays idle; beyond either extent it resumes the rebound.
            if !others_remain
                && bracket.controller.attachment_id() == Some(bracket.attachment)
                && !bracket.controller.is_scrolling()
                && !bracket.controller.has_pending_animation()
                && !bracket.controller.has_pending_ballistic()
                && bracket.controller.metrics().out_of_range()
            {
                let controller = bracket.controller;
                let from = controller.offset();
                if let Some(simulation) = bracket
                    .physics
                    .release_for_metrics(controller.metrics(), 0.)
                {
                    let activity = controller.start_owned_activity(ActivityOrigin::Drag);
                    self.input.scroll_flings.push(ScrollFlingDriver {
                        _completion: None,
                        geometry: None,
                        sample_initial_origin: bracket.physics.has_ballistic_factory(),
                        overscroll: simulation.may_overscroll(),
                        ignores_child_pointers: false,
                        simulation: simulation.into(),
                        started: None,
                        simulated: from,
                        expected_offset: from,
                        expected_revision: controller.revision(),
                        elapsed: 0.,
                        controller,
                        activity,
                    });
                }
            }
            return;
        };
        if others_remain {
            finish_header(&mut header);
            activity.finish();
            return;
        }
        if !activity.is_current() {
            finish_header(&mut header);
            return;
        }
        activity.release_drag_contact();
        // A listener that requested a driven scroll during the gesture
        // has already taken over by the time Flutter releases that drag.
        // Transfer its bracket directly instead of reporting an idle
        // interval and letting release physics replace the request.
        if !cancelled
            && !self.environment.animations_disabled()
            && let Some((request, completion)) = bracket.controller.take_tracked_drive()
        {
            finish_header(&mut header);
            self.start_driven_scroll(bracket.controller, request, completion);
            return;
        }
        let release = bracket.release.get();
        if release.is_none() && !cancelled {
            finish_header(&mut header);
            activity.finish();
            return;
        }
        let velocity = release.map_or(0., |release| release.velocity);
        let finish_release = |activity: OwnedActivity| {
            if let Some(release) = release {
                activity.finish_with_drag_details(release.details);
            } else {
                activity.finish();
            }
        };
        // A drive delegate replaces the ballistic with its own runs (Flutter
        // `_NestedScrollCoordinator.goBallistic`, the draggable sheet's extent
        // ballistic). The drag token continues on its own controller's run.
        if let Some(runs) = bracket
            .controller
            .delegated_ballistic(bracket.physics, velocity)
        {
            let mut own = Some(activity);
            for (controller, simulation) in runs {
                let activity =
                    if let Some(activity) = own.take_if(|_| controller == bracket.controller) {
                        activity
                    } else if let Some((_, activity)) =
                        header.take_if(|(outer, _)| *outer == controller)
                    {
                        activity
                    } else {
                        self.hold_scroll_flings(&controller);
                        controller.start_owned_activity(ActivityOrigin::Drag)
                    };
                let from = controller.offset();
                let expected_revision = controller.revision();
                self.input.scroll_flings.push(ScrollFlingDriver {
                    _completion: None,
                    geometry: controller.nested_scroll_coordinator().is_some().then(|| {
                        ScrollFlingGeometry::Nested(Self::ballistic_geometry(&controller))
                    }),
                    sample_initial_origin: controller.attached_physics().has_ballistic_factory(),
                    overscroll: simulation.may_overscroll(),
                    ignores_child_pointers: ignores_child_pointers
                        && !controller.metrics().out_of_range(),
                    simulation: simulation.into(),
                    started: None,
                    simulated: from,
                    expected_offset: from,
                    expected_revision,
                    elapsed: 0.,
                    controller,
                    activity,
                });
            }
            finish_header(&mut header);
            if let Some(activity) = own {
                finish_release(activity);
            }
            return;
        }
        finish_header(&mut header);
        let expected_offset = bracket.controller.offset();
        let expected_revision = bracket.controller.revision();
        // `ScrollPositionWithSingleContext.goBallistic`: the physics decides
        // from the release velocity (already zero under the recognizer's
        // `minFlingVelocity`) and the position. A bouncing position beyond an
        // extent springs back even at zero velocity; a clamping one rests
        // when nothing is left to do.
        let Some(simulation) = bracket
            .physics
            .release_for_metrics(bracket.controller.metrics(), velocity)
        else {
            finish_release(activity);
            return;
        };
        self.input.scroll_flings.push(ScrollFlingDriver {
            _completion: None,
            geometry: (!bracket.physics.has_ballistic_factory()
                && matches!(bracket.physics.snap, incular_scroll::SnapPhysics::None)
                && matches!(
                    bracket.physics.boundary,
                    incular_scroll::BoundaryPhysics::Clamping
                ))
            .then(|| {
                ScrollFlingGeometry::OrdinaryClamping(Self::ballistic_geometry(&bracket.controller))
            }),
            sample_initial_origin: bracket.physics.has_ballistic_factory(),
            ignores_child_pointers: ignores_child_pointers
                && !bracket.controller.metrics().out_of_range(),
            controller: bracket.controller,
            activity,
            simulation: simulation.into(),
            // Only bouncing physics let the position leave the content; the
            // clamping ones keep every ballistic step inside it.
            overscroll: matches!(
                bracket.physics.boundary,
                incular_scroll::BoundaryPhysics::Bouncing { .. }
            ),
            started: None,
            simulated: expected_offset,
            expected_offset,
            expected_revision,
            elapsed: 0.,
        });
    }

    /// Stops ongoing kinetic motion on the hit scroll path without
    /// applying a scroll delta. Every ancestor on that path is eligible;
    /// there is no single-winner pointer-signal resolution for cancellation.
    #[doc(hidden)]
    fn release_parallel_grid_axis(
        &mut self,
        controller: ScrollController,
        physics: ScrollPhysics,
        activity: OwnedActivity,
        release: Option<ScrollDragRelease>,
        cancelled: bool,
        ignores_child_pointers: bool,
    ) {
        if !activity.is_current() {
            return;
        }
        activity.release_drag_contact();
        if !cancelled
            && !self.environment.animations_disabled()
            && let Some((request, completion)) = controller.take_tracked_drive()
        {
            self.start_driven_scroll(controller, request, completion);
            return;
        }
        if release.is_none() && !cancelled {
            activity.finish();
            return;
        }
        let velocity = release.map_or(0.0, |release| release.velocity);
        let Some(simulation) = physics.release_for_metrics(controller.metrics(), velocity) else {
            if let Some(release) = release {
                activity.finish_with_drag_details(release.details);
            } else {
                activity.finish();
            }
            return;
        };
        let from = controller.offset();
        self.input.scroll_flings.push(ScrollFlingDriver {
            _completion: None,
            geometry: None,
            sample_initial_origin: physics.has_ballistic_factory(),
            overscroll: simulation.may_overscroll(),
            ignores_child_pointers: ignores_child_pointers && !controller.metrics().out_of_range(),
            simulation: simulation.into(),
            started: None,
            simulated: from,
            expected_offset: from,
            expected_revision: controller.revision(),
            elapsed: 0.0,
            controller,
            activity,
        });
    }

    pub fn cancel_pointer_scroll_inertia_at(&mut self, point: Offset) -> bool {
        let Some(target) = self
            .hit_test(point)
            .and_then(|render| self.element_for_render(render))
        else {
            return false;
        };
        let mut handled = false;
        for (_, controller, _, _, physics) in
            self.scrollable_viewport_chain_matching(target, |_, _, _| true)
        {
            let attachment = controller.attachment_id();
            let kinetic = self
                .input
                .scroll_flings
                .iter()
                .any(|driver| driver.controller == controller)
                || controller.has_pending_ballistic();
            if kinetic {
                self.hold_scroll_flings(&controller);
            }
            let pixels = controller.offset();
            let beyond = pixels < controller.min_offset() || pixels > controller.max_offset();
            if (kinetic || beyond)
                && controller.attachment_id() == attachment
                && controller.current_activity_id().is_none()
            {
                controller.request_ballistic(0., physics);
            }
            handled |= kinetic || beyond;
        }
        handled
    }

    /// Flutter `ScrollPosition.hold`, which `Scrollable._handleDragDown` calls
    /// when a pointer goes down on a viewport: a flinging viewport stops where
    /// it is and its ballistic bracket closes with `End`. A drag that follows
    /// starts a fresh bracket; a release without one leaves it idle.
    ///
    /// Returns the velocity the held fling had (`ScrollActivity.velocity`),
    /// which the next drag may carry forward.
    pub(super) fn hold_scroll_flings(&mut self, controller: &ScrollController) -> f32 {
        let mut held_velocity = 0.;
        for driver in self
            .input
            .scroll_flings
            .extract_if(.., |driver| &driver.controller == controller)
        {
            held_velocity = driver.simulation.dx(driver.elapsed);
            driver.activity.finish();
        }
        held_velocity
    }

    pub(super) fn retarget_scroll_drive(
        input: &mut InputState,
        previous: &incular_scroll::MetricAttachment,
        next: &incular_scroll::MetricAttachment,
        preserve_released_fling: bool,
    ) {
        for driver in &mut input.scroll_flings {
            if &driver.controller != previous.controller() {
                continue;
            }
            let expected = incular_scroll::OwnedDrive {
                offset: driver.expected_offset,
                revision: driver.expected_revision,
            };
            let driven = if driver.overscroll {
                None
            } else {
                driver.activity.try_retarget_drive(previous, next, expected)
            };
            let transferred = driven.or_else(|| {
                // Both an in-range fling and a spring after pointer-up can
                // reuse their built-in simulation while the bounds are
                // unchanged. Nested/recomputed and provider-defined
                // simulations can still reference the old handle.
                if !preserve_released_fling
                    || !matches!(
                        driver.geometry,
                        None | Some(ScrollFlingGeometry::OrdinaryClamping(_))
                    )
                    || !matches!(driver.simulation, ScrollTickerMotion::BuiltIn(_))
                {
                    return None;
                }
                driver
                    .activity
                    .try_retarget_released_fling(previous, next, expected)
            });
            if let Some(committed) = transferred {
                driver.controller = next.controller().clone();
                driver.expected_offset = committed.offset;
                driver.expected_revision = committed.revision;
                return;
            }
        }
    }

    fn ballistic_geometry(controller: &ScrollController) -> (f32, f32, f32) {
        (
            controller.min_offset(),
            controller.max_offset(),
            controller.viewport_extent(),
        )
    }

    fn refresh_nested_ballistic(&self, driver: &mut ScrollFlingDriver, now: Instant) -> bool {
        let Some(ScrollFlingGeometry::Nested(previous)) = driver.geometry else {
            return true;
        };
        let controller = &driver.controller;
        let geometry = Self::ballistic_geometry(controller);
        if previous == geometry {
            return true;
        }
        let velocity = driver.simulation.dx(driver.elapsed);
        let physics = controller
            .attached_physics()
            .with_device_pixel_ratio(self.environment.scale_factor as f32);
        let offset = controller.offset();
        let simulation = controller
            .delegated_ballistic(physics, velocity)
            .and_then(|runs| {
                runs.into_iter().find_map(|(position, simulation)| {
                    (position == *controller).then_some(simulation)
                })
            })
            .or_else(|| physics.release_for_metrics(controller.metrics(), velocity));
        let Some(simulation) = simulation else {
            return false;
        };
        driver.geometry = Some(ScrollFlingGeometry::Nested(geometry));
        driver.overscroll = simulation.may_overscroll();
        driver.simulated = if driver.sample_initial_origin {
            offset
        } else {
            simulation.x(0.)
        };
        driver.simulation = simulation.into();
        driver.started = Some(now);
        driver.elapsed = 0.;
        driver.expected_offset = offset;
        driver.expected_revision = controller.revision();
        true
    }

    fn refresh_local_ballistic(driver: &mut ScrollFlingDriver, now: Instant) -> bool {
        let (previous, ordinary) = match driver.geometry {
            Some(ScrollFlingGeometry::OrdinaryClamping(previous)) => (previous, true),
            Some(ScrollFlingGeometry::Rebound(previous)) => (previous, false),
            _ => return true,
        };
        let controller = &driver.controller;
        let geometry = Self::ballistic_geometry(controller);
        if previous == geometry {
            return true;
        }
        if !driver.activity.is_current()
            || controller.offset() != driver.expected_offset
            || controller.revision() != driver.expected_revision
        {
            // Do not mistake a layout correction or external command for a
            // range change that preserved the live sample.
            return false;
        }
        let velocity = driver.simulation.dx(driver.elapsed);
        let (min, max, _) = geometry;
        let position = controller.offset();
        let Some(simulation) = controller
            .attached_physics()
            .ballistic_simulation(position, velocity, min, max)
        else {
            return false;
        };
        // applyNewDimensions restarts the ticker on this layout frame.
        driver.geometry = Some(if ordinary {
            ScrollFlingGeometry::OrdinaryClamping(geometry)
        } else {
            ScrollFlingGeometry::Rebound(geometry)
        });
        driver.overscroll = simulation.may_overscroll();
        driver.simulated = simulation.x(0.);
        driver.simulation = simulation.into();
        driver.started = Some(now);
        driver.elapsed = 0.;
        driver.activity.set_velocity(velocity);
        if controller.metrics().out_of_range() {
            driver.ignores_child_pointers = false;
        }
        true
    }

    /// Carries a running drive over a correction its own viewport applied
    /// while it laid out (Flutter's `correctBy`, which keeps the activity).
    /// `before` is the offset and revision the layout started from: a drive
    /// that expected anything else had already lost the position. An
    /// application's own simulation has absolute positions, which a
    /// correction outdates, so it still ends.
    pub(super) fn rebase_scroll_drives(
        &mut self,
        controller: &ScrollController,
        before: incular_scroll::OwnedDrive,
    ) {
        for driver in &mut self.input.scroll_flings {
            let follows = match driver.simulation {
                ScrollTickerMotion::BuiltIn(_) => true,
                ScrollTickerMotion::Custom { steers, .. } => steers,
            };
            if follows
                && driver.controller == *controller
                && driver.activity.is_current()
                && driver.expected_offset == before.offset
                && driver.expected_revision == before.revision
            {
                driver.expected_offset = controller.offset();
                driver.expected_revision = controller.revision();
            }
        }
    }

    fn refresh_local_ballistics(&mut self, now: Instant) {
        let stopped: Vec<_> = self
            .input
            .scroll_flings
            .extract_if(.., |driver| !Self::refresh_local_ballistic(driver, now))
            .collect();
        for driver in stopped {
            driver.activity.finish();
        }
    }

    /// Pumps live ballistic tenures once per frame. Returns whether any
    /// driver remains (the runtime requests another frame while true and
    /// idles otherwise). Each driver integrates one decay step and
    /// drives it through its owned token; a decayed driver finishes its
    /// bracket with `End`. Reduced motion settles every driver in place
    /// with no motion.
    ///
    /// Ownership is verified twice per step, never inferred from a
    /// post-callback offset read. The pre-tick comparison below catches
    /// jumps between frames; the drive itself commits through the token
    /// and snapshots the committed offset/revision before its `Update`
    /// listeners run, and the post-callback check distinguishes what
    /// those listeners did. A listener jump or bounds change closes the
    /// driver's own tenure without overwriting the new position; a
    /// listener takeover leaves the driver stale, so it drops silently
    /// with the newer activity intact. A same-value listener jump is a
    /// no-op command and disturbs nothing.
    pub fn pump_scroll_flings(&mut self, now: Instant, animations_disabled: bool) -> bool {
        self.start_scroll_animations(animations_disabled);
        if self.input.scroll_flings.is_empty() {
            return false;
        }
        // Drain first so every fate below owns its driver: finishing
        // takes the token by value, and dropped drivers tear down
        // silently through it.
        let drivers = std::mem::take(&mut self.input.scroll_flings);
        let mut moved = 0u64;
        for mut driver in drivers {
            if animations_disabled {
                driver.activity.finish();
                continue;
            }
            if !driver.activity.is_current() {
                continue;
            }
            if !Self::refresh_local_ballistic(&mut driver, now)
                || !self.refresh_nested_ballistic(&mut driver, now)
            {
                driver.activity.finish();
                continue;
            }
            if driver.controller.offset() != driver.expected_offset
                || driver.controller.revision() != driver.expected_revision
            {
                // Programmatic jump, bounds clamp, pending-request
                // application, or controller replacement took visual
                // control between frames: close the tenure this driver
                // still owns. The revision half catches writes that land
                // back on the same offset; same-value commands bump
                // nothing and never trip it.
                driver.activity.finish();
                continue;
            }
            // The simulation clock starts at the first frame after the
            // release (`AnimationController` starts its ticker there), so
            // that frame only arms it.
            let started = if let Some(started) = driver.started {
                started
            } else {
                driver.started = Some(now);
                if !driver.sample_initial_origin {
                    driver.activity.set_velocity(driver.simulation.dx(0.));
                    self.input.scroll_flings.push(driver);
                    continue;
                }
                now
            };
            let elapsed = now.saturating_duration_since(started).as_secs_f32();
            driver.elapsed = elapsed;
            let mut position = driver.simulation.x(elapsed);
            let velocity = driver.simulation.dx(elapsed);
            let naturally_done = driver.simulation.is_done(elapsed);
            let mut settled = naturally_done;
            let absolute_sample = matches!(driver.simulation, ScrollTickerMotion::Custom { .. });
            if absolute_sample {
                // Application simulations can run arbitrary code. Their
                // stale sample must not overwrite a controller edit.
                if !driver.activity.is_current() {
                    continue;
                }
                if driver.controller.revision() != driver.expected_revision {
                    driver.activity.finish();
                    continue;
                }
            }
            if let ScrollTickerMotion::Custom {
                move_to: Some(move_to),
                ..
            } = &driver.simulation
            {
                use incular_scroll::{ScrollDriveMove, ScrollDriveSample};
                let decision = move_to(ScrollDriveSample {
                    metrics: driver.controller.metrics(),
                    position,
                    velocity,
                    finished: naturally_done,
                });
                if !driver.activity.is_current() {
                    continue;
                }
                if driver.controller.revision() != driver.expected_revision {
                    driver.activity.finish();
                    continue;
                }
                match decision {
                    ScrollDriveMove::Continue(value) => position = value,
                    ScrollDriveMove::FinishAt(value) => {
                        position = value;
                        settled = true;
                    }
                    ScrollDriveMove::Stop => {
                        driver.activity.finish();
                        continue;
                    }
                }
            }
            if !position.is_finite() {
                driver.activity.finish();
                continue;
            }
            // Land on the simulation's end even after an unclamped bounce.
            // Rounded per-frame increments can leave a spring a fraction of
            // a pixel from its exact extent after the last frame.
            let offset_delta = if settled || absolute_sample {
                position - driver.expected_offset
            } else {
                position - driver.simulated
            };
            let step = FlingFrame {
                offset_delta,
                settled,
            };
            driver.simulated = position;
            if step.settled && step.offset_delta == 0. {
                driver.activity.finish();
                continue;
            }
            let previous = driver.controller.offset();
            // `BallisticScrollActivity.velocity` and
            // `DrivenScrollActivity.velocity`, read by
            // `recommendDeferredLoading`.
            // Flutter's AnimationController is stopped before it reports
            // the terminal sample. The movement callback still sees the
            // trajectory derivative; observers see the activity's velocity.
            let activity_velocity = if absolute_sample && naturally_done {
                0.
            } else {
                velocity
            };
            driver.activity.set_velocity(activity_velocity);
            // Bouncing physics and the springs back from an extent own the
            // overscroll, so they drive without clamping to the content.
            let drive = if absolute_sample {
                driver
                    .activity
                    .drive_simulation_sample(position, activity_velocity)
            } else if driver.overscroll {
                driver.activity.drive_unclamped(step.offset_delta)
            } else {
                driver
                    .activity
                    .drive_with_velocity(step.offset_delta, velocity)
            };
            let Some(committed) = drive else {
                // Ownership passed to a newer activity before the drive:
                // the stale driver drops with the new bracket intact.
                continue;
            };
            if !driver.activity.is_current() {
                // An `Update` listener took over mid-drive: stay silent,
                // never finish another activity's bracket.
                continue;
            }
            if driver.controller.offset() != committed.offset
                || driver.controller.revision() != committed.revision
            {
                // An `Update` listener jumped or changed bounds mid-drive:
                // close this driver's own tenure without writing over the
                // application's position.
                driver.activity.finish();
                continue;
            }
            if step.settled {
                driver.activity.finish();
                continue;
            }
            // A hard-clamped fling pushing outward ends on the step
            // that reaches the boundary — including when that step
            // moved. Decay never reverses direction, so no later step
            // could leave again; demanding another frame would only
            // rediscover the same wall. The final movement and its
            // notification above are preserved.
            let reached_boundary = if absolute_sample {
                position > driver.controller.max_offset()
                    || position < driver.controller.min_offset()
            } else {
                !driver.overscroll
                    && ((step.offset_delta > 0.
                        && committed.offset >= driver.controller.max_offset())
                        || (step.offset_delta < 0.
                            && committed.offset <= driver.controller.min_offset()))
            };
            if reached_boundary {
                driver.activity.finish();
                continue;
            }
            if committed.offset != previous {
                moved += 1;
            }
            // The driver's own committed write — not a post-callback
            // read — is the next step's expectation, offset and
            // revision together.
            driver.expected_offset = committed.offset;
            driver.expected_revision = committed.revision;
            // Flutter restores child hit testing as soon as a ballistic
            // position leaves its range, for the rest of that activity.
            if driver.ignores_child_pointers && driver.controller.metrics().out_of_range() {
                driver.ignores_child_pointers = false;
            }
            self.input.scroll_flings.push(driver);
        }
        self.diagnostics.scroll_events += moved;
        self.start_handed_over_ballistics(now);
        !self.input.scroll_flings.is_empty()
    }

    /// Starts the ballistics a drive delegate handed to a list while this
    /// frame drove (a draggable sheet reaching its edge). Like a Flutter
    /// ticker started inside a frame callback, they run on this frame's
    /// clock, so the next frame already moves.
    fn start_handed_over_ballistics(&mut self, now: Instant) {
        let controllers: Vec<ScrollController> = self
            .scroll_attachments
            .values()
            .flatten()
            .filter(|attachment| attachment.controller().has_pending_ballistic())
            .map(|attachment| attachment.controller().clone())
            .collect();
        for controller in controllers {
            let Some(simulation) = controller.take_pending_settle() else {
                continue;
            };
            self.hold_scroll_flings(&controller);
            let from = controller.offset();
            let activity = controller.start_owned_activity(ActivityOrigin::Drag);
            self.input.scroll_flings.push(ScrollFlingDriver {
                _completion: None,
                geometry: None,
                sample_initial_origin: false,
                overscroll: simulation.may_overscroll(),
                ignores_child_pointers: true,
                simulation: simulation.into(),
                started: Some(now),
                simulated: from,
                expected_offset: from,
                expected_revision: controller.revision(),
                elapsed: 0.,
                controller,
                activity,
            });
        }
    }

    /// Whether an animation of the composited scene's slots still runs at
    /// `now` (see [`incular_painting::LayerTree::animate_transform`]). The
    /// renderer evaluates it, but every frame of it must still be presented,
    /// so the runtime keeps demanding frames while one runs.
    #[must_use]
    pub fn has_running_slot_animations(&self, now: incular_core::time::Instant) -> bool {
        self.compositor
            .slot_animations_end()
            .is_some_and(|end| end > now)
    }

    /// Whether a controller this tree drives has an
    /// [`animate_to`](ScrollController::animate_to) request waiting for a
    /// frame. The runtime keeps demanding frames while one does.
    #[must_use]
    pub fn has_pending_scroll_animations(&self) -> bool {
        self.scroll_attachments
            .values()
            .flatten()
            .any(|attachment| {
                let controller = attachment.controller();
                controller.has_pending_animation() || controller.has_pending_settle()
            })
    }

    /// Starts the `animate_to` requests of the controllers this tree drives,
    /// as Flutter's `ScrollPosition.animateTo` begins a
    /// `DrivenScrollActivity`: the request replaces any fling or earlier
    /// animation on the same controller and is pumped like a fling, so a
    /// pointer going down holds it and a jump interrupts it. The motion
    /// starts on the next frame, as an `AnimationController` ticker does.
    fn start_scroll_animations(&mut self, animations_disabled: bool) {
        let controllers: Vec<ScrollController> = self
            .scroll_attachments
            .values()
            .flatten()
            .filter(|attachment| {
                let controller = attachment.controller();
                controller.has_pending_animation() || controller.has_pending_settle()
            })
            .map(|attachment| attachment.controller().clone())
            .collect();
        for controller in controllers {
            if controller.has_pending_settle() {
                // An out-of-range jump or enabling PageView snapping on an
                // idle position can start Flutter's `goBallistic(0)` motion.
                let idle_snap = controller.has_pending_idle_snap();
                let Some(simulation) = controller.take_pending_settle() else {
                    continue;
                };
                if animations_disabled {
                    let target = if idle_snap {
                        simulation.final_x()
                    } else {
                        controller
                            .offset()
                            .clamp(controller.min_offset(), controller.max_offset())
                    };
                    controller.jump_to_position(target);
                    continue;
                }
                self.hold_scroll_flings(&controller);
                let from = controller.offset();
                let geometry = (simulation.may_overscroll() && controller.metrics().out_of_range())
                    .then(|| ScrollFlingGeometry::Rebound(Self::ballistic_geometry(&controller)));
                let activity = controller.start_owned_activity(ActivityOrigin::Animation);
                self.input.scroll_flings.push(ScrollFlingDriver {
                    _completion: None,
                    geometry,
                    sample_initial_origin: false,
                    simulation: simulation.into(),
                    overscroll: true,
                    // A programmatic jump begins this settle from idle.
                    ignores_child_pointers: false,
                    started: None,
                    simulated: from,
                    expected_offset: from,
                    expected_revision: controller.revision(),
                    elapsed: 0.,
                    controller,
                    activity,
                });
                continue;
            }
            let Some((request, completion)) = controller.take_tracked_drive() else {
                continue;
            };
            if animations_disabled {
                // Keep the existing Start, but land and close without a ticker.
                self.hold_scroll_flings(&controller);
                if let incular_scroll::ScrollDriveRequest::Simulation {
                    land: Some(land), ..
                } = request
                {
                    land();
                    continue;
                }
                let activity = controller.start_owned_driven_activity();
                if let incular_scroll::ScrollDriveRequest::Offset(request) = request {
                    controller.jump_to_position(request.target);
                }
                activity.finish();
                continue;
            }
            self.start_driven_scroll(controller, request, completion);
        }
    }

    fn start_driven_scroll(
        &mut self,
        controller: ScrollController,
        mut request: incular_scroll::ScrollDriveRequest,
        mut completion: Option<incular_scroll::ScrollAnimationSignal>,
    ) {
        let mut from = controller.offset();
        // A switch from a drag or another drive still scrolls. Transfer
        // the existing notification bracket before retiring its old driver.
        let activity = controller.start_owned_driven_activity();
        self.input
            .scroll_flings
            .retain(|driver| driver.controller != controller);
        // A Start listener can replace this request while its position
        // is beginning to scroll. Its replacement shares the current
        // frame's clock rather than restarting it on the next frame.
        if let Some((next, next_completion)) = controller.take_tracked_drive() {
            from = controller.offset();
            request = next;
            completion = next_completion;
        }
        let (simulation, sample_initial_origin) = match request {
            incular_scroll::ScrollDriveRequest::Offset(request) => (
                FlingSimulation::curved(
                    from,
                    request.target,
                    request.duration.as_secs_f32(),
                    request.curve,
                )
                .into(),
                false,
            ),
            incular_scroll::ScrollDriveRequest::Simulation {
                simulation,
                move_to,
                land,
            } => (
                ScrollTickerMotion::Custom {
                    simulation,
                    move_to,
                    steers: land.is_some(),
                },
                true,
            ),
        };
        self.input.scroll_flings.push(ScrollFlingDriver {
            _completion: completion,
            geometry: None,
            sample_initial_origin,
            simulation,
            overscroll: false,
            ignores_child_pointers: true,
            started: None,
            simulated: from,
            expected_offset: from,
            expected_revision: controller.revision(),
            elapsed: 0.,
            controller,
            activity,
        });
    }

    /// Fires the deadline-driven gesture callbacks of presses held without
    /// further events: `onTapDown` after `kPressTimeout` and the long-press
    /// start after `kLongPressTimeout`, and unpaired single taps once their
    /// double-tap window expires. Returns whether any recognizer still
    /// waits on a deadline, so the runtime keeps requesting frames until
    /// the press ends or the deadline fires.
    pub fn pump_gesture_timers(&mut self, now: Instant) -> bool {
        let raw_pending = self.pump_raw_gesture_timers(now);
        self.pump_mounted_pointer_timers(now) || raw_pending
    }

    pub(super) fn pump_mounted_pointer_timers(&mut self, now: Instant) -> bool {
        self.flush_single_tap_deadlines(now);
        let keys: Vec<GestureArenaKey> = self.input.active_gestures.keys().copied().collect();
        let mut pending = !self.input.deferred_single_taps.is_empty();
        for key in keys {
            self.refresh_pending_projected_secondary_taps(key);
            let dispositions = self.input.gesture_arena.entries(key);
            let mut accepts = Vec::new();
            if let Some(active) = self.input.active_gestures.get_mut(&key) {
                for candidate in &mut active.members {
                    if candidate.kind != RetainedGestureKind::Pointer {
                        continue;
                    }
                    let Some(recognizer) = candidate.recognizer.as_mut() else {
                        continue;
                    };
                    if let GestureDecision::Accept(action) = recognizer.poll(now)
                        && disposition_for(&dispositions, candidate.member)
                            == GestureDisposition::Pending
                    {
                        accepts.push((candidate.member, action));
                    }
                    pending |= recognizer.has_pending_deadline();
                }
            }
            for (member, action) in accepts {
                let entries = self.input.gesture_arena.accept(key, member);
                self.apply_arena_entries(key, entries);
                if disposition_for(&self.input.gesture_arena.entries(key), member)
                    == GestureDisposition::Accepted
                {
                    self.dispatch_gesture_action(key, member, action);
                }
            }
        }
        pending
    }

    fn reject_deferred_tap_at(&mut self, element: ElementId) {
        if let Some(index) = self
            .input
            .deferred_single_taps
            .iter()
            .position(|tap| tap.owner == element)
        {
            let tap = self.input.deferred_single_taps.remove(index);
            if let Some(details) = tap.details
                && let Some(callbacks) = self.mounted_tap_callbacks(tap.owner, tap.live_tap_buttons)
            {
                details.cancel(&callbacks, incular_gestures::TapCancelReason::Forced);
            }
        }
    }

    fn interrupt_mounted_double_tap(&mut self, element: ElementId) {
        let empty = incular_gestures::TapMemory::default();
        if self
            .input
            .tap_memories
            .get(&element)
            .is_some_and(|memory| memory.replace(empty) != empty)
        {
            self.release_deferred_taps(|tap| tap.double_tap_owner == element);
        }
    }

    fn flush_single_tap_deadlines(&mut self, now: Instant) {
        self.release_deferred_taps(|tap| now >= tap.deadline);
    }

    fn release_deferred_taps(&mut self, matches: impl Fn(&DeferredSingleTap) -> bool) {
        let mut index = 0;
        while let Some(tap) = self.input.deferred_single_taps.get(index) {
            if matches(tap) {
                self.deliver_deferred_tap(index);
            } else {
                index += 1;
            }
        }
    }

    fn deliver_deferred_tap(&mut self, index: usize) {
        let tap = self.input.deferred_single_taps.remove(index);
        if let Some(memory) = self.input.tap_memories.get(&tap.double_tap_owner) {
            memory.set(incular_gestures::TapMemory::default());
        }
        if let Some(callbacks) = self.mounted_tap_callbacks(tap.owner, tap.live_tap_buttons) {
            if let Some(details) = tap.details {
                details.dispatch(&callbacks);
            }
            if let Some(callback) = callbacks.on_tap {
                incular_gestures::invoke_retained_tap(|| callback());
            }
        }
    }

    fn mounted_tap_callbacks(
        &self,
        element: ElementId,
        buttons: Option<u32>,
    ) -> Option<GestureCallbacks> {
        let callbacks = self.gesture_callbacks(element)?;
        match buttons {
            Some(buttons) => callbacks.for_button_mask(buttons),
            None => Some(callbacks),
        }
    }

    fn projected_secondary_target(
        &self,
        element: ElementId,
    ) -> Option<&crate::gestures::SecondaryTapPaintTarget> {
        let parent = self.elements.get(element.0)?.parent?;
        self.elements.get(parent.0)?.widget.environment_value()
    }

    fn refresh_pending_projected_secondary_taps(&mut self, key: GestureArenaKey) {
        let Some(active) = self.input.active_gestures.get(&key) else {
            return;
        };
        if !active.projected_secondary_tap {
            return;
        }
        let updates: Vec<_> = active
            .members
            .iter()
            .enumerate()
            .filter_map(|(index, candidate)| {
                if !candidate.recognizer.as_ref()?.can_accept_tap_on_press() {
                    return None;
                }
                self.projected_secondary_target(candidate.element)?;
                let callbacks = self
                    .gesture_callbacks(candidate.element)?
                    .for_button_mask(incular_core::SECONDARY_POINTER_BUTTON)?;
                Some((index, callbacks))
            })
            .collect();
        if updates.is_empty() {
            return;
        }
        let active = self.input.active_gestures.get_mut(&key).unwrap();
        for (index, callbacks) in updates {
            if let Some(recognizer) = &mut active.members[index].recognizer {
                // Keep the arena and event coordinates from the original
                // press, but query the mounted highlight when it is delivered.
                recognizer.set_callbacks(callbacks);
            }
        }
    }

    pub(super) fn gesture_callbacks(&self, element: ElementId) -> Option<GestureCallbacks> {
        let node = self.elements.get(element.0)?;
        match node.widget.kind() {
            WidgetKind::Gesture { callbacks, .. } => {
                let mut callbacks = (**callbacks).clone();
                if callbacks.secondary.on_tap_down.is_some()
                    && let Some(target) = self.projected_secondary_target(element)
                {
                    // The selected bounds follow the paint transform even
                    // when Transform does not transform its pointer hits.
                    let transform = self.element_paint_matrix_to(element, None).ok();
                    let handler = target.0.clone();
                    callbacks.secondary.on_tap_down =
                        Some(Rc::new(move |details| handler(details, transform)));
                }
                Some(callbacks)
            }
            WidgetKind::Draggable { source, .. } => {
                // Flutter `_DraggableState.build`: no recognizer once
                // `maxSimultaneousDrags` drags are active.
                if !source.can_start() {
                    return None;
                }
                let update: Rc<dyn Fn(crate::gestures::DragUpdateDetails)> = Rc::new(|_| {});
                let mut callbacks = GestureCallbacks::default();
                // `Draggable.createRecognizer`: an affinity picks the
                // horizontal or vertical multi-drag recognizer.
                match source.affinity() {
                    None => callbacks.on_pan_update = Some(update),
                    Some(Axis::Horizontal) => callbacks.on_horizontal_drag_update = Some(update),
                    Some(Axis::Vertical) => callbacks.on_vertical_drag_update = Some(update),
                }
                Some(callbacks)
            }
            _ => None,
        }
    }
    pub(super) fn gesture_route_elements(
        &self,
        hit: ElementId,
        coincident_gestures: &[ElementId],
    ) -> Vec<ElementId> {
        let mut elements = self.gesture_ancestors(hit);
        if !coincident_gestures.is_empty() {
            // Preserve the target's child-before-parent chain while
            // inserting translucent paint siblings in the hit order.
            let mut ordered = Vec::with_capacity(elements.len() + coincident_gestures.len());
            let mut next_ancestor = 0;
            for &candidate in coincident_gestures {
                if self.scroll_hit_test_behavior(candidate).is_some() {
                    // Scroll surfaces use a separate recognizer chain, not
                    // the ordinary tap and application-gesture callbacks.
                    continue;
                }
                if let Some(relative) = elements[next_ancestor..]
                    .iter()
                    .position(|&id| id == candidate)
                {
                    let next = next_ancestor + relative + 1;
                    ordered.extend_from_slice(&elements[next_ancestor..next]);
                    next_ancestor = next;
                } else if !ordered.contains(&candidate) {
                    ordered.push(candidate);
                }
            }
            ordered.extend_from_slice(&elements[next_ancestor..]);
            elements = ordered;
        }
        elements
    }
    pub(super) fn gesture_ancestors(&self, mut id: ElementId) -> Vec<ElementId> {
        let mut ancestors = Vec::new();
        loop {
            if self.elements.get(id.0).is_none() {
                return ancestors;
            }
            if self.elements.get(id.0).is_some_and(|element| {
                matches!(
                    element.widget.kind(),
                    WidgetKind::Gesture { .. } | WidgetKind::Draggable { .. }
                )
            }) {
                ancestors.push(id);
            }
            let Some(parent) = self.parent(id) else {
                return ancestors;
            };
            id = parent;
        }
    }
    /// Flutter `MediaQuery.maybeGestureSettingsOf(context)`, which
    /// `GestureDetector` and `Scrollable` hand to their recognizers: the
    /// gesture settings of the nearest `MediaQuery` above `id`, or the
    /// window's when no subtree overrides them.
    pub(crate) fn gesture_settings_at(
        &self,
        id: ElementId,
    ) -> incular_config::DeviceGestureSettings {
        let mut current = Some(id);
        while let Some(element) = current.and_then(|id| self.elements.get(id.0)) {
            if let Some(environment) = element
                .environment_override
                .as_deref()
                .and_then(|scope| scope.value.downcast_ref::<RuntimeEnvironment>())
            {
                return environment.gesture_settings;
            }
            current = element.parent;
        }
        self.environment.gesture_settings
    }
    /// Flutter `resolve(GestureDisposition.accepted)` for a scale
    /// recognizer whose contacts moved past slop: it claims the arena of
    /// every pointer it tracks in the window. Once one claim holds, the
    /// recognizer starts (`acceptGesture`) and returns the update for the
    /// winning event.
    pub(super) fn accept_scale(
        &mut self,
        window: u64,
        element: ElementId,
        observed: Option<incular_gestures::ScaleUpdateDetails>,
    ) -> Option<incular_gestures::ScaleUpdateDetails> {
        if !self.elements.contains(element.0) {
            return None;
        }
        let members: Vec<_> = self
            .input
            .active_gestures
            .iter()
            .filter(|(key, _)| key.window == window)
            .flat_map(|(key, active)| {
                active
                    .members
                    .iter()
                    .filter(|candidate| {
                        candidate.element == element && candidate.kind == RetainedGestureKind::Scale
                    })
                    .map(|candidate| (*key, candidate.member))
            })
            .collect();
        let mut accepted = self.accept_scale_on_pan_zoom(window, element);
        for (key, member) in members {
            let entries = self.input.gesture_arena.accept(key, member);
            accepted |= entries.iter().any(|entry| {
                entry.member == member && entry.disposition == GestureDisposition::Accepted
            });
            self.apply_arena_entries(key, entries);
        }
        if !accepted {
            return None;
        }
        // A newly accepted scale derives its update while entering
        // Started. An already accepted scale had its update computed while
        // observing this event; deliver it after resolving the new contacts.
        self.input
            .scale_gestures
            .get_mut(&element)?
            .accept()
            .or(observed)
    }
    /// Flutter closes the arena after the hit test, and a sole member wins by
    /// default. An unopposed tap reports its down immediately, and drags
    /// and pinches can start without waiting for slop. A combined pointer
    /// member with several local recognizers is not an unopposed tap.
    fn accept_sole_press(&mut self, key: GestureArenaKey) {
        let Some(active) = self.input.active_gestures.get(&key) else {
            return;
        };
        let [only] = active.members.as_slice() else {
            return;
        };
        if self.raw_gesture_contests_pointer(key) {
            return;
        }
        let (member, element, kind) = (only.member, only.element, only.kind);
        let accept_tap = only
            .recognizer
            .as_ref()
            .is_some_and(|recognizer| recognizer.can_accept_tap_on_press())
            && !self.input.raw_gesture_streams.contains_key(&key);
        let ready = match kind {
            RetainedGestureKind::Pointer => only
                .recognizer
                .as_ref()
                .is_some_and(|recognizer| accept_tap || recognizer.can_accept_on_press()),
            RetainedGestureKind::Scale | RetainedGestureKind::SharedDrag(_) => true,
            // The sole member wins at the arena close; a force press that
            // already claimed the arena on the press needs no second accept.
            RetainedGestureKind::ForcePress => {
                disposition_for(&self.input.gesture_arena.entries(key), member)
                    == GestureDisposition::Pending
            }
        };
        if !ready {
            return;
        }
        let entries = self.input.gesture_arena.accept(key, member);
        self.apply_arena_entries(key, entries);
        match kind {
            RetainedGestureKind::Pointer => {
                let action = self
                    .input
                    .active_gestures
                    .get_mut(&key)
                    .and_then(|active| {
                        active
                            .members
                            .iter_mut()
                            .find(|candidate| candidate.member == member)
                    })
                    .and_then(|candidate| candidate.recognizer.as_mut())
                    .and_then(|recognizer| {
                        if accept_tap {
                            if let incular_gestures::GestureArenaSource::Pointer {
                                pointer, ..
                            } = key.source
                            {
                                recognizer.accept_tap_on_arena_close(pointer);
                            }
                            None
                        } else {
                            recognizer.accept_on_press()
                        }
                    });
                if let Some(action) = action {
                    self.dispatch_gesture_action(key, member, action);
                }
            }
            RetainedGestureKind::SharedDrag(_) => {} // accepted by apply_arena_entries
            RetainedGestureKind::Scale => {
                // Flutter `ScaleGestureRecognizer.acceptGesture` reports
                // only `onStart` when the arena resolves at the press; the
                // first update comes with the first movement.
                let _ = self.accept_scale(key.window, element, None);
            }
            RetainedGestureKind::ForcePress => {
                let pointer = self
                    .input
                    .active_gestures
                    .get(&key)
                    .and_then(|active| {
                        active
                            .members
                            .iter()
                            .find(|candidate| candidate.member == member)
                    })
                    .and_then(|candidate| candidate.force_press.as_ref())
                    .map(|force_press| force_press.pointer);
                if let Some(pointer) = pointer {
                    self.dispatch_gesture_action(
                        key,
                        member,
                        GestureAction::ArenaAccepted { pointer },
                    );
                }
            }
        }
    }
    fn accept_continuing_scroll_contact(
        &mut self,
        key: GestureArenaKey,
        member: GestureArenaMember,
    ) {
        let entries = self.input.gesture_arena.accept(key, member);
        self.apply_arena_entries(key, entries);
        if disposition_for(&self.input.gesture_arena.entries(key), member)
            != GestureDisposition::Accepted
        {
            return;
        }
        let start = self
            .input
            .active_gestures
            .get_mut(&key)
            .and_then(|active| {
                active
                    .members
                    .iter_mut()
                    .find(|candidate| candidate.member == member)
            })
            .and_then(|candidate| candidate.recognizer.as_mut())
            .and_then(PointerGestureRecognizer::accept_on_press);
        if let Some(action) = start {
            self.dispatch_gesture_action(key, member, action);
        }
    }

    fn accept_remaining_arena_drag(&mut self, key: GestureArenaKey, event: &PointerEvent) {
        let entries = self.input.gesture_arena.entries(key);
        if entries
            .iter()
            .any(|entry| entry.disposition == GestureDisposition::Accepted)
        {
            return;
        }
        let mut pending = entries
            .iter()
            .filter(|entry| entry.disposition == GestureDisposition::Pending);
        let Some(member) = pending.next().map(|entry| entry.member) else {
            return;
        };
        if pending.next().is_some() {
            return;
        }
        let Some(active) = self
            .input
            .active_gestures
            .get_mut(&key)
            .filter(|active| !active.yields_taps)
        else {
            return;
        };
        let Some(candidate) = active
            .members
            .iter_mut()
            .find(|candidate| candidate.member == member)
        else {
            return;
        };
        let action = match candidate.kind {
            RetainedGestureKind::SharedDrag(_) => None,
            RetainedGestureKind::Pointer => {
                let Some(recognizer) = candidate
                    .recognizer
                    .as_mut()
                    .filter(|recognizer| recognizer.can_accept_on_press())
                else {
                    return;
                };
                recognizer.accept_drag_after_competitors_leave(event)
            }
            _ => return,
        };
        let entries = self.input.gesture_arena.accept(key, member);
        self.apply_arena_entries(key, entries);
        if let Some(action) = action {
            self.dispatch_gesture_action(key, member, action);
        }
    }

    pub(super) fn apply_arena_entries(
        &mut self,
        key: GestureArenaKey,
        entries: Vec<GestureArenaEntry>,
    ) {
        self.apply_raw_arena_entries(key, &entries);
        let mut callbacks = Vec::new();
        // A rejected or cancelled scroll member ends that stream's
        // bracket with `End` — the gesture is over for scrolling even
        // when the stream continues for others. Matched by member so
        // unrelated losses never touch it. The entry itself stays: a
        // finished token reads as pending (claimed rule below), and only
        // stream teardown forgets the stream entirely.
        let scroll_lost = self.input.scroll_brackets.get(&key).is_some_and(|bracket| {
            entries.iter().any(|entry| {
                entry.member == bracket.member
                    && matches!(
                        entry.disposition,
                        GestureDisposition::Rejected | GestureDisposition::Cancelled
                    )
            })
        });
        if scroll_lost
            && let Some(bracket) = self.input.scroll_brackets.get_mut(&key)
            && let Some(activity) = bracket.activity.take()
        {
            activity.finish();
        }
        if let Some(active) = self.input.active_gestures.get_mut(&key) {
            for entry in entries {
                let Some(candidate) = active
                    .members
                    .iter_mut()
                    .find(|candidate| candidate.member == entry.member)
                else {
                    continue;
                };
                if let RetainedGestureKind::SharedDrag(axis) = candidate.kind
                    && let Some(pan) =
                        self.input
                            .shared_drags
                            .get_mut(&(key.window, candidate.element, axis))
                {
                    match entry.disposition {
                        GestureDisposition::Accepted => pan.accept_stream(key),
                        GestureDisposition::Rejected | GestureDisposition::Cancelled => {
                            pan.reject_stream(key)
                        }
                        GestureDisposition::Pending => {}
                    }
                }
                if !matches!(
                    entry.disposition,
                    GestureDisposition::Rejected | GestureDisposition::Cancelled
                ) {
                    continue;
                }
                // Flutter `rejectGesture`: a tap that reported `onTapDown`
                // reports `onTapCancel`.
                if let Some(recognizer) = candidate.recognizer.as_mut() {
                    recognizer.reject();
                }
                if candidate.kind == RetainedGestureKind::Scale
                    && let incular_gestures::GestureArenaSource::Pointer { device, pointer } =
                        key.source
                    && let Some(scale) = self.input.scale_gestures.get_mut(&candidate.element)
                {
                    // Flutter rejectGesture removes the contact at arena loss,
                    // before movement of any other contact can sample it.
                    scale.reject_device_pointer(device, pointer);
                }
                if let Some(force_press) = candidate.force_press.as_mut() {
                    incular_gestures::GestureRecognizer::cancel(&mut force_press.recognizer);
                }
                if active.cancelled_elements.insert(candidate.element)
                    && let Some(callback) = &candidate.on_cancel
                {
                    callbacks.push(callback.clone());
                }
            }
        }
        for callback in callbacks {
            callback();
        }
    }
    pub(super) fn dispatch_gesture_action(
        &mut self,
        key: GestureArenaKey,
        member: GestureArenaMember,
        action: GestureAction,
    ) {
        let drag_axis = match action {
            GestureAction::HorizontalDragStart(_) => Some(Axis::Horizontal),
            GestureAction::VerticalDragStart(_) => Some(Axis::Vertical),
            _ => None,
        };
        if let Some(axis) = drag_axis
            && !self.adopt_cross_scroll(key, member, axis)
        {
            self.cancel_gesture_stream(key, true);
            return;
        }
        // A captured recognizer must not drive a replaced viewport's controller,
        // even if that controller has since acquired another live attachment.
        let expired = match self.input.scroll_brackets.get(&key) {
            Some(bracket) if bracket.member == member => {
                !self.captured_scroll_bracket_is_live(key, member, bracket)
            }
            _ => false,
        };
        if expired {
            self.cancel_gesture_stream(key, true);
            return;
        }
        if self.input.scroll_brackets.get(&key).is_some_and(|bracket| {
            bracket.member == member
                && (bracket
                    .activity
                    .as_ref()
                    .is_some_and(OwnedActivity::was_contact_interrupted)
                    || bracket.parallel_grid.as_ref().is_some_and(|parallel| {
                        bracket.outer.iter().any(|link| {
                            link.attachment == parallel.attachment
                                && link
                                    .activity
                                    .as_ref()
                                    .is_some_and(OwnedActivity::was_contact_interrupted)
                        })
                    }))
        }) {
            // The contact is still down, but a jump or external driver
            // disposed its drag. Do not arm an activity from its moves.
            self.cancel_gesture_stream(key, false);
            return;
        }
        self.update_drag_from_action(key, member, action);
        // Every accepted motion action re-checks the scroll bracket
        // before driving: the drag start opens it (Flutter begins the
        // drag activity in `onStart`), and later moves re-bracket when
        // stale (or skip when live). End actions never open one.
        // Already-won members bypass the accepts loop above, so this
        // dispatch hook — not that loop — is the single liveness point.
        if matches!(
            action,
            GestureAction::PanStart(_)
                | GestureAction::HorizontalDragStart(_)
                | GestureAction::VerticalDragStart(_)
                | GestureAction::Pan(_)
                | GestureAction::HorizontalDrag(_)
                | GestureAction::VerticalDrag(_)
        ) {
            let details = match action {
                GestureAction::PanStart(details)
                | GestureAction::HorizontalDragStart(details)
                | GestureAction::VerticalDragStart(details) => Some(ScrollDragDetails::Start {
                    source_time: details.source_time,
                    global_position: details.global_position,
                    local_position: details.local_position,
                    kind: details.kind,
                }),
                _ => None,
            };
            self.open_scroll_bracket(key, member, details);
        }
        let Some(action) = self.resolve_scroll_contact_motion(key, member, action) else {
            return;
        };
        // A descendant's double recognizer can hold an ancestor's ordinary
        // tap. Find the hold on the same pointer route before dispatching.
        let double_hold = if matches!(action, GestureAction::Tap) {
            self.input.active_gestures.get(&key).and_then(|active| {
                active.members.iter().find_map(|candidate| {
                    let deadline = candidate.recognizer.as_ref()?.first_tap_hold_deadline()?;
                    Some((candidate.element, deadline))
                })
            })
        } else {
            None
        };
        let mut start_update = None;
        let mut live_tap = None;
        if let Some(candidate) = self.input.active_gestures.get_mut(&key).and_then(|active| {
            active
                .members
                .iter_mut()
                .find(|candidate| candidate.member == member)
        }) && let Some(recognizer) = candidate.recognizer.as_mut()
        {
            let owner = candidate.element;
            if let Some((double_tap_owner, deadline)) = double_hold {
                self.input
                    .deferred_single_taps
                    .retain(|tap| tap.owner != owner);
                self.input.deferred_single_taps.push(DeferredSingleTap {
                    owner,
                    details: recognizer.take_pending_tap_release(),
                    live_tap_buttons: candidate.live_tap_buttons,
                    double_tap_owner,
                    deadline,
                });
            } else {
                if matches!(action, GestureAction::DoubleTap) {
                    self.input
                        .deferred_single_taps
                        .retain(|tap| tap.double_tap_owner != owner);
                }
                if matches!(action, GestureAction::Tap)
                    && let Some(buttons) = candidate.live_tap_buttons
                {
                    // Retain the press and its arena decision, not the
                    // callback of a mounted any-button recognizer after a rebuild.
                    recognizer.dispatch_pending_tap_details();
                    live_tap = Some((owner, buttons));
                } else {
                    recognizer.dispatch(action);
                }
            }
            start_update = recognizer.take_start_update();
        }
        if let Some((owner, buttons)) = live_tap
            && let Some(callback) = self
                .mounted_tap_callbacks(owner, Some(buttons))
                .and_then(|callbacks| callbacks.on_tap)
        {
            incular_gestures::invoke_retained_tap(|| callback());
        }
        if let GestureAction::ArenaAccepted { .. } = action
            && let Some(force_press) = self.input.active_gestures.get_mut(&key).and_then(|active| {
                active
                    .members
                    .iter_mut()
                    .find(|candidate| candidate.member == member)
                    .and_then(|candidate| candidate.force_press.as_mut())
            })
        {
            // Flutter `ForcePressGestureRecognizer.acceptGesture`.
            incular_gestures::GestureRecognizer::dispatch(&mut force_press.recognizer, action);
        }
        // `DragStartBehavior.down` reports the slop-crossing movement as an
        // update right after the start.
        if let Some(update) = start_update {
            self.dispatch_gesture_action(key, member, update);
            return;
        }
        // Accepted motion on the scroll member drove the innermost
        // viewport inside that dispatch; its leftover now routes
        // outward through the press-time chain.
        if matches!(
            action,
            GestureAction::Pan(_)
                | GestureAction::HorizontalDrag(_)
                | GestureAction::VerticalDrag(_)
        ) && self
            .input
            .scroll_brackets
            .get(&key)
            .is_some_and(|bracket| bracket.member == member)
        {
            self.route_nested_remainder(key);
        }
    }

    /// Routes the innermost drive's leftover physical motion outward along
    /// the compatible, press-time ancestor chain. Each live lease is checked
    /// again before it can drive; stale links are dropped and their own
    /// activity finishes only when its token is still current. Activities are
    /// opened lazily, and descriptors are snapshotted so notifications may
    /// reenter the tree safely.
    fn route_nested_remainder(&mut self, key: GestureArenaKey) {
        struct Job {
            element: ElementId,
            controller: ScrollController,
            attachment: u64,
            reverse: bool,
            physics: ScrollPhysics,
        }
        let (mut remaining, axis, jobs) = {
            let Some(bracket) = self.input.scroll_brackets.get(&key) else {
                return;
            };
            let remaining = bracket.drag_driver.remainder.take();
            if remaining == 0. || !remaining.is_finite() || bracket.outer.is_empty() {
                return;
            }
            let jobs = bracket
                .outer
                .iter()
                .filter(|link| {
                    link.axis == bracket.axis
                        && (bracket.controller.participates_in_nested_scope()
                            || link.controller.nested_outer_coordinator().is_none())
                })
                .map(|link| Job {
                    element: link.element,
                    controller: link.controller.clone(),
                    attachment: link.attachment,
                    reverse: link.reverse,
                    physics: link.physics,
                })
                .collect::<Vec<_>>();
            (remaining, bracket.axis, jobs)
        };
        if jobs.is_empty() {
            return;
        }
        for job in jobs {
            if remaining == 0. {
                break;
            }
            // A descriptor alone cannot authorize a drive after a failed claim.
            if !self.viewport_scroll_attachment_is_live(
                job.element,
                &job.controller,
                job.attachment,
            ) {
                self.drop_nested_link(key, job.attachment);
                continue;
            }
            let reverse = match job.controller.viewport_axis_context() {
                Some((live_axis, reverse)) if live_axis == axis => reverse,
                Some(_) => {
                    self.drop_nested_link(key, job.attachment);
                    continue;
                }
                None => job.reverse,
            };
            // Ownership, mirroring open_scroll_bracket: drive under a
            // foreign tenure, open only onto an idle controller.
            {
                let Some(bracket) = self.input.scroll_brackets.get_mut(&key) else {
                    return;
                };
                let Some(link) = bracket
                    .outer
                    .iter_mut()
                    .find(|link| link.attachment == job.attachment)
                else {
                    // Reentrant teardown dropped the link mid-route.
                    continue;
                };
                let live_own = link
                    .activity
                    .as_ref()
                    .is_some_and(|activity| activity.is_current());
                if !live_own {
                    link.activity = None;
                    if link.controller.current_activity_id().is_none() {
                        link.activity =
                            Some(link.controller.start_owned_activity(ActivityOrigin::Drag));
                    }
                }
            }
            // A direction-only rebuild keeps the route and its activity.
            // Convert both ways with its current effective scroll direction.
            let sign = if reverse { 1. } else { -1. };
            let result = job.controller.apply_physics(job.physics, sign * remaining);
            remaining -= sign * result.consumed;
        }
    }

    /// Drops one press-time nested link. The distinction is the token,
    /// not the link: a still-current token owns its tenure, so
    /// finishing it emits `End` — even on a detached controller, which
    /// is correct because the stream opened that tenure. A stale token
    /// (a takeover closed the bracket elsewhere) finishes silently;
    /// the drop then only forgets the descriptor.
    fn drop_nested_link(&mut self, key: GestureArenaKey, attachment: u64) {
        let activity = self
            .input
            .scroll_brackets
            .get_mut(&key)
            .and_then(|bracket| {
                bracket
                    .outer
                    .iter()
                    .position(|link| link.attachment == attachment)
                    .map(|index| bracket.outer.remove(index).activity)
            })
            .flatten();
        if let Some(activity) = activity {
            activity.finish();
        }
    }
    pub(super) fn update_drag_from_action(
        &mut self,
        key: GestureArenaKey,
        member: GestureArenaMember,
        action: GestureAction,
    ) {
        // A draggable begins where the pointer went down and follows the
        // pointer's own position (Flutter `ImmediateMultiDragGestureRecognizer`
        // replays the movement that accepted the drag as its first update).
        if let GestureAction::PanEnd(details)
        | GestureAction::HorizontalDragEnd(details)
        | GestureAction::VerticalDragEnd(details) = action
        {
            if let Some(active) = self.input.active_drags.get_mut(&key)
                && active.member == member
            {
                active.velocity = details.velocity;
            }
            return;
        }
        let (GestureAction::PanStart(details)
        | GestureAction::HorizontalDragStart(details)
        | GestureAction::VerticalDragStart(details)) = action
        else {
            let (GestureAction::Pan(details)
            | GestureAction::HorizontalDrag(details)
            | GestureAction::VerticalDrag(details)) = action
            else {
                return;
            };
            return self.drive_drag_to(key, member, details.global_position);
        };
        self.drive_drag_to(key, member, details.global_position);
    }
    fn drive_drag_to(
        &mut self,
        key: GestureArenaKey,
        member: GestureArenaMember,
        position: Offset,
    ) {
        if self
            .input
            .active_gestures
            .get(&key)
            .is_some_and(|gesture| gesture.drag_refused)
        {
            return;
        }
        if let Some(active) = self.input.active_drags.get_mut(&key) {
            if active.member == member
                && let Some(position) = active.source.update(active.session, position)
            {
                self.update_drag_target(key, position);
            }
            return;
        }
        let Some((source, start, element)) =
            self.input.active_gestures.get(&key).and_then(|active| {
                active
                    .members
                    .iter()
                    .find(|candidate| candidate.member == member)
                    .and_then(|candidate| {
                        self.drag_source(candidate.element)
                            .map(|source| (source, active.start, candidate.element))
                    })
            })
        else {
            return;
        };
        // Down-time eligibility only decides whether the recognizer can
        // compete. Another pending contact may win first and fill the limit.
        if !source.can_start() {
            if let Some(gesture) = self.input.active_gestures.get_mut(&key) {
                gesture.drag_refused = true;
            }
            return;
        }
        let Some(context) = BuildContext::for_element(self, element) else {
            return;
        };
        let local = self
            .element_global_to_local(element, start, None)
            .unwrap_or(Offset::ZERO);
        let anchor = source.anchor(&context, start, local);
        let feedback_host = self.drag_feedback_host_for(element, source.root_overlay());
        let session = DragSessionId::next();
        source.start(
            session,
            start,
            anchor,
            feedback_host.as_ref().map(|(_, host)| host.clone()),
        );
        self.input.active_drags.insert(
            key,
            ActiveDrag {
                session,
                source: source.clone(),
                member,
                source_element: Some(element),
                feedback_host: feedback_host.map(|(element, _)| element),
                target: None,
                entered: Vec::new(),
                feedback_origin: start,
                velocity: crate::gestures::Velocity::ZERO,
            },
        );
        if source.haptic_feedback_on_start() {
            self.emit_haptic_feedback(incular_platform::HapticFeedbackType::SelectionClick);
        }
        if let Some(position) = source.update(session, position) {
            self.update_drag_target(key, position);
        }
    }

    fn drag_feedback_host_for(
        &self,
        source: ElementId,
        root: bool,
    ) -> Option<(ElementId, crate::DragFeedbackHost)> {
        let mut found = None;
        let mut parent = self.parent(source);
        while let Some(id) = parent {
            let ancestor = self.elements.get(id.0)?;
            if ancestor
                .widget
                .environment_value::<crate::ViewData>()
                .is_some()
                || ancestor
                    .widget
                    .environment_value::<crate::environment::LookupBoundaryScope>()
                    .is_some()
            {
                break;
            }
            if let Some(host) = ancestor.widget.drag_feedback_host() {
                found = Some((id, host.clone()));
                if !root {
                    break;
                }
            }
            parent = ancestor.parent;
        }
        found
    }

    #[doc(hidden)]
    pub fn emit_haptic_feedback(&self, effect: incular_platform::HapticFeedbackType) {
        self.haptic_feedback.emit(effect);
    }

    #[doc(hidden)]
    pub fn set_haptic_feedback_handler(
        &mut self,
        handler: Option<Rc<dyn Fn(incular_platform::HapticFeedbackType)>>,
    ) {
        *self.haptic_feedback.0.borrow_mut() = handler;
    }
    pub(super) fn drag_source(&self, element: ElementId) -> Option<Rc<dyn RetainedDragSource>> {
        match self.elements.get(element.0)?.widget.kind() {
            WidgetKind::Draggable { source, .. } => Some(source.clone()),
            _ => None,
        }
    }
    pub(super) fn drag_target(&self, element: ElementId) -> Option<Rc<dyn RetainedDragTarget>> {
        match self.elements.get(element.0)?.widget.kind() {
            WidgetKind::DragTarget { target, .. } => Some(target.clone()),
            _ => None,
        }
    }
    pub(super) fn detach_drag_target(&mut self, element: ElementId) {
        for drag in self.input.active_drags.values_mut() {
            if drag
                .target
                .as_ref()
                .is_some_and(|(target, _)| *target == element)
            {
                drag.target = None;
            }
            // A detached DragTarget no longer receives onLeave or updates.
            // The source keeps the drag and can enter a new live target.
            drag.entered.retain(|(target, _)| *target != element);
        }
    }
    /// Flutter `_DragAvatar.updateDrag`. Entered targets are the innermost
    /// targets on the path up to the first one that accepts the payload. A
    /// rejected target stays entered: it still receives `update` and `leave`
    /// (Flutter `didMove` and `didLeave`), and the drop passes to the accepting
    /// target only.
    pub(super) fn update_drag_target(
        &mut self,
        key: GestureArenaKey,
        position: crate::drag_drop::DragPosition,
    ) {
        let Some(source_context) = self
            .input
            .active_drags
            .get(&key)
            .map(|drag| drag.source.context_id())
        else {
            return;
        };
        let path: Vec<_> = self
            .pointer_hit_test(position.hit_point)
            .raw()
            .iter()
            .copied()
            .filter_map(|element| {
                self.drag_target(element)
                    .filter(|target| target.context_id() == source_context)
                    .map(|target| (element, target))
            })
            .collect();
        let Some(active) = self.input.active_drags.get_mut(&key) else {
            return;
        };
        active.feedback_origin = position.feedback_origin;
        // A matching prefix is sufficient only when a target accepted.
        // With all rejections, a newly appended lower target must be offered.
        let lists_match = !active.entered.is_empty()
            && path.len() >= active.entered.len()
            && (active.target.is_some() || path.len() == active.entered.len())
            && active
                .entered
                .iter()
                .zip(&path)
                .all(|((entered, _), (current, _))| entered == current);
        if lists_match {
            for (_, target) in &active.entered {
                target.update(active.session, position.feedback_origin);
            }
            self.report_drag_positions(key, position.hit_point);
            return;
        }
        active.target = None;
        for (_, target) in active.entered.drain(..) {
            target.leave(active.session);
        }
        for (element, target) in path {
            let accepts = target.enter(active.session, position.feedback_origin);
            if accepts {
                active.target = Some((element, target.clone()));
            }
            active.entered.push((element, target));
            if accepts {
                break;
            }
        }
        for (_, target) in &active.entered {
            target.update(active.session, position.feedback_origin);
        }
        self.report_drag_positions(key, position.hit_point);
    }

    /// Tells the entered targets that ask for it where the pointer is in
    /// their own coordinates.
    fn report_drag_positions(&self, key: GestureArenaKey, point: Offset) {
        let Some(active) = self.input.active_drags.get(&key) else {
            return;
        };
        for (element, target) in &active.entered {
            if !target.wants_position() {
                continue;
            }
            let (Ok(local), Some(size)) = (
                self.element_global_to_local(*element, point, None),
                self.element_layout_size(*element),
            ) else {
                continue;
            };
            target.moved(active.session, local, size);
        }
    }

    fn finish_drag(&mut self, key: GestureArenaKey, cancelled: bool) {
        let Some(active) = self.input.active_drags.remove(&key) else {
            return;
        };
        // End and cancel never synthesize a move. Use the last feedback
        // position and accepted target, then let the other targets leave.
        let accepted = active.target.is_some() && !cancelled;
        let mut entered = active.entered;
        if let Some((accepting, target)) = active.target.filter(|_| !cancelled) {
            target.drop_payload(active.session, active.feedback_origin);
            entered.retain(|(element, _)| *element != accepting);
        }
        for (_, target) in entered {
            target.leave(active.session);
        }
        if cancelled {
            active.source.cancel(active.session);
        } else {
            active
                .source
                .finish(active.session, accepted, active.velocity);
        }
    }
    pub(super) fn detach_gesture_member(&mut self, element: ElementId) {
        let mut cancel = Vec::new();
        let mut retarget = Vec::new();
        let mut detach_sources = Vec::new();
        for (&key, active) in &self.input.active_gestures {
            let drag = self.input.active_drags.get(&key);
            if drag.is_some_and(|drag| drag.feedback_host == Some(element)) {
                cancel.push(key);
                continue;
            }
            if let Some(drag) = drag
                && drag.source_element == Some(element)
                && let Some(host) = drag
                    .feedback_host
                    .filter(|host| self.elements.contains(host.0))
            {
                detach_sources.push((key, host));
                continue;
            }
            let was_member = active
                .members
                .iter()
                .any(|candidate| candidate.element == element);
            if !was_member && active.element != element {
                continue;
            }
            let bracket = self.input.scroll_brackets.get(&key);
            if !was_member && drag.is_none() && bracket.is_none() {
                continue;
            }
            let accepted = |member| {
                self.input.gesture_arena.disposition(key, member)
                    == Some(GestureDisposition::Accepted)
            };
            let owner = drag
                .filter(|drag| {
                    active.members.iter().any(|candidate| {
                        candidate.member == drag.member && accepted(candidate.member)
                    })
                })
                .and_then(|drag| drag.source_element.or(drag.feedback_host))
                .or_else(|| {
                    let bracket = bracket?;
                    let member = bracket.member;
                    if !accepted(member)
                        || !self.captured_scroll_bracket_is_live(key, member, bracket)
                    {
                        return None;
                    }
                    active
                        .members
                        .iter()
                        .find(|candidate| candidate.member == member)
                        .map(|candidate| candidate.element)
                });
            let retiring_members_already_lost = active
                .members
                .iter()
                .filter(|candidate| candidate.element == element)
                .all(|candidate| {
                    matches!(
                        self.input.gesture_arena.disposition(key, candidate.member),
                        Some(GestureDisposition::Rejected | GestureDisposition::Cancelled)
                    )
                });
            if let Some(owner) = owner
                && owner != element
                && self.elements.contains(owner.0)
                && retiring_members_already_lost
            {
                retarget.push((key, owner));
            } else {
                cancel.push(key);
            }
        }
        for (key, host) in detach_sources {
            let drag = self
                .input
                .active_drags
                .get_mut(&key)
                .expect("live captured drag");
            drag.source.source_detached(drag.session);
            drag.source_element = None;
            let member = drag.member;
            let active = self
                .input
                .active_gestures
                .get_mut(&key)
                .expect("live captured contact");
            // Capture belongs to the ongoing contact and overlay, not to the
            // retired widget. The already-won recognizer keeps its samples.
            active
                .members
                .retain(|candidate| candidate.member == member || candidate.element != element);
            let winner = active
                .members
                .iter_mut()
                .find(|candidate| candidate.member == member)
                .expect("captured drag has a winning recognizer");
            winner.element = host;
            active.quiet_taps.retain(|candidate| *candidate != element);
            active.cancelled_elements.remove(&element);
            active.element = host;
            self.input.pointer_captures.insert(key, host);
        }
        for (key, owner) in retarget {
            // A lazy viewport can recycle the original touched row after
            // accepting the drag. Like a Draggable whose losing child is
            // replaced, the surviving recognizer owns the pointer route.
            let active = self
                .input
                .active_gestures
                .get_mut(&key)
                .expect("retargeted live stream");
            active
                .members
                .retain(|candidate| candidate.element != element);
            active.quiet_taps.retain(|candidate| *candidate != element);
            active.cancelled_elements.remove(&element);
            if active.element == element {
                active.element = owner;
            }
            if let Some(capture) = self.input.pointer_captures.get_mut(&key)
                && *capture == element
            {
                *capture = owner;
            }
        }
        for key in cancel {
            self.cancel_gesture_stream(key, true);
        }
    }

    pub(super) fn forget_paragraph_gestures(&mut self, paragraph: ElementId) {
        self.input.paragraph_tap_memories.remove(&paragraph);
        let streams: Vec<_> = self
            .input
            .active_gestures
            .iter()
            .filter_map(|(&key, active)| {
                (active.paragraph_gesture == Some(paragraph)).then_some(key)
            })
            .collect();
        for key in streams {
            self.cancel_gesture_stream(key, true);
        }
    }

    pub(super) fn cancel_gesture_stream(&mut self, key: GestureArenaKey, notify: bool) {
        self.release_mounted_tap_contact(key);
        // A dying stream closes its scroll bracket with `End` when open;
        // never-accepted streams hold no token and stay silent.
        self.finish_scroll_bracket(key);
        self.finish_drag(key, true);
        let entries = self.input.gesture_arena.cancel(key);
        if notify {
            self.apply_arena_entries(key, entries);
        }
        self.input.active_gestures.remove(&key);
        self.input.pointer_captures.remove(&key);
        self.prune_shared_drags();
        self.remove_scale_recognizers_when_idle();
    }

    /// A recognized selectable-padding long press wins its own contact
    /// against an ordinary scroll drag, without synthesizing a raw event.
    #[doc(hidden)]
    pub fn accept_selectable_padding_long_press(&mut self, window: u64, device: u64, pointer: u64) {
        self.cancel_gesture_stream(
            GestureArenaKey::pointer_device(window, device, pointer),
            true,
        );
    }

    /// Cancels all gesture and pointer state for window teardown. Notifies
    /// recognizers so no `on_cancel` owner strands across close/dispose.
    pub fn cancel_all_gesture_streams(&mut self) {
        self.input.deferred_single_taps.clear();
        self.input.tap_memories.clear();
        self.input.paragraph_tap_memories.clear();
        self.input.mounted_tap_contacts.clear();
        let ordinary: Vec<GestureArenaKey> = self.input.active_gestures.keys().copied().collect();
        for key in ordinary {
            self.cancel_gesture_stream(key, true);
        }
        let raw: Vec<GestureArenaKey> = self.input.raw_gesture_streams.keys().copied().collect();
        for key in raw {
            self.cancel_raw_gesture_stream(key, true);
        }
        let trackpad: Vec<GestureArenaKey> = self
            .input
            .active_trackpad_gestures
            .keys()
            .copied()
            .collect();
        for key in trackpad {
            let _ = self.input.gesture_arena.cancel(key);
            self.input.active_trackpad_gestures.remove(&key);
        }
        let pan_zoom: Vec<_> = self.input.active_pan_zoom.keys().copied().collect();
        for key in pan_zoom {
            self.cancel_pointer_pan_zoom(key);
        }
        self.input.raw_pointer_routes.clear();
        self.input.raw_pointer_positions.clear();
        self.input.consumed_tap_pointers.clear();
        self.input.mouse_hover.clear();
        self.input.pointer_captures.clear();
        self.input.active_drags.clear();
        self.input.scroll_brackets.clear();
        self.input.scroll_flings.clear();
        self.input.scrollbar_drag = None;
        self.clear_explicit_scrollbar_input();
        self.input.active_external_drop = None;
        self.remove_scale_recognizers_when_idle();
    }
    pub(super) fn remove_scale_recognizers_when_idle(&mut self) {
        self.input.scale_gestures.retain(|element, _| {
            self.input
                .active_pan_zoom
                .values()
                .any(|active| active.contains_scale(*element))
                || self.input.active_gestures.values().any(|active| {
                    active.members.iter().any(|candidate| {
                        candidate.element == *element
                            && candidate.kind == RetainedGestureKind::Scale
                    })
                })
        });
    }
    #[must_use]
    pub fn render_size(&self, id: RenderObjectId) -> Option<Size> {
        self.renders.get(id.0).map(|r| r.size)
    }
    /// Alphabetic baseline in this render object's local logical coordinate system.
    #[must_use]
    pub fn baseline(&self, id: RenderObjectId) -> Option<f32> {
        self.renders.get(id.0).and_then(|render| render.baseline)
    }
    /// A laid-out baseline for the requested policy, in local logical coordinates.
    #[must_use]
    pub fn baseline_for(
        &self,
        id: RenderObjectId,
        policy: incular_text::TextBaseline,
    ) -> Option<f32> {
        self.renders.get(id.0)?.selected_baseline(policy)
    }
    #[must_use]
    pub fn text_cache_bytes(&self) -> usize {
        self.text_engine.borrow().cache_bytes()
    }

    /// Restrict the disposable layout pools, not live widget layouts.
    pub fn set_text_cache_bytes(&self, bytes: usize) {
        let mut engine = self.text_engine.borrow_mut();
        if engine.cache_byte_budget() != bytes {
            engine.set_cache_byte_budget(bytes);
        }
    }

    #[must_use]
    pub fn text_diagnostics(&self) -> TextDiagnostics {
        self.text_engine.borrow().diagnostics()
    }
    /// Read-only view of the retained compositor layers (DevTools inspection).
    #[must_use]
    pub fn compositor_layers(&self) -> &incular_painting::LayerTree {
        &self.compositor
    }

    /// The independent compositing layer owned by a retained element. A
    /// repaint boundary owns a translation layer; effects can own their own
    /// layers without being repaint boundaries. Internal placement and
    /// picture recording alone do not make an ordinary box a layer owner.
    #[must_use]
    pub fn render_compositing_layer(
        &self,
        element: ElementId,
    ) -> Option<incular_painting::LayerId> {
        let render = self.renders.get(self.render_id(element)?.0)?;
        if !render.participates_in_paint() {
            return None;
        }
        super::painting::repaint_boundary_layer(render)
            .or_else(|| render.object.layers.attachment.primary_layer())
    }

    /// Resolves the creator of an owned compositing layer to this tree's
    /// live element. Returns none in release builds.
    #[must_use]
    pub fn compositing_layer_creator(
        &self,
        layer: incular_rendering::LayerId,
    ) -> Option<ElementId> {
        let creator = self.compositor.debug_creator(layer)?;
        let element = ElementId(creator.element);
        (creator.tree_id == self.tree_id() && self.element_exists(element)).then_some(element)
    }

    #[must_use]
    pub fn compositor_debug_tree(&self) -> String {
        self.compositor.debug_tree()
    }
    #[must_use]
    pub fn compositor_diagnostics(&self) -> incular_painting::CompositorDiagnostics {
        self.compositor.diagnostics()
    }
    #[must_use]
    pub fn button_state(&self, id: ElementId) -> Option<ButtonState> {
        self.render_id(id)
            .and_then(|render| self.renders.get(render.0))
            .and_then(|render| render.button_state().map(|state| state.visual))
    }
    pub fn set_button_state(&mut self, id: ElementId, state: ButtonState) -> Result<(), TreeError> {
        let interaction = self.elements.get(id.0).and_then(|element| {
            let WidgetKind::Button(spec) = element.widget.kind() else {
                return None;
            };
            spec.interaction.clone()
        });
        let render = self.render_id(id).ok_or(TreeError::MissingElement(id))?;
        let node = self.render_live_mut(render, "button render identity must remain live");
        if let Some(button) = node.button_state_mut()
            && button.visual != state
        {
            button.visual = state;
            button.hovered = matches!(state, ButtonState::Hovered);
            button.pressed = matches!(state, ButtonState::Pressed);
            button.focused = matches!(state, ButtonState::Focused);
            let snapshot = crate::internal::ActionInteractionState {
                hovered: button.hovered,
                pressed: button.pressed,
                focused: button.focused,
            };
            self.mark_render_paint(render);
            if let Some(interaction) = interaction {
                interaction.update(snapshot);
            }
        }
        Ok(())
    }

    /// Reports a press to a button's ink splashes (Flutter `InkWell`): a
    /// press at `global` (or, for keyboard activation, the button's center),
    /// or the press's outcome.
    pub fn button_ink(&mut self, id: ElementId, event: ButtonInk) {
        let interaction = self.elements.get(id.0).and_then(|element| {
            let WidgetKind::Button(spec) = element.widget.kind() else {
                return None;
            };
            spec.interaction.clone()
        });
        let Some(interaction) = interaction else {
            return;
        };
        let down = |tree: &Self, global: Option<Offset>| {
            let render = interaction
                .ink_box()
                .and_then(|ink| tree.find_effective_render_object(ink).ok().flatten())
                .or_else(|| tree.render_id(id))?;
            let size = tree.renders.get(render.0)?.size;
            let position = match global {
                Some(global) => tree
                    .render_world_transform(render)
                    .inverse_transform_point(global)?,
                None => Offset::new(size.width / 2., size.height / 2.),
            };
            Some(crate::internal::ActionInkEvent::Down { position, size })
        };
        match event {
            ButtonInk::Down(global) => {
                if let Some(event) = down(self, Some(global)) {
                    interaction.push_ink(event);
                }
            }
            ButtonInk::Activate => {
                if let Some(event) = down(self, None) {
                    interaction.push_ink(event);
                    interaction.push_ink(crate::internal::ActionInkEvent::Confirm);
                }
            }
            ButtonInk::Confirm => interaction.push_ink(crate::internal::ActionInkEvent::Confirm),
            ButtonInk::Cancel => interaction.push_ink(crate::internal::ActionInkEvent::Cancel),
        }
    }

    /// Updates retained hover, press, and focus bits independently. The
    /// legacy [`set_button_state`](Self::set_button_state) API remains a
    /// compatibility setter for callers that want an exclusive state.
    pub fn set_button_interaction(
        &mut self,
        id: ElementId,
        hovered: Option<bool>,
        pressed: Option<bool>,
        focused: Option<bool>,
    ) -> Result<(), TreeError> {
        let interaction = self.elements.get(id.0).and_then(|element| {
            let WidgetKind::Button(spec) = element.widget.kind() else {
                return None;
            };
            spec.interaction.clone()
        });
        let render = self.render_id(id).ok_or(TreeError::MissingElement(id))?;
        let node = self.render_live_mut(render, "button render identity must remain live");
        let Some(button) = node.button_state_mut() else {
            return Ok(());
        };
        let before = (button.hovered, button.pressed, button.focused);
        if let Some(value) = hovered {
            button.hovered = value;
        }
        if let Some(value) = pressed {
            button.pressed = value;
        }
        if let Some(value) = focused {
            button.focused = value;
        }
        button.visual = if button.pressed {
            ButtonState::Pressed
        } else if button.focused {
            ButtonState::Focused
        } else if button.hovered {
            ButtonState::Hovered
        } else {
            ButtonState::Normal
        };
        let after = (button.hovered, button.pressed, button.focused);
        if before != after {
            let snapshot = crate::internal::ActionInteractionState {
                hovered: button.hovered,
                pressed: button.pressed,
                focused: button.focused,
            };
            self.mark_render_paint(render);
            if let Some(interaction) = interaction {
                interaction.update(snapshot);
            }
        }
        Ok(())
    }
    /// Changes only retained animation progression. The accumulated logical
    /// timestamp is preserved, so pausing or slowing an already-running
    /// controller never jumps it forward to wall-clock time. Scales above 1
    /// speed animations up, up to [`MAX_ANIMATION_TIME_SCALE`].
    pub fn set_animation_time_scale(&mut self, scale: f32) {
        self.animation_time_scale = if scale.is_finite() {
            scale.clamp(0., MAX_ANIMATION_TIME_SCALE)
        } else {
            1.
        };
    }
    #[must_use]
    pub const fn animation_time_scale(&self) -> f32 {
        self.animation_time_scale
    }
    /// The retained animation clock at the raw frame time `real_now`. It
    /// advances by the scheduler-dilated frame interval (Flutter
    /// `timeDilation`, see [`incular_animation::set_time_dilation`]) times
    /// this tree's [`animation_time_scale`](Self::animation_time_scale).
    pub(super) fn animation_now(&mut self, real_now: Instant) -> Instant {
        let frame_now = incular_animation::scheduler::frame_timestamp(real_now);
        let (last_frame, last_animation) = self.animation_clock.unwrap_or((frame_now, frame_now));
        let elapsed = frame_now.saturating_duration_since(last_frame);
        let scaled = elapsed.mul_f32(self.animation_time_scale);
        let animation_now = last_animation.checked_add(scaled).unwrap_or(last_animation);
        self.animation_clock = Some((frame_now, animation_now));
        animation_now
    }
    /// Flutter `handleBeginFrame`: ticks the animation controllers that
    /// builds read, before the build, so a value that changes this frame is
    /// built, laid out and painted in this frame. The compositor pass ticks
    /// them again at the same time, which changes nothing; layer-only
    /// controllers (opacity, translation, scale) still tick there.
    /// Returns whether any controller changed.
    pub fn tick_animations(&mut self, now: Instant) -> bool {
        let transitioning = self.tick_view_transitions(now);
        if transitioning {
            return self.tick_controllers(now) || transitioning;
        }
        self.tick_controllers(now)
    }

    /// Starts requested `view_transition`s from the scene on screen (the
    /// layer tree still holds it) and advances running ones.
    fn tick_view_transitions(&mut self, now: Instant) -> bool {
        if crate::dx::view_transition::has_pending() {
            let scene = self.compositor.flatten();
            let scene = if self.compositor.has_surface_partitions() {
                scene.lift_surface_partitions()
            } else {
                scene
            };
            crate::dx::view_transition::start_pending(Some(&scene), &mut self.view_transitions);
        }
        if self.view_transitions.is_empty() {
            return false;
        }
        crate::dx::view_transition::tick(&mut self.view_transitions, &mut self.compositor, now)
    }

    fn tick_controllers(&mut self, now: Instant) -> bool {
        // Idle frames allocate nothing: look for a controller with work first.
        let busy = self.tracked.animated_nodes.iter().any(|&element| {
            let Some(element) = self.elements.get(element.0) else {
                return false;
            };
            element.overscroll_animating()
                || self
                    .renders
                    .get(element.render.0)
                    .is_some_and(|node| match node.object.kind() {
                        RenderKind::AnimationTicker {
                            controller,
                            auto_start,
                            repeat,
                            frame,
                            ..
                        } => {
                            frame.as_ref().is_some_and(FrameDelegate::is_active)
                                || controller.is_active()
                                || (repeat.is_some())
                                || (*auto_start
                                    && controller.status()
                                        == incular_animation::AnimationStatus::Dismissed)
                        }
                        // Sliver animations (header snaps, animated slivers)
                        // tick before layout too, as Flutter's tickers do, so
                        // the value they produce is laid out in this frame.
                        RenderKind::SliverViewport { config } => config.delegate.is_animating(),
                        RenderKind::CustomLayout {
                            delegate: crate::custom_layout::CustomLayoutDelegate::Flow(delegate),
                        } => delegate
                            .controllers()
                            .iter()
                            .any(AnimationController::is_active),
                        _ => false,
                    })
        });
        if !busy {
            return false;
        }
        let now = self.animation_now(now);
        let mut changed = self.tick_sliver_viewports_before_layout(now);
        changed |= self.tick_flow_controllers(now);
        // Reuse last frame's list. Taking it leaves a nested tick, if a
        // controller ever caused one, an empty list of its own.
        let mut tickers = std::mem::take(&mut self.ticker_scratch);
        tickers.extend(self.tracked.animated_nodes.iter().filter_map(|&element| {
            let render = self.elements.get(element.0)?.render;
            let node = self.renders.get(render.0)?;
            match node.object.kind() {
                RenderKind::AnimationTicker {
                    controller,
                    auto_start,
                    repeat,
                    revision,
                    frame,
                    ..
                } => Some(TickerVisit {
                    render,
                    element,
                    controller: controller.clone(),
                    auto_start: *auto_start,
                    repeat: *repeat,
                    revision: revision.clone(),
                    frame: frame.clone(),
                }),
                _ => None,
            }
        }));
        // Each element has its own render, so the keys are unique and an
        // unstable sort, which needs no buffer, gives the same order.
        tickers.sort_unstable_by_key(|ticker| ticker.render.0);
        for TickerVisit {
            element,
            controller,
            auto_start,
            repeat,
            revision,
            frame,
            ..
        } in tickers.drain(..)
        {
            let muted = self.animation_muted(element);
            if let Some(frame) = frame {
                if !muted && frame.is_active() && frame.tick(now) {
                    changed = true;
                    self.diagnostics.animation_ticks += 1;
                }
                continue;
            }
            // A self-ticking controller follows the `TickerMode` around the
            // node that ticks it, as Flutter's widget ticker providers do.
            let scheduler_owned = controller.has_vsync();
            if scheduler_owned && !controller.has_external_ticker_policy() {
                controller.set_ticker_muted(muted);
                controller.set_ticker_force_frames(self.animation_forces_frames(element));
            }
            if muted {
                continue;
            }
            if let Some(reverse) = repeat {
                if !controller.is_active() {
                    controller.repeat(now, reverse);
                }
            } else if auto_start
                && matches!(
                    controller.status(),
                    incular_animation::AnimationStatus::Dismissed
                )
            {
                controller.forward(now);
            }
            if !scheduler_owned && controller.tick(now) {
                changed = true;
                revision.set(revision.get().checked_add(1).expect("revision exhausted"));
                self.diagnostics.animation_ticks += 1;
            }
        }
        self.ticker_scratch = tickers;
        changed
    }

    fn tick_flow_controllers(&mut self, now: Instant) -> bool {
        let mut ticks = 0;
        for &element in &self.tracked.animated_nodes {
            let Some(node) = self
                .elements
                .get(element.0)
                .and_then(|element| self.renders.get(element.render.0))
            else {
                continue;
            };
            let RenderKind::CustomLayout {
                delegate: crate::custom_layout::CustomLayoutDelegate::Flow(delegate),
            } = node.object.kind()
            else {
                continue;
            };
            if delegate.controllers().is_empty() {
                continue;
            }
            let muted = self.animation_muted(element);
            for controller in delegate.controllers() {
                if controller.has_external_ticker_policy() {
                    continue;
                }
                if controller.has_vsync() {
                    controller.set_ticker_muted(muted);
                }
                if !muted && controller.tick(now) {
                    ticks += 1;
                }
            }
        }
        self.diagnostics.animation_ticks += ticks;
        ticks != 0
    }

    /// Ticks the animating sliver viewports before layout and marks the
    /// changed ones for layout. The compositor pass ticks them again at the
    /// same time, which changes nothing.
    fn tick_sliver_viewports_before_layout(&mut self, now: Instant) -> bool {
        let mut viewports = self
            .tracked
            .animated_nodes
            .iter()
            .filter_map(|&element| {
                let render = self.elements.get(element.0)?.render;
                let node = self.renders.get(render.0)?;
                match node.object.kind() {
                    RenderKind::SliverViewport { config } if config.delegate.is_animating() => {
                        Some((render, element, config.delegate.clone()))
                    }
                    _ => None,
                }
            })
            .collect::<Vec<_>>();
        viewports.compact_sort_by_key(|(render, ..)| render.0);
        let mut changed = false;
        for (render, element, delegate) in viewports {
            if self.animation_muted(element) {
                continue;
            }
            delegate.set_reduced_motion(self.environment.animations_disabled());
            if delegate.tick(now) {
                changed = true;
                self.diagnostics.animation_ticks += 1;
                self.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
            }
        }
        changed
    }

    /// Advances retained compositor properties. Pinned slivers may perform an
    /// immediate retained relayout so standalone `WidgetTree` users observe
    /// controller changes in the same update; any builder error is propagated.
    /// Whether `id` or an ancestor is hidden with animations paused.
    /// The overscroll indicator a scroll element paints, if it has one.
    pub(super) fn scroll_overscroll_indicator(
        &self,
        element: ElementId,
    ) -> Option<Rc<ScrollOverscrollIndicator>> {
        self.elements
            .get(element.0)?
            .auxiliary_state
            .as_ref()?
            .overscroll_indicator
            .as_ref()
            .map(|registration| registration.indicator.clone())
    }

    /// Follows a scroll offset change in a scroll view's own painting: the
    /// thumb layer moves, and only a view with an overscroll glow or a
    /// visible scrollbar track repaints. The default track is transparent,
    /// and a repaint is where scrollbar style changes take effect.
    fn sync_scroll_overlay(&mut self, render: RenderObjectId) {
        let repaints = self
            .element_for_render(render)
            .and_then(|element| self.scroll_overscroll_indicator(element))
            .is_some()
            || self
                .element_for_render(render)
                .is_some_and(|element| self.grid_overscroll_indicators(element).next().is_some())
            || self.scrollbar_track_visible(render);
        if repaints {
            self.mark_render_paint(render);
        } else {
            self.sync_scrollbar_thumb(render);
        }
    }

    /// Grid edge indicators in inner-horizontal, outer-vertical paint order.
    pub(super) fn grid_overscroll_indicators(
        &self,
        element: ElementId,
    ) -> impl Iterator<Item = &ScrollOverscrollIndicator> {
        self.elements
            .get(element.0)
            .and_then(|element| element.auxiliary_state.as_ref())
            .and_then(|auxiliary| auxiliary.grid_overscroll_indicators.as_ref())
            .into_iter()
            .flat_map(|pair| pair.iter().flatten())
            .map(|registration| registration.indicator.as_ref())
    }

    /// The ticker policy at an owner, independent of its animated descendants.
    #[doc(hidden)]
    #[must_use]
    pub fn owner_ticker_policy(&self, element: ElementId) -> (bool, bool) {
        (
            self.animation_muted(element),
            self.animation_forces_frames(element),
        )
    }

    /// Whether an ancestor mutes the tickers of `id`. Visiting the ancestors
    /// folds the same gates as `TickerMode::of`.
    pub(super) fn animation_muted(&self, id: ElementId) -> bool {
        self.gated_by_ancestor(id, |gate| gate.mutes)
    }

    fn animation_forces_frames(&self, id: ElementId) -> bool {
        self.gated_by_ancestor(id, |gate| gate.forces_frames)
    }

    fn gated_by_ancestor(&self, mut id: ElementId, gates: impl Fn(TickerGate) -> bool) -> bool {
        // Every ticker asks on every frame. Without a gate in the tree there
        // is nothing to find above it.
        if self.tracked.ticker_gates.is_empty() {
            return false;
        }
        while let Some(element) = self.elements.get(id.0) {
            if gates(TrackedElements::ticker_gate(element.widget.kind())) {
                return true;
            }
            let Some(parent) = element.parent else {
                return false;
            };
            id = parent;
        }
        false
    }

    pub fn update_compositor(&mut self, now: Instant) -> Result<(bool, bool), TreeError> {
        // The frame consumes any `with_transition` update by its end.
        struct EndTransaction;
        impl Drop for EndTransaction {
            fn drop(&mut self) {
                incular_animation::end_transaction();
            }
        }
        let _transaction = EndTransaction;
        self.refresh_local_ballistics(now);
        // Even a retained frame consumes the transition transaction and
        // advances the scaled clock. A controller can be written without
        // scheduling a ticker, so its presence alone requires sampling.
        let now = self.animation_now(now);
        self.flush_visual_properties(true);
        if self.compositor_initialized
            && self.tracked.compositor_nodes.is_empty()
            && self
                .sliver_reclips
                .as_ref()
                .is_none_or(|queue| queue.borrow().is_empty())
            && self
                .custom_painter_repaints
                .as_ref()
                .is_none_or(|state| !state.has_pending())
        {
            return Ok((false, false));
        }
        self.sample_compositor_layers(now)
    }

    /// Re-sorts the compositor visit order after a membership change.
    fn refresh_compositor_order(&mut self) {
        if !std::mem::take(&mut self.tracked.compositor_order_stale) {
            return;
        }
        let tracked = &mut self.tracked;
        tracked.compositor_order.clear();
        tracked.compositor_order.extend(
            tracked
                .compositor_nodes
                .iter()
                .filter_map(|&element| Some((self.elements.get(element.0)?.render, element))),
        );
        // Render ids are unique, so an in-place sort keeps the order and
        // needs no merge buffer.
        tracked
            .compositor_order
            .sort_unstable_by_key(|(render, _)| render.0);
    }

    /// The transform and resampling the content layer of a transform render
    /// takes from its configuration, controller and size, or `None` for
    /// other kinds and a fitted box without a child.
    fn compositor_transform(
        &self,
        node: &RenderNode,
    ) -> Option<(CoreTransform, Option<incular_rendering::ImageSampling>)> {
        let sampling = incular_rendering::FilterQuality::matrix_sampling;
        Some(match *node.object.kind() {
            RenderKind::Translate { ref controller } => {
                (CoreTransform::translation(controller.offset()), None)
            }
            RenderKind::Transform {
                transform,
                origin,
                alignment,
                fraction,
                ref slot,
                filter_quality,
                ..
            } => (
                resolve_transform(
                    slot.as_ref()
                        .map_or(transform, crate::custom_layout::FlowSlot::transform),
                    origin,
                    alignment,
                    fraction,
                    node.size,
                    self.transform_child_size(node),
                ),
                filter_quality.map(sampling),
            ),
            RenderKind::Affine { ref controller } => (controller.parts().resolve(node.size), None),
            // Flutter's scale and rotation transitions apply the filter
            // quality only while the animation runs.
            RenderKind::Scale {
                ref controller,
                origin,
                filter_quality,
            } => (
                transform_around(CoreTransform::scale(controller.scale()), origin, node.size),
                filter_quality
                    .filter(|_| controller.is_active())
                    .map(sampling),
            ),
            RenderKind::Rotation {
                ref controller,
                origin,
                alignment,
                filter_quality,
            } => (
                transform_around_alignment(
                    CoreTransform::rotation(controller.radians()),
                    origin,
                    alignment,
                    node.size,
                ),
                filter_quality
                    .filter(|_| controller.is_active())
                    .map(sampling),
            ),
            RenderKind::FittedBox { fit, alignment, .. } => {
                let child =
                    self.render_live(*node.children.first()?, "retained render must remain live");
                (
                    fitted_transform(child.size, node.size, fit, alignment),
                    None,
                )
            }
            _ => return None,
        })
    }

    /// Whether visiting `node` would change nothing: no controller runs and
    /// its layer already holds the value the visit would write. Kinds whose
    /// visit does more than that always answer `false`.
    fn compositor_settled(&self, node: &RenderNode) -> bool {
        let layers = &node.object.layers;
        let running = match *node.object.kind() {
            RenderKind::Translate { ref controller } => controller.is_active(),
            RenderKind::Scale { ref controller, .. } => controller.is_active(),
            RenderKind::Rotation { ref controller, .. } => controller.is_active(),
            RenderKind::Transform { .. }
            | RenderKind::Affine { .. }
            | RenderKind::FittedBox { .. } => false,
            RenderKind::AnimationTicker {
                frame: Some(ref frame),
                ..
            } => return !frame.is_active() && !frame.wants_geometry(),
            // A running, repeating or not yet started ticker has work, and one
            // with a ticker of its own follows the mode around it.
            RenderKind::AnimationTicker {
                ref controller,
                auto_start,
                repeat,
                ..
            } => {
                return repeat.is_none()
                    && !controller.is_active()
                    && !controller.has_vsync()
                    && !(auto_start
                        && controller.status() == incular_animation::AnimationStatus::Dismissed);
            }
            RenderKind::Opacity {
                alpha,
                ref controller,
            } => {
                let alpha = match controller {
                    Some(controller) if controller.is_active() || controller.has_gpu_fade() => {
                        return false;
                    }
                    Some(controller) => controller.opacity(),
                    None => alpha,
                };
                let alpha = incular_rendering::flutter_layer_opacity(alpha);
                return match layers.opacity() {
                    // A fully transparent fade has no layer at all.
                    None => alpha == 0.,
                    Some(layer) => {
                        alpha != 0.
                            && matches!(
                                self.compositor.layer(layer),
                                Some((incular_painting::LayerKind::Opacity { alpha: current }, _)) if *current == alpha
                            )
                    }
                };
            }
            _ => return false,
        };
        if running {
            return false;
        }
        let Some(content) = layers.content() else {
            return true;
        };
        self.compositor_transform(node).is_none_or(|(transform, sampling)| {
            matches!(
                self.compositor.layer(content),
                Some((incular_painting::LayerKind::Transform { transform: current, sampling: resampled }, _))
                    if *current == transform && *resampled == sampling
            )
        })
    }

    fn sample_compositor_layers(&mut self, now: Instant) -> Result<(bool, bool), TreeError> {
        let _span = tracing::info_span!("incular.composite").entered();
        let _phase_guard = self.guard_phase_root(FramePhase::Compositor);
        #[cfg(feature = "devtools")]
        let trace = self
            .root
            .and_then(|root| self.devtools_trace_begin_element(root, TracePhase::Composite));
        // Only compositor-dynamic nodes do work here; visit them in render
        // arena order.
        self.refresh_compositor_order();
        // A visit can lay out and remount, so iterate over a copy of the order.
        let mut nodes = std::mem::take(&mut self.compositor_scratch);
        nodes.clear();
        nodes.extend_from_slice(&self.tracked.compositor_order);
        let mut changed = self.flush_sliver_reclips();
        let mut focus_geometry_changed = false;
        let mut hover_geometry_changed = changed;
        changed |= self.flush_custom_painter_repaints();
        let mut active = false;
        for (_render, element) in nodes.drain(..) {
            let Some(node) = self.renders.get(_render.0) else {
                continue;
            };
            if self.compositor_settled(node) {
                continue;
            }
            let kind = node.object.shared_kind();
            let layers = node.object.layers.clone();
            // Hidden subtrees stop ticking; explicit controller changes still
            // reach their layers.
            // Resolved on first use: it walks the ancestors, and only a node
            // with a running animation or a ticker ever asks.
            let mut muted: Option<bool> = None;
            macro_rules! ticking {
                () => {
                    !*muted.get_or_insert_with(|| self.animation_muted(element))
                };
            }
            let constraints = self
                .renders
                .get(_render.0)
                .and_then(|render| render.constraints);
            let _node_guard = self.guard_render(FramePhase::Compositor, _render, constraints);
            let changed_before_node = std::mem::replace(&mut changed, false);
            let can_stretch = matches!(
                *kind,
                RenderKind::Scroll { .. }
                    | RenderKind::SliverViewport { .. }
                    | RenderKind::TwoDimensionalScrollView { .. }
            );
            let had_matrix_content = can_stretch
                && self
                    .renders
                    .get(_render.0)
                    .and_then(|node| self.automatic_matrix_content(node))
                    .is_some();
            // Flutter's Android overscroll indicator, owned by the scroll view
            // itself: advance it, keep its viewport current, and take the
            // paint-only stretch about the pulled edge. Views without one
            // (every non-Android view) skip this with one lookup.
            let mut stretch = None;
            let mut shader_stretch = None;
            if matches!(
                *kind,
                RenderKind::Scroll { .. } | RenderKind::SliverViewport { .. }
            ) && let Some(indicator) = self
                .scroll_overscroll_indicator(element)
                .filter(|_| ticking!())
            {
                let viewport = self
                    .renders
                    .get(_render.0)
                    .map_or(Size::ZERO, |node| node.size);
                indicator.set_viewport(viewport);
                let was_animating = indicator.is_animating();
                let animating = indicator.tick(now);
                stretch = indicator.stretch_transform(viewport);
                shader_stretch = indicator.shader_stretch();
                active |= animating;
                if shader_stretch.is_none() && (animating || was_animating) {
                    // The glow lives in the overlay picture.
                    changed = true;
                    self.mark_render_paint(_render);
                }
            }
            if let RenderKind::TwoDimensionalScrollView { ref config } = *kind {
                use crate::render_object::GridStretchPaint;
                let viewport = self
                    .renders
                    .get(_render.0)
                    .map_or(Size::ZERO, |node| node.size);
                let mut samples = [None; 2];
                let mut repaint_glow = false;
                if ticking!() {
                    for indicator in self.grid_overscroll_indicators(element) {
                        indicator.set_viewport(viewport);
                        let was_animating = indicator.is_animating();
                        let animating = indicator.tick(now);
                        active |= animating;
                        let (axis, paint) =
                            if let Some((axis, strength)) = indicator.shader_stretch() {
                                (
                                    axis,
                                    (strength != 0.)
                                        .then_some(GridStretchPaint::Shader(axis, strength)),
                                )
                            } else if let Some(transform) = indicator.stretch_transform(viewport) {
                                (indicator.axis(), Some(GridStretchPaint::Matrix(transform)))
                            } else {
                                repaint_glow |= animating || was_animating;
                                continue;
                            };
                        let index = usize::from(axis == Axis::Vertical);
                        let clip = if config
                            .overscroll_media_size
                            .is_some_and(|media| match axis {
                                Axis::Horizontal => media.width != viewport.width,
                                Axis::Vertical => media.height != viewport.height,
                            }) {
                            config.decoration_clips[index]
                        } else {
                            Clip::None
                        };
                        samples[index] = paint.map(|paint| (paint, clip));
                    }
                }
                if repaint_glow {
                    changed = true;
                    self.mark_render_paint(_render);
                }
                if let Some(node) = self.renders.get_mut(_render.0) {
                    changed |= node.object.layers.update_grid_stretch(
                        &mut self.compositor,
                        viewport,
                        samples,
                        matches!(
                            config.overscroll_styles[0],
                            crate::scroll_behavior::OverscrollStyle::Glow { .. }
                        ),
                    );
                }
            }
            let mut stretch_paint_changed = false;
            if matches!(
                *kind,
                RenderKind::Scroll { .. } | RenderKind::SliverViewport { .. }
            ) && let Some(node) = self.renders.get_mut(_render.0)
            {
                stretch_paint_changed = node.object.layers.update_scroll_stretch(
                    &mut self.compositor,
                    node.size,
                    shader_stretch,
                );
            }
            let scroll_transform = |offset: Offset| {
                let translation = CoreTransform::translation(offset);
                stretch.map_or(translation, |stretch| stretch.then(translation))
            };
            match *kind {
                RenderKind::Scroll {
                    ref controller,
                    axis,
                    reverse,
                    ..
                } => {
                    let offset = scroll_translation(controller, axis, reverse);
                    if let Some(content) = layers.content()
                        && self
                            .compositor
                            .update_transform(content, scroll_transform(offset))
                    {
                        self.sync_single_child_scroll_clip(_render, offset);
                        changed = true;
                        self.diagnostics.compositor_only_updates += 1;
                        self.diagnostics.scroll_offset_updates += 1;
                        // The retained content and the scrollbar thumb are
                        // layers that move; only an overscroll glow paints.
                        self.sync_scroll_overlay(_render);
                    }
                }
                RenderKind::SliverViewport { ref config } => {
                    // Push whether animations are disabled before ticking so
                    // snap decisions observe the current value, including
                    // delegates and render slivers built after the last
                    // environment change. The delegate stamps snap-capable
                    // descendants itself and skips unchanged values, so this
                    // stays one cheap call per viewport per frame.
                    config
                        .delegate
                        .set_reduced_motion(self.environment.animations_disabled());
                    if ticking!() && config.delegate.tick(now) {
                        changed = true;
                        self.diagnostics.animation_ticks += 1;
                        self.mark_render_dirty(
                            _render,
                            DirtyFlags::LAYOUT | DirtyFlags::PAINT,
                            true,
                        );
                    }
                    active |= ticking!() && config.delegate.is_animating();
                    if let Some(content) = layers.content()
                        && self.compositor.update_transform(
                            content,
                            scroll_transform(sliver_scroll_translation(config)),
                        )
                    {
                        changed = true;
                        self.diagnostics.compositor_only_updates += 1;
                        self.diagnostics.scroll_offset_updates += 1;
                        self.sync_scroll_overlay(_render);
                        Self::settle_item_slivers(config, false);
                        let has_overlay_children = self
                            .element_for_render(_render)
                            .and_then(|element| self.elements.get(element.0))
                            .is_some_and(|element| {
                                element
                                    .sliver_overlay_ids()
                                    .is_some_and(|ids| !ids.is_empty())
                            });
                        if has_overlay_children
                            || self.viewport_needs_debug_padding(config)
                            || config.delegate.scroll_layout_dependency()
                                == crate::scrolling::SliverScrollDependency::ScrollOffset
                        {
                            // Scroll-dependent geometry needs retained layout
                            // even when the materialized cache window is valid.
                            self.mark_render_dirty(_render, DirtyFlags::LAYOUT, true);
                            if let Some(constraints) = self
                                .renders
                                .get(_render.0)
                                .and_then(|render| render.constraints)
                            {
                                // Standalone WidgetTree users do not have a
                                // runtime layout phase between a controller
                                // jump and this compositor call. Run the
                                // already-known viewport layout now so header
                                // placement is observable immediately; the
                                // runtime reuses the cached result on its next
                                // layout.
                                self.layout_render(_render, constraints)?;
                            }
                        }
                    }
                }
                RenderKind::PersistentHeader {
                    ref controller,
                    axis,
                    reverse,
                    pinned,
                } => {
                    let offset = self
                        .persistent_header_translation(_render, controller, axis, reverse, pinned);
                    if let Some(content) = layers.content()
                        && self
                            .compositor
                            .update_transform(content, CoreTransform::translation(offset))
                    {
                        changed = true;
                        self.diagnostics.compositor_only_updates += 1;
                        self.diagnostics.scroll_offset_updates += 1;
                    }
                }
                RenderKind::CustomLayout {
                    delegate: crate::custom_layout::CustomLayoutDelegate::Flow(ref delegate),
                } => {
                    let enabled = ticking!();
                    for controller in delegate.controllers() {
                        if controller.has_external_ticker_policy() {
                            continue;
                        }
                        if controller.has_vsync() {
                            controller.set_ticker_muted(!enabled);
                        }
                        if enabled && controller.is_active() && controller.tick(now) {
                            changed = true;
                            self.diagnostics.animation_ticks += 1;
                        }
                        active |= enabled && controller.is_active();
                    }
                }
                RenderKind::AnimationTicker {
                    frame: Some(ref frame),
                    ..
                } => {
                    let active_before = frame.is_active();
                    let can_tick = active_before && ticking!();
                    if can_tick && frame.tick(now) {
                        changed = true;
                        self.diagnostics.animation_ticks += 1;
                    }
                    let wants_geometry = frame.wants_geometry();
                    if wants_geometry {
                        frame.geometry(self.frame_geometry(_render));
                    }
                    // Ticking may settle or wake more work, and geometry may
                    // wake an idle delegate. Otherwise the first activity
                    // result still stands. An already-active muted delegate
                    // stays muted even if its geometry changes.
                    let active_after = if can_tick || (!active_before && wants_geometry) {
                        frame.is_active()
                    } else {
                        active_before
                    };
                    active |= active_after && ticking!();
                    // Lowered again when the next frame marks its layers.
                    if frame.is_raised() && !self.raised.contains(&element) {
                        self.raised.push(element);
                        changed = true;
                    }
                }
                RenderKind::AnimationTicker {
                    ref controller,
                    auto_start,
                    repeat,
                    ref revision,
                    ..
                } => {
                    // After build, propagate TickerMode without ticking a
                    // scheduler-owned controller. Unmuting schedules its
                    // next transient callback, not an extra value callback
                    // on the frame that performed the unmute.
                    let scheduler_owned = controller.has_vsync();
                    if scheduler_owned && !controller.has_external_ticker_policy() {
                        controller.set_ticker_muted(!ticking!());
                        controller.set_ticker_force_frames(self.animation_forces_frames(element));
                    }
                    if ticking!() {
                        if let Some(reverse) = repeat {
                            if !controller.is_active() {
                                controller.repeat(now, reverse);
                            }
                        } else if auto_start
                            && matches!(
                                controller.status(),
                                incular_animation::AnimationStatus::Dismissed
                            )
                        {
                            controller.forward(now);
                        }
                    }
                    if !scheduler_owned
                        && controller.is_active()
                        && ticking!()
                        && controller.tick(now)
                    {
                        changed = true;
                        revision.set(revision.get().checked_add(1).expect("revision exhausted"));
                        self.diagnostics.animation_ticks += 1;
                    }
                    active |= controller.is_active() && ticking!();
                }
                RenderKind::Translate { .. }
                | RenderKind::Transform { .. }
                | RenderKind::Affine { .. }
                | RenderKind::Scale { .. }
                | RenderKind::Rotation { .. }
                | RenderKind::FittedBox { .. } => {
                    macro_rules! tick {
                        ($controller:expr) => {{
                            if $controller.is_active() && ticking!() && $controller.tick(now) {
                                self.diagnostics.animation_ticks += 1;
                            }
                            active |= $controller.is_active() && ticking!();
                        }};
                    }
                    match *kind {
                        RenderKind::Translate { ref controller } => tick!(controller),
                        RenderKind::Scale { ref controller, .. } => tick!(controller),
                        RenderKind::Rotation { ref controller, .. } => tick!(controller),
                        _ => {}
                    }
                    // Layout placement lives on `layer`; the inner retained
                    // transform carries only the compositor-only movement.
                    let node = self.render_live(_render, "retained render must remain live");
                    if let Some(content) = layers.content()
                        && let Some((transform, sampling)) = self.compositor_transform(node)
                    {
                        if self.compositor.update_transform(content, transform) {
                            changed = true;
                            self.diagnostics.compositor_only_updates += 1;
                        }
                        changed |= self.compositor.update_transform_sampling(content, sampling);
                    }
                }
                RenderKind::Opacity {
                    alpha,
                    ref controller,
                } => {
                    if let Some(controller) = controller {
                        if let Some(fade) = controller.take_gpu_fade() {
                            // Hand the fade to the compositor once; the
                            // renderer draws every frame of it.
                            let layer = self
                                .render_live(_render, "retained render must remain live")
                                .object
                                .layers
                                .opacity();
                            let to = incular_rendering::flutter_layer_opacity(fade.to);
                            if layer.is_some_and(|layer| {
                                self.compositor.animate_opacity(layer, to, fade.timing)
                            }) {
                                controller.set_opacity(fade.to);
                                changed = true;
                                self.diagnostics.compositor_only_updates += 1;
                            } else {
                                controller.fall_back(fade);
                            }
                        }
                        if controller.is_active() && ticking!() && controller.tick(now) {
                            self.diagnostics.animation_ticks += 1;
                        }
                        active |= controller.is_active() && ticking!();
                    }
                    let alpha = controller
                        .as_ref()
                        .map_or(alpha, OpacityController::opacity);
                    if self.update_render_opacity(_render, alpha) {
                        changed = true;
                        self.diagnostics.compositor_only_updates += 1;
                    }
                }
                RenderKind::Blur {
                    sigma_x,
                    sigma_y,
                    ref controller,
                    ..
                } => {
                    let mut sigma_x = sigma_x;
                    let mut sigma_y = sigma_y;
                    if let Some(controller) = controller {
                        if controller.is_active() && ticking!() && controller.tick(now) {
                            self.diagnostics.animation_ticks += 1;
                        }
                        active |= controller.is_active() && ticking!();
                        sigma_x = controller.sigma();
                        sigma_y = sigma_x;
                    }
                    if let Some(layer) = layers.blur()
                        && self
                            .compositor
                            .update_blur(layer, GaussianBlur::new(sigma_x, sigma_y))
                    {
                        changed = true;
                        self.diagnostics.compositor_only_updates += 1;
                    }
                }
                RenderKind::DropShadow {
                    offset,
                    sigma_x,
                    sigma_y,
                    color,
                    shadow_only,
                    ref controller,
                } => {
                    let mut shadow = DropShadowEffect::asymmetric(offset, sigma_x, sigma_y, color)
                        .shadow_only(shadow_only);
                    if let Some(controller) = controller {
                        if controller.is_active() && ticking!() && controller.tick(now) {
                            self.diagnostics.animation_ticks += 1;
                        }
                        active |= controller.is_active() && ticking!();
                        shadow = DropShadowEffect::new(
                            controller.offset(),
                            controller.sigma(),
                            controller.color(),
                        );
                    }
                    if let Some(layer) = layers.shadow()
                        && self.compositor.update_drop_shadow(layer, shadow)
                    {
                        changed = true;
                        self.diagnostics.compositor_only_updates += 1;
                    }
                }
                RenderKind::ColorFiltered {
                    ref filter,
                    ref controller,
                    ..
                } => {
                    let mut filter = **filter;
                    if let Some(controller) = controller {
                        if controller.is_active() && ticking!() && controller.tick(now) {
                            self.diagnostics.animation_ticks += 1;
                        }
                        active |= controller.is_active() && ticking!();
                        filter = controller.filter();
                    }
                    if let Some(layer) = layers.color_filter()
                        && self.compositor.update_color_filter(layer, filter)
                    {
                        changed = true;
                        self.diagnostics.compositor_only_updates += 1;
                    }
                }
                RenderKind::Blend { mode } => {
                    if let Some(layer) = layers.blend()
                        && self.compositor.update_blend(layer, mode)
                    {
                        changed = true;
                        self.diagnostics.compositor_only_updates += 1;
                    }
                }
                RenderKind::ShaderMask { blend_mode, .. } => {
                    if let Some(layer) = layers.shader_mask()
                        && self.compositor.update_shader_mask_blend(layer, blend_mode)
                    {
                        changed = true;
                        self.diagnostics.compositor_only_updates += 1;
                    }
                }
                RenderKind::BackdropFilter {
                    blur,
                    blend_mode,
                    enabled,
                    matrix,
                    backdrop_key,
                    ..
                } => {
                    if let Some(layer) = layers.backdrop_filter()
                        && (self
                            .compositor
                            .update_backdrop_filter(layer, blur, blend_mode, enabled)
                            | self.compositor.update_backdrop_matrix(layer, matrix)
                            | self.compositor.update_backdrop_key(layer, backdrop_key))
                    {
                        changed = true;
                        self.diagnostics.compositor_only_updates += 1;
                    }
                }
                _ => {}
            }
            let node_changed = changed;
            changed |= changed_before_node || stretch_paint_changed;
            if node_changed {
                self.resume_geometry_paint(_render, &kind);
            }
            // Scrolling, transforms and the like move every semantic bound
            // below this node without any layout. Opacity, filters and
            // blends change pixels only: no bound and no semantic value.
            if node_changed
                && !matches!(
                    *kind,
                    RenderKind::Opacity { .. }
                        | RenderKind::Blur { .. }
                        | RenderKind::ViewportStretch { .. }
                        | RenderKind::DropShadow { .. }
                        | RenderKind::ColorFiltered { .. }
                        | RenderKind::Blend { .. }
                        | RenderKind::ShaderMask { .. }
                        | RenderKind::BackdropFilter { .. }
                )
            {
                focus_geometry_changed = true;
                // Retained transform controllers can move an interactive
                // subtree, including a leader target, without laying it out.
                hover_geometry_changed |= had_matrix_content
                    || (can_stretch
                        && self
                            .renders
                            .get(_render.0)
                            .and_then(|node| self.automatic_matrix_content(node))
                            .is_some())
                    || matches!(
                        *kind,
                        RenderKind::Translate { .. }
                            | RenderKind::Transform { .. }
                            | RenderKind::Scale { .. }
                            | RenderKind::Affine { .. }
                            | RenderKind::Rotation { .. }
                            | RenderKind::FittedBox { .. }
                    );
                self.mark_render_semantics(
                    _render,
                    SemanticsDirty::Bounds.union(SemanticsDirty::Node),
                );
            }
            // A controlled opacity hides its child's semantics at zero alpha
            // (unless always included), so an animated alpha re-collects the
            // subtree it governs.
            if node_changed
                && matches!(
                    *kind,
                    RenderKind::Opacity {
                        controller: Some(_),
                        ..
                    }
                )
            {
                self.mark_render_semantics(_render, SemanticsDirty::Subtree);
            }
            #[cfg(feature = "devtools")]
            if node_changed
                && let Some(element) = self.element_for_render(_render)
                && let Some(element) = self.elements.get_mut(element.0)
            {
                element.dev.composites += 1;
                element.dev.composite_reason =
                    Some("retained compositor property changed; paint reused".into());
            }
        }
        self.compositor_scratch = nodes;
        if !self.compositor_initialized {
            changed = true;
            self.diagnostics.compositor_only_updates += 1;
            self.compositor_initialized = true;
        }
        if changed {
            self.diagnostics.composites += 1;
        }
        if hover_geometry_changed {
            self.input.hover_hit_revision = self.input.hover_hit_revision.wrapping_add(1);
        }
        if focus_geometry_changed {
            self.refresh_focus_geometry(true);
        }
        #[cfg(feature = "devtools")]
        self.devtools_trace_end(trace);
        Ok((changed, active))
    }
    pub fn scroll_at(&mut self, point: Offset, delta: Offset) -> bool {
        self.scroll_at_with_axis_flip(point, delta, false)
    }

    /// [`Self::scroll_at`] for a wheel sample taken while the platform's
    /// scroll-axis modifier (Shift) is held: scrollables read the vertical
    /// delta as horizontal and the horizontal one as vertical, as Flutter's
    /// `ScrollableState._pointerSignalEventDelta` does for a mouse. Pointer
    /// signal listeners still receive the sample unchanged.
    pub fn scroll_at_with_axis_flip(
        &mut self,
        point: Offset,
        delta: Offset,
        flip_axes: bool,
    ) -> bool {
        let (claimed, observed) = self.route_pointer_scroll(
            mouse_wheel_event(point, delta),
            WheelRouting::Distance { flip_axes },
        );
        claimed || observed
    }

    /// Dispatches a wheel event and allows the host's default action if
    /// neither a listener nor a scroll view claims it. A listener observing
    /// the event without registering does not suppress the host fallback.
    pub fn scroll_at_with_platform_response(
        &mut self,
        point: Offset,
        delta: Offset,
        flip_axes: bool,
        respond: impl FnOnce(bool),
    ) -> bool {
        let (claimed, observed) = self.route_pointer_scroll(
            mouse_wheel_event(point, delta),
            WheelRouting::Distance { flip_axes },
        );
        if !claimed {
            respond(true);
        }
        claimed || observed
    }

    /// Delivers a metadata-bearing discrete scroll without treating a
    /// trackpad as a mouse wheel. The axis modifier applies only to mice.
    pub fn scroll_signal_at(
        &mut self,
        event: crate::raw_input::RawPointerEvent,
        flip_axes: bool,
    ) -> bool {
        let (claimed, observed) = self.route_pointer_scroll(
            event,
            WheelRouting::Signal(WheelAxes::Precomputed(flip_axes)),
        );
        claimed || observed
    }

    /// Routes host input using each candidate viewport's effective
    /// ScrollBehavior and the live keyboard state.
    pub fn scroll_signal_with_keyboard(
        &mut self,
        event: crate::raw_input::RawPointerEvent,
        state: &incular_core::HardwareKeyboardState,
        shift_hint: bool,
    ) -> bool {
        self.scroll_signal_with_keyboard_and_response(event, state, shift_hint, |_| {})
    }

    /// Routes a physical scroll signal and reports whether the host may
    /// apply its default action. A listener observing it is not a claim.
    pub fn scroll_signal_with_keyboard_and_response(
        &mut self,
        event: crate::raw_input::RawPointerEvent,
        state: &incular_core::HardwareKeyboardState,
        shift_hint: bool,
        respond: impl FnOnce(bool),
    ) -> bool {
        let (claimed, observed) = self.route_pointer_scroll(
            event,
            WheelRouting::Signal(WheelAxes::Keyboard { state, shift_hint }),
        );
        respond(!claimed);
        claimed || observed
    }

    /// Like [Self::scroll_signal_at], reporting the resolver's exact
    /// disposition once. Merely observing a sample does not claim it.
    pub fn scroll_signal_at_with_platform_response(
        &mut self,
        event: crate::raw_input::RawPointerEvent,
        flip_axes: bool,
        respond: impl FnOnce(bool),
    ) -> bool {
        let (claimed, observed) = self.route_pointer_scroll(
            event,
            WheelRouting::Signal(WheelAxes::Precomputed(flip_axes)),
        );
        respond(!claimed);
        claimed || observed
    }

    /// Delivers a discrete pinch factor at the pointer without synthesizing
    /// scroll, motion, or a pan/zoom stream.
    pub fn scale_signal_at(
        &self,
        mut event: crate::raw_input::RawPointerEvent,
        scale: f32,
    ) -> bool {
        if !scale.is_finite() || scale <= 0. {
            return false;
        }
        event.scale_signal = Some(scale);
        let signal = crate::raw_input::PointerSignalResolver::begin();
        let observed = self.dispatch_pointer_signal(event);
        if let Some((_, callback)) = signal.finish() {
            callback();
            true
        } else {
            observed
        }
    }

    fn route_pointer_scroll(
        &mut self,
        event: crate::raw_input::RawPointerEvent,
        routing: WheelRouting<'_>,
    ) -> (bool, bool) {
        let point = event.position;
        let delta = event.scroll_delta;
        // Flutter dispatches the `PointerScrollEvent` to every listener on
        // the hit path; scrollables then claim it through the resolver.
        let signal = crate::raw_input::PointerSignalResolver::begin();
        let signaled = self.dispatch_pointer_signal(event);
        let claim = signal.finish();
        if matches!(routing, WheelRouting::Signal(_))
            && self.dragging_explicit_scrollbar_covers_wheel(point)
        {
            return (true, signaled);
        }
        let delta = if matches!(routing, WheelRouting::Distance { flip_axes: true }) {
            Offset::new(delta.y, delta.x)
        } else {
            delta
        };
        // `PointerSignalResolver.resolve`: the first registration wins, and
        // listeners and scrollables register innermost first. A scroll view
        // that would move for the delta registers in its own turn, so a
        // listener inside it wins over it and one outside it loses.
        let signal_scroller = match routing {
            WheelRouting::Signal(axes) => self.pointer_scroll_claim(event, axes),
            WheelRouting::Distance { .. } => None,
        };
        if let Some((listener, callback)) = claim {
            let scroller = match routing {
                WheelRouting::Signal(_) => signal_scroller.as_ref().map(|(element, ..)| *element),
                WheelRouting::Distance { .. } => self.innermost_wheel_viewport(point, delta),
            };
            let listener_wins = match (scroller, listener) {
                (None, _) => true,
                (Some(scroller), Some(listener)) => self.is_ancestor(scroller, listener),
                (Some(_), None) => false,
            };
            if listener_wins {
                callback();
                return (true, signaled);
            }
        }
        match routing {
            WheelRouting::Distance { .. } => (self.scroll_viewports_at(point, delta), signaled),
            WheelRouting::Signal(_) => {
                let Some((_, controller, physics, logical, nested_path)) = signal_scroller else {
                    return (false, signaled);
                };
                if let Some(path) = nested_path {
                    ScrollController::bind_drag_chain(path.iter());
                }
                let moved = controller
                    .apply_nested_pointer_scroll(logical)
                    .unwrap_or_else(|| {
                        controller.apply_pointer_scroll(physics, logical).consumed != 0.
                    });
                if moved {
                    self.diagnostics.scroll_events += 1;
                }
                // The resolver claimed the entire sample, even if a custom
                // position observer superseded the controller's movement.
                (true, signaled)
            }
        }
    }

    fn pointer_scroll_claim(
        &self,
        event: crate::raw_input::RawPointerEvent,
        axes: WheelAxes<'_>,
    ) -> Option<PointerScrollClaim> {
        let element = self
            .hit_test(event.position)
            .and_then(|render| self.element_for_render(render))?;
        let chain = self.scrollable_viewport_chain_matching(element, |_, _, _| true);
        let nested_path = chain
            .iter()
            .any(|(_, controller, ..)| controller.nested_outer_coordinator().is_some())
            .then(|| self.scrollable_viewport_chain(element))
            .filter(|single_axis| {
                single_axis
                    .iter()
                    .skip(1)
                    .any(|(_, controller, ..)| controller.nested_outer_coordinator().is_some())
            })
            .map(|single_axis| {
                single_axis
                    .into_iter()
                    .map(|(_, controller, ..)| controller)
                    .collect()
            });
        let candidate =
            chain
                .into_iter()
                .find_map(|(element, controller, axis, reverse, physics)| {
                    let flip = event.kind == crate::raw_input::PointerDeviceKind::Mouse
                        && match axes {
                            WheelAxes::Precomputed(flip) => flip,
                            WheelAxes::Keyboard { state, shift_hint } => self
                                .elements
                                .get(element.0)
                                .and_then(|node| {
                                    node.render_context
                                        .read_shared::<crate::scrolling::ScopedScrollableBehavior>()
                                        .and_then(|scope| scope.for_controller(&controller))
                                        .or_else(|| {
                                            node.render_context
                                                .read_shared::<crate::ScrollBehavior>()
                                        })
                                })
                                .map_or_else(
                                    || {
                                        crate::ScrollBehavior::default()
                                            .flip_wheel_axes(state, shift_hint)
                                    },
                                    |behavior| behavior.flip_wheel_axes(state, shift_hint),
                                ),
                        };
                    let delta = event.scroll_delta;
                    let physical = if flip {
                        scroll_delta_for_axis(axis, Offset::new(delta.y, delta.x))
                    } else {
                        scroll_delta_for_axis(axis, delta)
                    };
                    let logical = if reverse { -physical } else { physical };
                    let offset = controller.offset();
                    let min = controller.min_offset();
                    let max = controller.max_offset();
                    (logical.is_finite()
                        && ((logical > 0. && offset < max) || (logical < 0. && offset > min))
                        && physics.should_accept_user_offset(offset, min, max))
                    .then_some((element, controller, physics, logical))
                })?;
        let nested_path =
            nested_path.filter(|path: &Vec<ScrollController>| path.contains(&candidate.1));
        Some((
            candidate.0,
            candidate.1,
            candidate.2,
            candidate.3,
            nested_path,
        ))
    }

    /// Whether `ancestor` is a strict ancestor of `element`.
    pub(super) fn is_ancestor(&self, ancestor: ElementId, element: ElementId) -> bool {
        let mut current = self.parent(element);
        while let Some(parent) = current {
            if parent == ancestor {
                return true;
            }
            current = self.parent(parent);
        }
        false
    }

    fn foreground_scroll_surfaces<'a>(
        &'a self,
        hit: Option<ElementId>,
        coincident: &'a [ElementId],
    ) -> impl Iterator<Item = ElementId> + 'a {
        coincident.iter().copied().filter(move |&candidate| {
            self.scroll_hit_test_behavior(candidate) == Some(crate::HitTestBehavior::Translucent)
                && hit.is_none_or(|hit| candidate != hit && !self.is_ancestor(candidate, hit))
        })
    }

    /// The innermost scroll viewport under `point` that a wheel `delta`
    /// would move: Flutter's `Scrollable` registers for a pointer signal only
    /// when its physics accept user offsets and the target offset differs
    /// from its position.
    fn innermost_wheel_viewport(&self, point: Offset, delta: Offset) -> Option<ElementId> {
        let mut element = self
            .hit_test(point)
            .and_then(|render| self.element_for_render(render))?;
        loop {
            let render = self
                .element_live(element, "scroll ancestor element must remain live")
                .render;
            let viewport = match self
                .render_live(render, "scroll ancestor render must remain live")
                .object
                .kind()
            {
                RenderKind::Scroll {
                    controller,
                    axis,
                    reverse,
                    physics,
                    ..
                } => Some((controller.clone(), *axis, *reverse, *physics)),
                RenderKind::SliverViewport { config } => Some((
                    config.controller.clone(),
                    config.axis,
                    config.reverse,
                    config.physics,
                )),
                RenderKind::TwoDimensionalScrollView { config } => config
                    .scroll_interactions()
                    .into_iter()
                    .find(|(controller, axis, reverse, physics)| {
                        let physical = scroll_delta_for_axis(*axis, delta);
                        let logical = if *reverse { -physical } else { physical };
                        let offset = controller.offset();
                        self.viewport_lease_live(element, controller)
                            && physics.should_accept_user_offset(
                                offset,
                                controller.min_offset(),
                                controller.max_offset(),
                            )
                            && ((logical > 0. && offset < controller.max_offset())
                                || (logical < 0. && offset > controller.min_offset()))
                    })
                    .map(|(controller, axis, reverse, physics)| {
                        (controller.clone(), axis, reverse, physics)
                    }),
                _ => None,
            };
            if let Some((controller, axis, reverse, physics)) = viewport {
                let physical = scroll_delta_for_axis(axis, delta);
                let logical = if reverse { -physical } else { physical };
                let offset = controller.offset();
                let moves = (logical > 0. && offset < controller.max_offset())
                    || (logical < 0. && offset > controller.min_offset());
                if physics.scrollability != incular_scroll::Scrollability::Never && moves {
                    return Some(element);
                }
            }
            element = self.parent(element)?;
        }
    }

    fn scroll_viewports_at(&mut self, point: Offset, delta: Offset) -> bool {
        let Some(mut element) = self
            .hit_test(point)
            .and_then(|render| self.element_for_render(render))
        else {
            return false;
        };
        // The hit-tested leaf walks outward through its retained ancestors.
        // Passing the resulting innermost-first chain to the coordinator
        // transfers only boundary remainder to an outer scroll viewport.
        let mut viewports = smallvec::SmallVec::<[_; 2]>::new();
        loop {
            let render = self
                .element_live(element, "scroll ancestor element must remain live")
                .render;
            match self
                .render_live(render, "scroll ancestor render must remain live")
                .object
                .kind()
            {
                RenderKind::Scroll {
                    controller,
                    axis,
                    reverse,
                    physics,
                    ..
                } => viewports.push((controller.clone(), *axis, *reverse, *physics)),
                RenderKind::SliverViewport { config } => viewports.push((
                    config.controller.clone(),
                    config.axis,
                    config.reverse,
                    config.physics,
                )),
                RenderKind::TwoDimensionalScrollView { config } => {
                    viewports.extend(
                        config
                            .scroll_interactions()
                            .into_iter()
                            .filter(|(controller, ..)| {
                                self.viewport_lease_live(element, controller)
                            })
                            .map(|(controller, axis, reverse, physics)| {
                                (controller.clone(), axis, reverse, physics)
                            }),
                    );
                }
                _ => {}
            }
            let Some(parent) = self.parent(element) else {
                break;
            };
            element = parent;
        }
        if viewports.is_empty() {
            return false;
        }
        // Each viewport reads the wheel on its own axis, so a vertical wheel
        // over a horizontal list still reaches the vertical page around it
        // (Flutter: a scrollable registers for the signal only when its own
        // axis delta would move it). Same-axis ancestors receive only the
        // boundary remainder of the viewports inside them.
        let mut consumed = apply_wheel_to_viewports(&viewports, delta);
        // A plain mouse wheel only produces vertical deltas. When nothing on
        // the hit path scrolls vertically at all, the wheel drives the
        // horizontal viewports instead, so a horizontal-only strip stays
        // scrollable without a horizontal wheel or Shift.
        if consumed == 0.
            && delta.x == 0.
            && delta.y != 0.
            && viewports
                .iter()
                .all(|(_, axis, _, _)| *axis == Axis::Horizontal)
        {
            consumed = apply_wheel_to_viewports(&viewports, Offset::new(delta.y, 0.));
        }
        if consumed != 0. {
            self.diagnostics.scroll_events += 1;
            true
        } else {
            false
        }
    }
    /// Applies a semantic page action to the controller owned by this viewport.
    /// Flutter's absolute accessibility offset request. It targets this
    /// viewport, not its focused descendant, and bypasses drag physics.
    pub fn semantic_scroll_to_offset(&self, id: ElementId, x: f64, y: f64) -> bool {
        let Some(render) = self.render_id(id).and_then(|id| self.renders.get(id.0)) else {
            return false;
        };
        let (controller, axis, physics) = match render.object.kind() {
            RenderKind::Scroll {
                controller,
                axis,
                physics,
                ..
            } => (controller, *axis, *physics),
            RenderKind::SliverViewport { config } => {
                (&config.controller, config.axis, config.physics)
            }
            RenderKind::ListWheelScrollView { config } => {
                let (controller, _) = config.scroll_interaction();
                (controller, Axis::Vertical, controller.attached_physics())
            }
            _ => return false,
        };
        if !self.viewport_lease_live(id, controller)
            || !controller.has_content_dimensions()
            || !physics.allows_implicit_scrolling()
            || controller.max_offset() <= controller.min_offset()
        {
            return false;
        }
        let offset = match axis {
            Axis::Horizontal => x,
            Axis::Vertical => y,
        };
        Self::move_accessibility_position(controller, physics, offset as f32)
    }

    /// Flutter's accessibility swipe scrolls 80 percent of a viewport in
    /// the physical swipe direction, independent of the logical aliases.
    pub fn semantic_scroll_direction(
        &mut self,
        id: ElementId,
        action: incular_semantics::SemanticActionKind,
    ) -> bool {
        let Some(render) = self.render_id(id).and_then(|id| self.renders.get(id.0)) else {
            return false;
        };
        let (controller, axis, reverse, physics) = match render.object.kind() {
            RenderKind::Scroll {
                controller,
                axis,
                reverse,
                physics,
                ..
            } => (controller, *axis, *reverse, *physics),
            RenderKind::SliverViewport { config } => (
                &config.controller,
                config.axis,
                config.reverse,
                config.physics,
            ),
            RenderKind::ListWheelScrollView { config } => {
                let (controller, _) = config.scroll_interaction();
                (
                    controller,
                    Axis::Vertical,
                    false,
                    controller.attached_physics(),
                )
            }
            _ => return false,
        };
        let offset = controller.offset();
        let (min, max) = (controller.min_offset(), controller.max_offset());
        if !self.viewport_lease_live(id, controller)
            || !physics.should_accept_user_offset(offset, min, max)
        {
            return false;
        }
        let (forward, backward) = super::semantics::semantic_scroll_directions(axis, reverse);
        let step = 0.8 * controller.viewport_extent();
        let delta = if action == forward && offset < max {
            step
        } else if action == backward && offset > min {
            -step
        } else {
            return false;
        };
        let changed = if Self::accessibility_position_snaps(physics) {
            // A directional action requests the usual 80% increment.
            // A page or wheel then settles at its configured snap point.
            let target = (offset + delta).clamp(min, max);
            Self::move_accessibility_position(controller, physics, target)
        } else {
            controller.apply_physics(physics, delta).consumed != 0.
        };
        if changed {
            self.diagnostics.scroll_events += 1;
        }
        changed
    }

    fn accessibility_position_snaps(physics: ScrollPhysics) -> bool {
        matches!(
            physics.snap,
            incular_scroll::SnapPhysics::PageViewport
                | incular_scroll::SnapPhysics::FixedExtent { .. }
        )
    }

    fn move_accessibility_position(
        controller: &ScrollController,
        physics: ScrollPhysics,
        target: f32,
    ) -> bool {
        if Self::accessibility_position_snaps(physics) {
            let previous = controller.offset();
            controller.reveal_at(target);
            controller.offset() != previous
        } else {
            controller.jump_to(target)
        }
    }

    /// Routes a grid accessibility action to the position represented by the
    /// published node, not the main axis or whichever controller last moved.
    #[doc(hidden)]
    pub fn semantic_grid_scroll(
        &mut self,
        element: ElementId,
        node: incular_semantics::SemanticNodeId,
        action: &incular_semantics::SemanticAction,
    ) -> Option<bool> {
        use incular_semantics::SemanticAction as Action;
        if !matches!(
            action,
            Action::ScrollToOffset { .. }
                | Action::ScrollLeft
                | Action::ScrollRight
                | Action::ScrollUp
                | Action::ScrollDown
                | Action::ScrollForward
                | Action::ScrollBackward
        ) {
            return None;
        }
        let render = self.renders.get(self.render_id(element)?.0)?;
        let RenderKind::TwoDimensionalScrollView { config } = render.object.kind() else {
            return None;
        };
        let position = if self.viewport_semantic_panes.get(&element) == Some(&node) {
            0
        } else if self.semantic_ids.get(&element) == Some(&node) {
            1
        } else {
            return Some(false);
        };
        let (controller, axis, reverse, physics) = config.scroll_interactions()[position];
        if config.exclude_from_semantics
            || !self.viewport_lease_live(element, controller)
            || !self
                .semantics
                .node(node)
                .is_some_and(|node| node.actions.contains(&action.kind()))
        {
            return Some(false);
        }
        let changed = match action {
            Action::ScrollToOffset { x, y } if x.is_finite() && y.is_finite() => controller
                .jump_to(match axis {
                    Axis::Horizontal => *x as f32,
                    Axis::Vertical => *y as f32,
                }),
            Action::ScrollToOffset { .. } => false,
            _ => {
                let (forward, _) = super::semantics::semantic_scroll_directions(axis, reverse);
                let offset = controller.offset();
                let (min, max) = (controller.min_offset(), controller.max_offset());
                let logical_forward =
                    matches!(action, Action::ScrollForward) || action.kind() == forward;
                if !physics.should_accept_user_offset(offset, min, max)
                    || (logical_forward && offset >= max)
                    || (!logical_forward && offset <= min)
                {
                    return Some(false);
                }
                let step = 0.8 * controller.viewport_extent();
                controller
                    .apply_physics(physics, if logical_forward { step } else { -step })
                    .consumed
                    != 0.
            }
        };
        if changed {
            self.diagnostics.scroll_events += 1;
        }
        Some(changed)
    }

    pub fn semantic_scroll(&mut self, id: ElementId, forward: bool) -> bool {
        let Some(render) = self.render_id(id) else {
            return false;
        };
        let (controller, reverse, physics) = match self
            .render_live(render, "retained render must remain live")
            .object
            .kind()
        {
            RenderKind::Scroll {
                controller,
                reverse,
                physics,
                ..
            } => (controller.clone(), *reverse, *physics),
            RenderKind::SliverViewport { config } => {
                (config.controller.clone(), config.reverse, config.physics)
            }
            RenderKind::ListWheelScrollView { config } => {
                let (controller, _) = config.scroll_interaction();
                (controller.clone(), false, controller.attached_physics())
            }
            _ => return false,
        };
        let page_extent = physics
            .snap_extent(controller.viewport_extent())
            .unwrap_or_else(|| controller.viewport_extent());
        let mut delta = if forward { page_extent } else { -page_extent };
        if reverse {
            delta = -delta;
        }
        let changed = controller.apply_physics(physics, delta).consumed != 0.;
        if changed {
            self.diagnostics.scroll_events += 1;
        }
        changed
    }
    /// Handles overlay scrollbar hit testing and capture for a mouse. A
    /// thumb drag maps directly to the same controller used by wheel input;
    /// a track click pages one viewport toward the pointer.
    pub fn scrollbar_pointer(&mut self, phase: incular_core::PointerPhase, point: Offset) -> bool {
        self.scrollbar_pointer_with_kind(phase, point, crate::raw_input::PointerDeviceKind::Mouse)
    }

    /// [`Self::scrollbar_pointer`] for a pointer of `kind`: touch and
    /// trackpad presses hit within `_kMinInteractiveSize` of the thumb, and
    /// only a hovering mouse reveals a faded scrollbar (Flutter's
    /// `hitTestInteractive` and `hitTestOnlyThumbInteractive`).
    pub fn scrollbar_pointer_with_kind(
        &mut self,
        phase: incular_core::PointerPhase,
        point: Offset,
        kind: crate::raw_input::PointerDeviceKind,
    ) -> bool {
        use incular_core::PointerPhase;
        let hit = if matches!(phase, PointerPhase::Down | PointerPhase::Move)
            && (!self.tracked.raw_scrollbars.is_empty() || !self.tracked.scroll_views.is_empty())
        {
            self.pointer_hit_test(point)
        } else {
            PointerHitTest::default()
        };
        let explicit = if self.tracked.raw_scrollbars.is_empty()
            && self.input.explicit_scrollbar_press.is_none()
            && self.input.explicit_scrollbar_hover.is_none()
        {
            false
        } else {
            self.explicit_scrollbar_pointer_with_hit(
                phase,
                point,
                kind,
                &hit,
                true,
                incular_core::time::now(),
            )
        };
        if explicit && phase != PointerPhase::Exit {
            return true;
        }
        self.automatic_scrollbar_pointer_with_hit(phase, point, kind, &hit) || explicit
    }

    /// Handles automatic scroll-view scrollbars after ordinary gesture routing.
    #[doc(hidden)]
    pub fn automatic_scrollbar_pointer_with_kind(
        &mut self,
        phase: incular_core::PointerPhase,
        point: Offset,
        kind: crate::raw_input::PointerDeviceKind,
    ) -> bool {
        use incular_core::PointerPhase;
        let hit = if matches!(phase, PointerPhase::Down | PointerPhase::Move)
            && !self.tracked.scroll_views.is_empty()
        {
            self.pointer_hit_test(point)
        } else {
            PointerHitTest::default()
        };
        self.automatic_scrollbar_pointer_with_hit(phase, point, kind, &hit)
    }

    /// Handles an automatic scrollbar using the pointer's live paint-order hit.
    #[doc(hidden)]
    pub fn automatic_scrollbar_pointer_with_hit(
        &mut self,
        phase: incular_core::PointerPhase,
        point: Offset,
        kind: crate::raw_input::PointerDeviceKind,
        hit: &PointerHitTest,
    ) -> bool {
        use crate::raw_input::PointerDeviceKind;
        match phase {
            incular_core::PointerPhase::Enter => false,
            incular_core::PointerPhase::Down => {
                let Some(render) = self.scrollbar_at(point, kind, false, hit) else {
                    return false;
                };
                let (controller, geometry) = self
                    .scrollbar_local_geometry(render)
                    .expect("scrollbar render");
                let point = self
                    .scrollbar_local_point(render, point)
                    .expect("invertible scrollbar");
                let on_thumb = match kind {
                    PointerDeviceKind::Touch | PointerDeviceKind::Trackpad => {
                        scrollbar_rect_contains(
                            super::painting::scrollbar_min_interactive_rect(
                                geometry.thumb,
                                geometry.thumb,
                            ),
                            point,
                        )
                    }
                    _ => scrollbar_rect_contains(geometry.thumb, point),
                };
                let (thumb_start, thumb_extent, along) = geometry.main_axis(point);
                if on_thumb {
                    let grab = along - thumb_start;
                    // One owned bracket per thumb press: take ownership
                    // (starting from idle or taking over open) here, move
                    // with plain jumps, close on release or cancellation.
                    // Track clicks stay unbracketed programmatic pages.
                    self.input.scrollbar_drag = Some(ScrollbarDrag {
                        render,
                        activity: controller.start_owned_activity(ActivityOrigin::Scrollbar),
                        grab_offset: grab.clamp(0., thumb_extent),
                        motion: crate::advanced_scrolling::raw_scrollbar::ThumbDragMotion::new(
                            along,
                            controller
                                .offset()
                                .clamp(geometry.min_scroll_extent, geometry.max_scroll_extent),
                            f64::from(geometry.max_scroll_extent)
                                - f64::from(geometry.min_scroll_extent),
                            geometry.thumb_travel,
                        ),
                    });
                    let scroll = self.scroll_state_live_mut(render);
                    scroll.dragging = true;
                    // handleThumbPress / handleThumbPressStart: hold the
                    // scrollbar in view for the whole drag.
                    scroll.fade.queue(ScrollbarFadeCommand::CancelTimer);
                    scroll.fade.queue(ScrollbarFadeCommand::Forward);
                } else {
                    // The accepted track press drives one page. Like the
                    // explicit painter, use ScrollAction's 80% animated page.
                    let toward_start = along < thumb_start;
                    let direction = if toward_start != geometry.reverse {
                        -1.
                    } else {
                        1.
                    };
                    animate_scrollbar_track_page(&controller, direction);
                }
                self.mark_render_paint(render);
                true
            }
            incular_core::PointerPhase::Move => {
                if let Some(drag) = &self.input.scrollbar_drag {
                    let render = drag.render;
                    let motion = drag.motion;
                    // Policy can change between hover/press and a later
                    // packet, before the next fade tick retires the thumb.
                    let geometry = self
                        .scrollbar_local_geometry(render)
                        .filter(|(_, geometry)| geometry.visible);
                    let local_point = geometry
                        .as_ref()
                        .and_then(|_| self.scrollbar_local_point(render, point));
                    let (Some((controller, geometry)), Some(point)) = (geometry, local_point)
                    else {
                        self.finish_automatic_scrollbar_drag();
                        return false;
                    };
                    let (_, _, along) = geometry.main_axis(point);
                    let Some(offset) = motion.target(
                        along,
                        geometry.reverse,
                        f64::from(geometry.max_scroll_extent)
                            - f64::from(geometry.min_scroll_extent),
                        geometry.thumb_travel,
                        controller.offset(),
                    ) else {
                        return true;
                    };
                    let offset =
                        offset.clamp(geometry.min_scroll_extent, geometry.max_scroll_extent);
                    if controller.jump_to(offset) {
                        if let Some(drag) = self.input.scrollbar_drag.as_mut() {
                            drag.motion.last_pointer = along;
                        }
                        self.diagnostics.scroll_events += 1;
                    }
                    self.mark_render_paint(render);
                    return true;
                }
                let hovered = self.scrollbar_at(point, kind, true, hit);
                let mut changed = false;
                for render in self.scroll_view_renders() {
                    let is_hovered = hovered == Some(render);
                    let Some(was_hovered) = self
                        .renders
                        .get(render.0)
                        .and_then(RenderNode::scroll_state)
                        .map(|scroll| scroll.hovered)
                    else {
                        continue;
                    };
                    if !was_hovered && !is_hovered {
                        continue;
                    }
                    let controller = self
                        .scrollbar_local_geometry(render)
                        .map(|(controller, _)| controller);
                    let scroll = self.scroll_state_live_mut(render);
                    if let Some(controller) = controller {
                        // Observe any scroll end that happened before this
                        // hover, even if no frame separated the two events.
                        scroll.record_scroll_activity_for_fade(
                            controller.offset(),
                            controller.current_activity_id().is_some(),
                        );
                    }
                    scroll.hovered = is_hovered;
                    if is_hovered {
                        // A later scroll can arm the timer under a stationary
                        // cursor. Every genuine hover sample cancels it.
                        scroll.fade.queue(ScrollbarFadeCommand::Forward);
                        scroll.fade.queue(ScrollbarFadeCommand::CancelTimer);
                    } else {
                        scroll.fade.queue(ScrollbarFadeCommand::StartTimer);
                    }
                    if was_hovered != is_hovered {
                        self.mark_render_paint(render);
                        changed = true;
                    }
                }
                changed || hovered.is_some()
            }
            incular_core::PointerPhase::Up | incular_core::PointerPhase::Cancel => {
                let visible = self.input.scrollbar_drag.as_ref().is_some_and(|drag| {
                    self.scrollbar_local_geometry(drag.render)
                        .is_some_and(|(_, geometry)| geometry.visible)
                });
                self.finish_automatic_scrollbar_drag() && visible
            }
            incular_core::PointerPhase::Exit => {
                let mut changed = false;
                for render in self.scroll_view_renders() {
                    let node = self.render_live_mut(render, "retained render must remain live");
                    let Some(scroll) = node.scroll_state_mut() else {
                        continue;
                    };
                    if scroll.hovered {
                        scroll.hovered = false;
                        // handleHoverExit.
                        scroll.fade.queue(ScrollbarFadeCommand::StartTimer);
                        self.mark_render_paint(render);
                        changed = true;
                    }
                }
                changed
            }
        }
    }
    fn finish_automatic_scrollbar_drag(&mut self) -> bool {
        let Some(drag) = self.input.scrollbar_drag.take() else {
            return false;
        };
        // Close only this press's activity. A stale token stays silent
        // instead of ending a newer activity or a replacement controller.
        drag.activity.finish();
        if let Some(scroll) = self
            .renders
            .get_mut(drag.render.0)
            .and_then(RenderNode::scroll_state_mut)
        {
            scroll.dragging = false;
            scroll.fade.queue(ScrollbarFadeCommand::StartTimer);
            self.mark_render_paint(drag.render);
        }
        true
    }

    /// Steps every scroll view's overlay-scrollbar fade to `now`, the way
    /// Flutter's `RawScrollbarState` reacts to scroll notifications: moving
    /// content reveals the scrollbar and holds it, and `timeToFade` after
    /// the content stops it fades out unless the thumb is being dragged. An
    /// always-visible thumb (`thumbVisibility`) fades in and stays.
    ///
    /// Returns whether a fade or timer is still pending, so the runtime
    /// knows work remains even if it cannot schedule a timed wake.
    pub fn pump_scrollbar_fades(&mut self, now: Instant) -> bool {
        let (animating, deadline) = self.pump_scrollbar_fade_demand(now);
        animating || deadline.is_some()
    }

    /// Advances scrollbar fades and returns immediate frame demand and the
    /// first timer deadline separately, so an idle host can sleep.
    #[doc(hidden)]
    pub fn pump_scrollbar_fade_demand(&mut self, now: Instant) -> (bool, Option<Instant>) {
        let mut animating = false;
        let mut deadline = None;
        let mut merge_demand = |(live, due): (bool, Option<Instant>)| {
            animating |= live;
            deadline = deadline.into_iter().chain(due).min();
        };
        let explicit = self
            .tracked
            .raw_scrollbars
            .iter()
            .filter_map(|element| {
                let render = self.render_id(*element)?;
                let node = self.renders.get(render.0)?;
                (!node.parked).then_some((render, node.size))
            })
            .collect::<Vec<_>>();
        for (render, size) in explicit {
            let state = self.raw_scrollbar_state_live_mut(render);
            if let Some(scrollbar) = state.scrollbar.as_mut() {
                scrollbar.tick(now);
                merge_demand(scrollbar.fade_frame_demand());
                let geometry = Some(scrollbar.geometry(size));
                if state.geometry != geometry {
                    state.geometry = geometry;
                    self.mark_render_paint(render);
                }
            }
        }
        for render in self.scroll_view_renders() {
            if self.renders.get(render.0).is_some_and(|node| node.parked) {
                continue;
            }
            let Some((controller, geometry)) = self.scrollbar_local_geometry(render) else {
                continue;
            };
            if !geometry.visible
                && self
                    .input
                    .scrollbar_drag
                    .as_ref()
                    .is_some_and(|drag| drag.render == render)
            {
                // Hiding a desktop decorator removes its input ownership,
                // even when the scroll viewport remains mounted.
                self.finish_automatic_scrollbar_drag();
            }
            let offset = controller.offset();
            let active = controller.current_activity_id().is_some();
            let scrollable = controller.max_offset() > 0.;
            let show = controller.scrollbar_thumb_visibility();
            let node = self.render_live_mut(render, "retained render must remain live");
            let Some(scroll) = node.scroll_state_mut() else {
                continue;
            };
            if !geometry.visible {
                // An opted-out or unusable automatic scrollbar must not
                // keep the window animating after scrolling has settled.
                scroll.last_offset = Some(offset);
                scroll.was_active = false;
                scroll.hovered = false;
                if scroll.fade.reset_hidden() {
                    self.mark_render_paint(render);
                }
                continue;
            }
            scroll.record_scroll_activity_for_fade(offset, active);
            let before = scroll.fade.opacity();
            scroll.fade.advance(now, show, scrollable);
            merge_demand(scroll.fade.frame_demand());
            if scroll.fade.opacity() != before {
                self.mark_render_paint(render);
            }
        }
        (animating, deadline)
    }
    #[must_use]
    pub fn scrollbar_diagnostics(&self) -> Vec<ScrollbarGeometry> {
        self.renders
            .iter()
            .filter_map(|(raw, _)| {
                self.scrollbar_controller_and_geometry(RenderObjectId(raw))
                    .map(|(_, geometry)| geometry)
            })
            .collect()
    }
    #[must_use]
    pub fn scrollbar_drag_diagnostics(&self) -> ScrollbarDragDiagnostics {
        let Some(drag) = &self.input.scrollbar_drag else {
            return ScrollbarDragDiagnostics::default();
        };
        let Some((controller, geometry)) = self.scrollbar_controller_and_geometry(drag.render)
        else {
            return ScrollbarDragDiagnostics::default();
        };
        ScrollbarDragDiagnostics {
            active: true,
            grab_offset: drag.grab_offset,
            track_extent: match geometry.axis {
                incular_config::Axis::Vertical => geometry.track.size.height,
                incular_config::Axis::Horizontal => geometry.track.size.width,
            },
            thumb_extent: geometry.main_axis(Offset::ZERO).1,
            thumb_travel: geometry.thumb_travel,
            thumb_top: geometry.main_axis(Offset::ZERO).0,
            scroll_offset: controller.offset(),
        }
    }
}

fn raw_for_shared_drag(
    event: PointerEvent,
    device: u64,
    kind: crate::raw_input::PointerDeviceKind,
    buttons: u32,
    synthesized: bool,
) -> crate::raw_input::RawPointerEvent {
    // The legacy retained ingress does not carry buttons. A zero mask
    // there means an implicit primary contact rather than a chord change.
    let buttons = if buttons == 0 {
        incular_core::PRIMARY_POINTER_BUTTON
    } else {
        buttons
    };
    crate::raw_input::RawPointerEvent {
        synthesized,
        ..crate::raw_input::RawPointerEvent::new(
            event.pointer,
            device,
            kind,
            buttons,
            event.position,
            event.phase,
            event.time,
        )
    }
}

/// A recognizer claim gathered while routing one pointer event.
enum PendingAccept {
    SharedDrag(GestureArenaMember),
    Pointer(GestureArenaMember, GestureAction),
    /// The scale passed slop or an accepted scale is claiming new contacts.
    Scale(ElementId, Option<incular_gestures::ScaleUpdateDetails>),
}

/// Feeds one wheel sample to an innermost-first viewport chain. Each viewport
/// takes the remaining delta on its own axis; what it cannot consume at a
/// boundary passes outward to the next viewport on that axis. Returns the
/// total physical distance consumed.
fn apply_wheel_to_viewports(
    viewports: &[(ScrollController, Axis, bool, ScrollPhysics)],
    delta: Offset,
) -> f32 {
    let mut remaining = delta;
    let mut consumed = 0.;
    for (controller, axis, reverse, physics) in viewports {
        let physical = scroll_delta_for_axis(*axis, remaining);
        if physical == 0. {
            continue;
        }
        let logical = if *reverse { -physical } else { physical };
        let result = controller.apply_pointer_scroll(*physics, logical);
        let physical_consumed = if *reverse {
            -result.consumed
        } else {
            result.consumed
        };
        consumed += physical_consumed.abs();
        let unconsumed = if *reverse {
            -result.unconsumed
        } else {
            result.unconsumed
        };
        match axis {
            Axis::Horizontal => remaining.x = unconsumed,
            Axis::Vertical => remaining.y = unconsumed,
        }
        if remaining.x == 0. && remaining.y == 0. {
            break;
        }
    }
    consumed
}

impl ForcePressMember {
    /// Routes one event to the recognizer and returns its arena decision.
    fn observe(&mut self, event: crate::raw_input::RawPointerEvent) -> GestureDecision {
        incular_gestures::GestureRecognizer::observe_raw(&mut self.recognizer, event)
    }
}

/// The raw event a force-press member sees: the native sample (its
/// pressure) and the position in the detector's local coordinates.
fn force_press_event(
    event: PointerEvent,
    device: u64,
    kind: crate::raw_input::PointerDeviceKind,
    buttons: u32,
    sample: incular_core::PointerSampleMetadata,
    local: Option<CoreTransform>,
) -> crate::raw_input::RawPointerEvent {
    let mut raw = crate::raw_input::RawPointerEvent::new(
        event.pointer,
        device,
        kind,
        buttons,
        event.position,
        event.phase,
        event.time,
    )
    .with_sample(sample);
    if let Some(local) = local {
        raw.local_position = local.transform_point(event.position);
    }
    raw
}

fn mouse_wheel_event(point: Offset, delta: Offset) -> crate::raw_input::RawPointerEvent {
    crate::raw_input::RawPointerEvent::scroll(
        0,
        0,
        crate::raw_input::PointerDeviceKind::Mouse,
        point,
        delta,
        incular_core::time::now(),
    )
}
