//! Direction-specific factory types for RawGestureDetector. Recognition
//! is owned by the ordinary pointer state machine, not by semantics.

use crate::{
    DragAxis, GestureAction, GestureCallbacks, GestureDecision, GestureRecognizer,
    GestureRecognizerSemantics, PointerEvent, RawPointerEvent,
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
                    ..Default::default()
                }
            }
        }

        impl GestureRecognizer for $name {
            fn observe(&mut self, event: PointerEvent) -> GestureDecision {
                self.0.observe(event)
            }

            fn observe_raw(&mut self, event: RawPointerEvent) -> GestureDecision {
                self.0.observe_raw(event)
            }

            fn dispatch(&mut self, action: GestureAction) {
                self.0.dispatch(action);
            }

            fn cancel(&mut self) {
                self.0.cancel();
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
