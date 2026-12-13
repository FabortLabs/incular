//! Direction-specific factory types for RawGestureDetector. Recognition
//! is owned by the ordinary pointer state machine, not by semantics.

use crate::{
    DragAxis, GestureAction, GestureCallbacks, GestureDecision, GestureRecognizer,
    GestureRecognizerSemantics, PointerEvent, PointerLocalTransform, RawPointerEvent,
};

use super::PointerGestureRecognizer;

macro_rules! drag_recognizer {
    ($name:ident, $axis:ident, $down:ident, $start:ident, $update:ident, $end:ident, $cancel:ident) => {
        #[doc = concat!("A dedicated ", stringify!($axis), " drag recognizer for a raw gesture factory.")]
        pub struct $name(PointerGestureRecognizer);

        impl Default for $name {
            fn default() -> Self {
                Self::new(GestureCallbacks::default())
            }
        }

        impl $name {
            /// Uses only this recognizer's drag phases and device settings.
            #[must_use]
            pub fn new(callbacks: GestureCallbacks) -> Self {
                Self(PointerGestureRecognizer::new(Self::axis_callbacks(callbacks)))
            }

            /// Updates the installed callbacks without replacing the recognizer.
            pub fn set_callbacks(&mut self, callbacks: GestureCallbacks) {
                self.0.set_callbacks(Self::axis_callbacks(callbacks));
            }

            fn axis_callbacks(callbacks: GestureCallbacks) -> GestureCallbacks {
                GestureCallbacks {
                    $down: callbacks.$down,
                    $start: callbacks.$start,
                    $update: callbacks.$update,
                    $end: callbacks.$end,
                    $cancel: callbacks.$cancel,
                    supported_devices: callbacks.supported_devices,
                    drag_start_behavior: callbacks.drag_start_behavior,
                    only_accept_drag_on_threshold: callbacks.only_accept_drag_on_threshold,
                    ..Default::default()
                }
            }
        }

        impl GestureRecognizer for $name {
            fn observe(&mut self, event: PointerEvent) -> GestureDecision {
                self.0.observe(event)
            }

            fn observe_raw(&mut self, event: RawPointerEvent) -> GestureDecision {
                let decision = self.0.observe_raw(event);
                if event.phase == incular_core::PointerPhase::Down
                    && !matches!(decision, GestureDecision::Reject | GestureDecision::Cancelled)
                {
                    // Flutter's DragStartDetails only has a source timestamp
                    // when a movement preceded recognition.
                    self.0.drag.pending_time = None;
                }
                decision
            }

            fn uses_raw_hit_transform(&self) -> bool {
                true
            }

            fn set_raw_hit_transform(&mut self, pointer: u64, mapping: Option<PointerLocalTransform>) {
                // A rejected second contact must not replace the retained
                // hit mapping of the contact this recognizer already owns.
                if self.0.down.is_some_and(|down| down.pointer != pointer) {
                    return;
                }
                mapping
                    .unwrap_or(PointerLocalTransform::Affine(incular_core::Transform::IDENTITY))
                    .configure_recognizer(&mut self.0);
            }

            fn can_win_uncontested(&self, pointer: u64) -> bool {
                self.0.down.is_some_and(|down| down.pointer == pointer)
                    && self.0.can_accept_on_press()
                    && !self.0.pan_started
                    && !self.0.drag_rejected
            }

            fn dispatch(&mut self, action: GestureAction) {
                let action = match action {
                    GestureAction::ArenaAccepted { pointer } => {
                        // A sole raw drag wins after the packet has reached
                        // other contenders, just as a mounted drag does.
                        let Some(down) = self.0.down.filter(|down| down.pointer == pointer) else {
                            return;
                        };
                        let start = if let Some(time) = self.0.drag.pending_time {
                            self.0.accept_drag_after_competitors_leave(&PointerEvent {
                                phase: incular_core::PointerPhase::Move,
                                time,
                                position: self.0.drag.last_position,
                                ..down
                            })
                        } else {
                            self.0.accept_on_press()
                        };
                        let Some(start) = start else { return };
                        start
                    }
                    action => action,
                };
                self.0.dispatch(action);
                if let Some(update) = self.0.take_start_update() {
                    self.0.dispatch(update);
                }
            }

            fn cancel(&mut self) {
                self.0.cancel();
                self.0.down = None;
                self.0.down_buttons = None;
            }

            fn cancel_pointer(&mut self, pointer: u64) {
                if self.0.down.is_some_and(|down| down.pointer == pointer) {
                    self.cancel();
                }
            }

            fn reject_pointer(&mut self, pointer: u64) {
                self.cancel_pointer(pointer);
            }

            fn enable_platform_view_claims(&mut self) {
                self.0.callbacks.$down.get_or_insert_with(|| std::rc::Rc::new(|_| {}));
            }

            fn gesture_semantics(&self) -> Option<GestureRecognizerSemantics<'_>> {
                Some(GestureRecognizerSemantics::Drag(DragAxis::$axis, &self.0.callbacks))
            }

            fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
                self
            }
        }
    };
}

drag_recognizer!(
    HorizontalDragGestureRecognizer,
    Horizontal,
    on_horizontal_drag_down,
    on_horizontal_drag_start,
    on_horizontal_drag_update,
    on_horizontal_drag_end,
    on_horizontal_drag_cancel
);
drag_recognizer!(
    VerticalDragGestureRecognizer,
    Vertical,
    on_vertical_drag_down,
    on_vertical_drag_start,
    on_vertical_drag_update,
    on_vertical_drag_end,
    on_vertical_drag_cancel
);
drag_recognizer!(
    PanGestureRecognizer,
    Pan,
    on_pan_down,
    on_pan_start,
    on_pan_update,
    on_pan_end,
    on_pan_cancel
);
