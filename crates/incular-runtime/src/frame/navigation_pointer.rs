use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

use super::{PacketContactKey, PointerHitTest, PointerPhase, RawPointerEvent, Runtime};
use crate::route_outlet::RouteInputFence;

#[derive(Default)]
pub(super) struct NavigationPointerState {
    active: HashMap<PacketContactKey, ScopedPress>,
    suppressed: HashSet<PacketContactKey>,
}

struct ScopedPress {
    fences: Vec<Rc<RouteInputFence>>,
    last: RawPointerEvent,
}

impl Runtime {
    pub(crate) fn cancel_stale_navigation_presses(&mut self) {
        let mut cancellations = Vec::new();
        self.navigation_pointers.active.retain(|&key, press| {
            if press.fences.iter().all(|fence| fence.is_current()) {
                return true;
            }
            cancellations.push((key, press.last));
            false
        });
        for (key, previous) in cancellations {
            self.navigation_pointers.suppressed.insert(key);
            let mut cancel = RawPointerEvent::new(
                previous.pointer,
                previous.device,
                previous.kind,
                0,
                previous.position,
                PointerPhase::Cancel,
                self.input_now(),
            );
            cancel.synthesized = true;
            // Send the real cancellation through widget routes, gestures,
            // and single-contact controls. Do not re-enter this checkpoint.
            let _ = self.route_pointer_input(cancel, true, false);
        }
    }

    pub(super) fn navigation_suppresses(&mut self, event: RawPointerEvent) -> bool {
        let key = (event.device, event.pointer);
        if !self.navigation_pointers.suppressed.contains(&key) {
            return false;
        }
        if ends_contact(event) {
            self.navigation_pointers.suppressed.remove(&key);
        }
        true
    }

    pub(super) fn begin_navigation_press(
        &mut self,
        event: RawPointerEvent,
        hit: &PointerHitTest,
    ) -> bool {
        let fences: Vec<_> = self
            .tree
            .pointer_hit_metadata::<RouteInputFence>(hit)
            .collect();
        if fences.is_empty() {
            return true;
        }
        let key = (event.device, event.pointer);
        if fences.iter().any(|fence| !fence.is_current()) {
            self.navigation_pointers.suppressed.insert(key);
            return false;
        }
        self.navigation_pointers
            .active
            .entry(key)
            .or_insert(ScopedPress {
                fences,
                last: event,
            });
        true
    }

    pub(super) fn advance_navigation_press(&mut self, event: RawPointerEvent) {
        let key = (event.device, event.pointer);
        if ends_contact(event) {
            self.navigation_pointers.active.remove(&key);
        } else if let Some(press) = self.navigation_pointers.active.get_mut(&key) {
            press.last = event;
        }
    }
}

fn ends_contact(event: RawPointerEvent) -> bool {
    event.phase == PointerPhase::Cancel || event.phase == PointerPhase::Up && event.buttons == 0
}
