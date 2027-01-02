//! One physical cursor, one explicitly owned lock. Never infer acquisition
//! from an async request or manufacture relative motion from cursor positions.
use incular_platform::{NativeRequestId, PlatformOperationResult};
use std::sync::Arc;
use winit::window::WindowId;

/// Outcome of a backend's begin operation. Pending means native confirmation
/// (or rejection) will arrive through the supplied sink.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeMouseLookStart {
    Acquired,
    Pending,
}

/// Native, window-scoped notifications. Backends must check the actual lock
/// before emitting Motion; the host also checks the session and ownership.
#[derive(Clone, Debug)]
pub enum NativeMouseLookEvent {
    Acquired,
    Rejected,
    Lost,
    Motion { delta_x: f64, delta_y: f64 },
}

pub type NativeMouseLookSink = Arc<dyn Fn(NativeMouseLookEvent) + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LockPhase {
    Pending,
    Active,
    /// Winit accepts a grab on this backend, but provides no confirmation
    /// seam. Preserve its old grab command; never emit mouse-look deltas.
    Unverified,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Session {
    pub window: WindowId,
    pub generation: u64,
    pub request: Option<NativeRequestId>,
    pub phase: LockPhase,
}

#[derive(Default)]
pub(crate) struct MouseLook {
    pub session: Option<Session>,
    generation: u64,
}

impl MouseLook {
    pub(crate) fn begin(
        &mut self,
        window: WindowId,
        request: Option<NativeRequestId>,
    ) -> Option<u64> {
        if self.session.is_some() {
            return None;
        }
        self.generation = self.generation.checked_add(1)?;
        self.session = Some(Session {
            window,
            generation: self.generation,
            request,
            phase: LockPhase::Pending,
        });
        Some(self.generation)
    }

    pub(crate) fn matches(&self, window: WindowId, generation: u64) -> bool {
        self.session
            .is_some_and(|s| s.window == window && s.generation == generation)
    }

    pub(crate) fn settle(&mut self, phase: LockPhase) -> Option<NativeRequestId> {
        let session = self.session.as_mut()?;
        session.phase = phase;
        session.request.take()
    }

    pub(crate) fn active(&self, window: WindowId) -> bool {
        self.session
            .is_some_and(|s| s.window == window && s.phase == LockPhase::Active)
    }

    pub(crate) fn take(&mut self, window: WindowId) -> Option<Session> {
        self.session.filter(|s| s.window == window)?;
        self.session.take()
    }
}

/// Synchronous native release result, when a facade owns the lock.
pub type NativeMouseLookEnd = PlatformOperationResult;

#[cfg(test)]
#[path = "../tests/unit/mouse_look.rs"]
mod tests;
