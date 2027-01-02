//! Native pen delivery for platforms where Winit reduces pens to mouse
//! events. The same NativePointerSample metadata is used by the existing
//! Winit touch enrichment hook (e.g. Win32).
use super::{pointer::PointerDeviceRegistry, winit_adapter::pointer_event_with_metadata};
use incular_core::{
    PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, PointerSampleMetadata,
    SECONDARY_POINTER_BUTTON,
};
use incular_platform::{NativePointerSample, PlatformEvent, PointerMetadata, WindowMetrics};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use winit::{dpi::PhysicalPosition, window::WindowId};

/// A change at the native tablet boundary, before portable contact routing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativePenChange {
    /// Explicit native tip/eraser press.
    Begin,
    /// Positioned sample, with an explicit native contact state.
    Sample,
    /// Native pen left the surface or proximity.
    Leave,
    /// Native input cancelled.
    Cancel,
    /// A pointer-capture loss after an ordinary release is not cancellation.
    LostCapture,
}

/// Data-only event queued on the host event loop, never delivered across
/// a DOM or AppKit callback directly into retained widget state. Its token is
/// a backend-local pen/session ID, not a native pointer or raw handle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativePenEvent {
    pub token: u64,
    pub position: PhysicalPosition<f64>,
    pub sample: NativePointerSample,
    pub change: NativePenChange,
}

/// A native facade registers only its own windows and only consumes events
/// it can reliably identify as pen events, instead of delivering mouse
/// aliases in parallel.
pub type NativePenSink = Arc<dyn Fn(WindowId, NativePenEvent) + Send + Sync>;

#[derive(Clone, Copy)]
struct Contact {
    id: u64,
    position: PhysicalPosition<f64>,
    kind: PointerDeviceKind,
    sample: PointerSampleMetadata,
    buttons: u32,
}

impl Contact {
    fn event(
        self,
        phase: PointerPhase,
        button: Option<u32>,
        metrics: WindowMetrics,
    ) -> PlatformEvent {
        pointer_event_with_metadata(
            PointerMetadata {
                pointer: self.id,
                device: self.id,
                kind: self.kind,
                buttons: self.buttons,
                button,
                phase,
                sample: self.sample,
            },
            self.position,
            metrics,
        )
    }

    fn end(mut self, metrics: WindowMetrics) -> [Option<PlatformEvent>; 2] {
        let down = self.buttons & PRIMARY_POINTER_BUTTON != 0;
        self.buttons = 0;
        [
            down.then(|| self.event(PointerPhase::Cancel, None, metrics)),
            Some(self.event(PointerPhase::Exit, None, metrics)),
        ]
    }
}

#[derive(Default)]
pub(crate) struct PenInputState {
    // No allocation for ordinary mouse/touch windows. Native IDs are
    // proximity/contact sessions, not persistent hand/device identities.
    contacts: HashMap<u64, Contact>,
    blocked: HashSet<u64>,
}

impl PenInputState {
    pub(crate) fn translate(
        &mut self,
        event: NativePenEvent,
        metrics: WindowMetrics,
        devices: &mut PointerDeviceRegistry,
    ) -> [Option<PlatformEvent>; 3] {
        let mut result = [None, None, None];
        let previous = self.contacts.get(&event.token).copied();
        if !matches!(
            event.change,
            NativePenChange::Sample | NativePenChange::Begin
        ) {
            if event.change == NativePenChange::LostCapture
                && previous.is_none_or(|old| old.buttons & PRIMARY_POINTER_BUTTON == 0)
            {
                return result;
            }
            self.blocked.remove(&event.token);
            if let Some(old) = self.contacts.remove(&event.token) {
                let [cancel, exit] = old.end(metrics);
                result[0] = cancel;
                result[1] = exit;
            }
            return result;
        }
        let Some(in_contact) = event.sample.in_contact else {
            return result;
        };
        if event.change == NativePenChange::Begin || !in_contact {
            self.blocked.remove(&event.token);
        } else if self.blocked.contains(&event.token) {
            return result;
        }
        if in_contact
            && event.change != NativePenChange::Begin
            && previous.is_none_or(|old| old.buttons & PRIMARY_POINTER_BUTTON == 0)
        {
            // A pen entering the canvas already held down is not a new
            // stroke. Never synthesize a press after focus cancellation.
            return result;
        }
        if !matches!(
            event.sample.kind,
            PointerDeviceKind::Stylus | PointerDeviceKind::InvertedStylus
        ) {
            return result;
        }
        let position = if event.position.x.is_finite() && event.position.y.is_finite() {
            event.position
        } else if !in_contact && let Some(old) = previous {
            // Never lose the terminal release because a driver supplied an
            // invalid final coordinate.
            old.position
        } else {
            return result;
        };
        let mut index = 0;
        let mut previous = previous;
        if let Some(old) = previous
            && old.kind != event.sample.kind
        {
            // Changing the active end of a pen is not motion of the old
            // stroke. End that kind first, including its hover identity.
            let [cancel, exit] = old.end(metrics);
            result[0] = cancel;
            result[1] = exit;
            index = 2;
            previous = None;
        }
        if previous.is_none()
            && !self.contacts.contains_key(&event.token)
            && self.contacts.len() >= 32
        {
            // Native pointers are normally 1-2 per window. Bound retained
            // hostile/synthetic IDs; never alias a different device.
            return result;
        }
        let mut buttons = if in_contact {
            PRIMARY_POINTER_BUTTON
        } else {
            0
        };
        if in_contact
            && event
                .sample
                .sample
                .stylus
                .is_some_and(|stylus| stylus.barrel_button)
        {
            buttons |= SECONDARY_POINTER_BUTTON;
        }
        let pressed = previous.is_some_and(|old| old.buttons & PRIMARY_POINTER_BUTTON != 0);
        let contact = Contact {
            id: previous.map_or_else(|| devices.allocate_native_pen_session(), |old| old.id),
            kind: event.sample.kind,
            position,
            sample: event.sample.sample,
            buttons,
        };
        let (phase, button) = match (pressed, in_contact) {
            (false, true) => (PointerPhase::Down, Some(PRIMARY_POINTER_BUTTON)),
            (true, false) => (PointerPhase::Up, Some(PRIMARY_POINTER_BUTTON)),
            _ => (PointerPhase::Move, None),
        };
        result[index] = Some(contact.event(phase, button, metrics));
        self.contacts.insert(event.token, contact);
        result
    }

    pub(crate) fn cancel(&mut self, metrics: WindowMetrics) -> Vec<PlatformEvent> {
        if self.blocked.len() + self.contacts.len() > 64 {
            self.blocked
                .retain(|token| self.contacts.contains_key(token));
        }
        self.blocked.extend(
            self.contacts
                .iter()
                .filter(|(_, contact)| contact.buttons & PRIMARY_POINTER_BUTTON != 0)
                .map(|(token, _)| *token),
        );
        self.contacts
            .drain()
            .flat_map(|(_, contact)| contact.end(metrics).into_iter().flatten())
            .collect()
    }
}

#[cfg(test)]
#[path = "../tests/unit/pen_input.rs"]
mod tests;
