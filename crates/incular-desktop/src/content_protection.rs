//! Keeps windows out of screenshots and recordings. What a window opens, such
//! as a menu or a dialog, shows part of what it holds, so it hides with it.

use crate::DesktopHost;
use incular_config::ContentSensitivity;
use incular_platform::{
    ContentSensitivityBackend, ContentSensitivityNoOpReason, ContentSensitivityOutcome,
    PlatformOperationError, PlatformOperationErrorKind, PlatformOperationResult,
};
use winit::window::WindowId as NativeWindowId;

/// What one native window asks for, and what the system was told.
#[doc(hidden)]
pub struct ContentProtection {
    backend: Box<dyn ContentSensitivityBackend>,
    requested: ContentSensitivity,
    applied: ContentSensitivity,
}

impl ContentProtection {
    #[must_use]
    pub fn new(backend: Box<dyn ContentSensitivityBackend>) -> Self {
        Self {
            backend,
            requested: ContentSensitivity::NotSensitive,
            applied: ContentSensitivity::NotSensitive,
        }
    }

    #[must_use]
    pub const fn applied(&self) -> ContentSensitivity {
        self.applied
    }

    /// Takes what the window itself asks for, which [`Self::settle`] applies.
    pub const fn request(&mut self, sensitivity: ContentSensitivity) {
        self.requested = sensitivity;
    }

    /// Hides the window if it asked for that, or if its parent hides.
    pub fn settle(&mut self, parent: ContentSensitivity) -> PlatformOperationResult {
        let wanted = self.requested.max(parent);
        if wanted == self.applied {
            return Ok(());
        }
        let kind = match self.backend.apply(wanted) {
            ContentSensitivityOutcome::Applied { .. }
            | ContentSensitivityOutcome::NoOp {
                reason: ContentSensitivityNoOpReason::Unchanged,
                ..
            } => {
                self.applied = wanted;
                return Ok(());
            }
            ContentSensitivityOutcome::NoOp {
                reason: ContentSensitivityNoOpReason::Unsupported,
                ..
            } => {
                // Asking again won't help.
                self.requested = self.applied;
                PlatformOperationErrorKind::Unsupported
            }
            ContentSensitivityOutcome::NoOp {
                reason: ContentSensitivityNoOpReason::Refused,
                ..
            } => PlatformOperationErrorKind::RejectedByPlatform,
        };
        Err(PlatformOperationError::new(kind))
    }
}

impl DesktopHost {
    /// Applies what the window itself asks for.
    pub(crate) fn set_content_sensitivity(
        &mut self,
        window: NativeWindowId,
        sensitivity: ContentSensitivity,
    ) -> PlatformOperationResult {
        if let Some(state) = self.windows.get_mut(&window) {
            state.protection.request(sensitivity);
        }
        self.settle_content_protection(window)
    }

    /// Brings a window and all that it opened in line with its parent.
    pub(crate) fn settle_content_protection(
        &mut self,
        window: NativeWindowId,
    ) -> PlatformOperationResult {
        let parent = self
            .windows
            .get(&window)
            .and_then(|state| self.windows.get(&state.ownership.parent()?))
            .map_or(ContentSensitivity::NotSensitive, |parent| {
                parent.protection.applied
            });
        let Some(state) = self.windows.get_mut(&window) else {
            return Ok(());
        };
        let before = state.protection.applied;
        state.protection.settle(parent)?;
        let applied = state.protection.applied;
        if applied == before {
            return Ok(());
        }
        let mut result = Ok(());
        for transient in self.transient_windows.values_mut() {
            if self.native_ids.get(&transient.owner()) == Some(&window) {
                result = result.and(transient.protection.settle(applied));
            }
        }
        let children: Vec<_> = self
            .windows
            .iter()
            .filter(|(_, state)| state.ownership.parent() == Some(window))
            .map(|(&id, _)| id)
            .collect();
        for child in children {
            result = result.and(self.settle_content_protection(child));
        }
        result
    }
}
