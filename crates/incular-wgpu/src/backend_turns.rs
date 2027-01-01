//! Which backend an Android app draws with.
//!
//! Some phones have a Vulkan driver that finds a GPU and then fails to open
//! it, or keeps losing it. OpenGL ES often works there. Each backend gets an
//! instance of its own: a Vulkan surface takes the native window for itself,
//! so an instance with both could never present with OpenGL ES.

use std::sync::{Mutex, MutexGuard, PoisonError};
use wgpu::Backends;

/// The backends Android has, best first.
const ANDROID: [Backends; 2] = [Backends::VULKAN, Backends::GL];

/// Gives every backend a turn, and starts over once all of them failed: the
/// drivers were not the problem then, or it may have passed.
#[derive(Debug)]
struct BackendTurns {
    given_up: Backends,
}

impl BackendTurns {
    const fn new() -> Self {
        Self {
            given_up: Backends::empty(),
        }
    }

    /// The best of the `enabled` backends that did not fail; `None` when none
    /// of those Android has is enabled.
    fn current(&self, enabled: Backends) -> Option<Backends> {
        ANDROID
            .into_iter()
            .find(|&backend| enabled.contains(backend) && !self.given_up.contains(backend))
    }

    /// Passes the turn on. Returns whether another backend has it now;
    /// `false` ends the round.
    fn give_up(&mut self, enabled: Backends) -> bool {
        if let Some(failed) = self.current(enabled) {
            self.given_up |= failed;
        }
        let another = self.current(enabled).is_some();
        if !another {
            self.given_up = Backends::empty();
        }
        another
    }
}

/// Drivers belong to the system, so what is known of them holds for the
/// whole process.
fn turns() -> MutexGuard<'static, BackendTurns> {
    static TURNS: Mutex<BackendTurns> = Mutex::new(BackendTurns::new());
    TURNS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the backend is chosen here, and not by `wgpu` or the environment.
fn applies() -> bool {
    cfg!(target_os = "android")
        && std::env::var_os("WGPU_BACKEND").is_none()
        && std::env::var_os("WGPU_ADAPTER_NAME").is_none()
}

/// The only backend a new context may use; `None` leaves the choice open.
pub(crate) fn current() -> Option<Backends> {
    applies()
        .then(|| turns().current(wgpu::Instance::enabled_backend_features()))
        .flatten()
}

/// See [`crate::SharedGpuContext::give_up_backend`].
pub(crate) fn give_up() -> bool {
    applies() && turns().give_up(wgpu::Instance::enabled_backend_features())
}

#[cfg(test)]
#[path = "../tests/unit/backend_turns.rs"]
mod tests;
