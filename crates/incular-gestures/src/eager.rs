//! An arena contender that accepts as soon as it receives a permitted down.

use std::rc::Rc;

use incular_core::PointerPhase;

use crate::{
    GestureAction, GestureDecision, GestureRecognizer, PointerDeviceKind, PointerEvent,
    RawPointerEvent,
};

/// Flutter's `EagerGestureRecognizer`. Useful for embedded views that
/// should receive a contact without waiting for movement or release.
#[derive(Clone, Default)]
pub struct EagerGestureRecognizer {
    supported_devices: Option<Vec<PointerDeviceKind>>,
    allowed_buttons_filter: Option<Rc<dyn Fn(u32) -> bool>>,
}

impl EagerGestureRecognizer {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Limits which devices may claim the gesture. An empty set allows none.
    #[must_use]
    pub fn supported_devices(
        mut self,
        devices: impl IntoIterator<Item = PointerDeviceKind>,
    ) -> Self {
        self.supported_devices = Some(devices.into_iter().collect());
        self
    }

    /// Filters the complete button mask on Down, not subsequent changes.
    #[must_use]
    pub fn allowed_buttons_filter(mut self, filter: impl Fn(u32) -> bool + 'static) -> Self {
        self.allowed_buttons_filter = Some(Rc::new(filter));
        self
    }
}

impl GestureRecognizer for EagerGestureRecognizer {
    fn observe(&mut self, event: PointerEvent) -> GestureDecision {
        self.observe_raw(event.into())
    }

    fn observe_raw(&mut self, event: RawPointerEvent) -> GestureDecision {
        if event.phase != PointerPhase::Down {
            return GestureDecision::Pending;
        }
        if self
            .supported_devices
            .as_ref()
            .is_some_and(|devices| !devices.contains(&event.kind))
            || self
                .allowed_buttons_filter
                .as_ref()
                .is_some_and(|allows| !allows(event.buttons))
        {
            return GestureDecision::Reject;
        }
        GestureDecision::Accept(GestureAction::ArenaAccepted {
            pointer: event.pointer,
        })
    }

    fn dispatch(&mut self, _: GestureAction) {}

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
