//! Platform-neutral content-capture protection boundaries.
//!
//! Window privacy policy is deliberately expressed as normalized data here.
//! Native adapters decide whether the host can enforce it, while headless
//! embedders can use the in-memory backend to exercise the same state machine.

use crate::CapabilitySupport;
use incular_config::ContentSensitivity;
use std::sync::atomic::{AtomicBool, Ordering};

/// The notification of `NSNotificationCenter` with which the macOS shell says
/// that a window of the app now hides from captures, or no longer does. A
/// capture by the app itself has to leave such windows out.
pub const WINDOW_SHARING_CHANGED: &str = "dev.incular.window-sharing-changed";

static IS_APP_HIDDEN: AtomicBool = AtomicBool::new(false);

/// Says whether captures by the app itself must skip what it shows, where the
/// system captures it whatever its windows ask for: on iOS.
pub fn set_app_hidden_from_own_capture(is_hidden: bool) {
    IS_APP_HIDDEN.store(is_hidden, Ordering::Relaxed);
}

/// See [`set_app_hidden_from_own_capture`].
#[must_use]
pub fn is_app_hidden_from_own_capture() -> bool {
    IS_APP_HIDDEN.load(Ordering::Relaxed)
}

/// Whether a native backend can enforce content sensitivity for a window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ContentSensitivityCapability {
    /// The backend can apply all normalized sensitivity values.
    Supported,
    /// The backend hands the values to a system that may not follow them, and
    /// does not tell.
    Unknown,
    /// The backend has no capture-protection primitive for this window.
    #[default]
    Unsupported,
}

impl From<ContentSensitivityCapability> for CapabilitySupport {
    fn from(capability: ContentSensitivityCapability) -> Self {
        match capability {
            ContentSensitivityCapability::Supported => Self::Supported,
            ContentSensitivityCapability::Unknown => Self::Unknown,
            ContentSensitivityCapability::Unsupported => Self::Unsupported,
        }
    }
}

/// Why a content-sensitivity request was intentionally not applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContentSensitivityNoOpReason {
    /// The native backend does not expose capture-protection support.
    Unsupported,
    /// The requested value was already active.
    Unchanged,
    /// The system refused the change, so the earlier value is still active.
    Refused,
}

/// Result of applying a normalized content-sensitivity request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContentSensitivityOutcome {
    /// The backend accepted and made the requested value active.
    Applied { sensitivity: ContentSensitivity },
    /// The request was observed but did not change native state.
    NoOp {
        requested: ContentSensitivity,
        reason: ContentSensitivityNoOpReason,
    },
}

impl ContentSensitivityOutcome {
    /// Returns the request's normalized value regardless of whether native
    /// state changed.
    #[must_use]
    pub const fn requested(self) -> ContentSensitivity {
        match self {
            Self::Applied { sensitivity } => sensitivity,
            Self::NoOp { requested, .. } => requested,
        }
    }

    /// Returns whether the native backend did not change state.
    #[must_use]
    pub const fn is_noop(self) -> bool {
        matches!(self, Self::NoOp { .. })
    }
}

/// Native capability seam for applying window content sensitivity.
pub trait ContentSensitivityBackend {
    /// Reports support without touching native state.
    fn capability(&self) -> ContentSensitivityCapability;

    /// Applies one normalized request and reports an explicit no-op when the
    /// backend cannot enforce it or the value is already active.
    fn apply(&mut self, sensitivity: ContentSensitivity) -> ContentSensitivityOutcome;
}

/// Explicit unsupported backend used by platforms without a capture policy
/// primitive. Keeping this as a real backend makes unsupported behavior
/// observable and testable rather than silently dropping a command.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoopContentSensitivityBackend;

impl ContentSensitivityBackend for NoopContentSensitivityBackend {
    fn capability(&self) -> ContentSensitivityCapability {
        ContentSensitivityCapability::Unsupported
    }

    fn apply(&mut self, sensitivity: ContentSensitivity) -> ContentSensitivityOutcome {
        ContentSensitivityOutcome::NoOp {
            requested: sensitivity,
            reason: ContentSensitivityNoOpReason::Unsupported,
        }
    }
}

/// Backend for systems that show a window to captures, or don't.
///
/// Only [`ContentSensitivity::Sensitive`] hides it: these systems don't look
/// for private content themselves, which is what `AutoSensitive` asks for.
pub struct HidingContentSensitivityBackend<F> {
    capability: ContentSensitivityCapability,
    current: ContentSensitivity,
    set_hidden: F,
}

impl<F: FnMut(bool) -> bool> HidingContentSensitivityBackend<F> {
    /// `set_hidden` hides a window that captures show now, or shows it again,
    /// and returns whether the system did so.
    pub const fn new(capability: ContentSensitivityCapability, set_hidden: F) -> Self {
        Self {
            capability,
            current: ContentSensitivity::NotSensitive,
            set_hidden,
        }
    }
}

impl<F: FnMut(bool) -> bool> ContentSensitivityBackend for HidingContentSensitivityBackend<F> {
    fn capability(&self) -> ContentSensitivityCapability {
        self.capability
    }

    fn apply(&mut self, sensitivity: ContentSensitivity) -> ContentSensitivityOutcome {
        let no_op = |reason| ContentSensitivityOutcome::NoOp {
            requested: sensitivity,
            reason,
        };
        if self.current == sensitivity {
            return no_op(ContentSensitivityNoOpReason::Unchanged);
        }
        let hides = |sensitivity| sensitivity == ContentSensitivity::Sensitive;
        let is_hidden = hides(sensitivity);
        if is_hidden != hides(self.current) && !(self.set_hidden)(is_hidden) {
            return no_op(ContentSensitivityNoOpReason::Refused);
        }
        self.current = sensitivity;
        ContentSensitivityOutcome::Applied { sensitivity }
    }
}

/// Deterministic backend for headless hosts and platform-boundary tests.
///
/// A supported instance records every request and reports `Unchanged` for a
/// duplicate request, matching the coalescing expected at a native boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryContentSensitivityBackend {
    capability: ContentSensitivityCapability,
    current: ContentSensitivity,
    outcomes: Vec<ContentSensitivityOutcome>,
}

impl MemoryContentSensitivityBackend {
    /// Creates a backend with the requested capability and a neutral initial
    /// window policy.
    #[must_use]
    pub fn new(capability: ContentSensitivityCapability) -> Self {
        Self {
            capability,
            current: ContentSensitivity::NotSensitive,
            outcomes: Vec::new(),
        }
    }

    /// Creates a backend that accepts capture-protection requests.
    #[must_use]
    pub fn supported() -> Self {
        Self::new(ContentSensitivityCapability::Supported)
    }

    /// Creates a backend that reports every request as unsupported.
    #[must_use]
    pub fn unsupported() -> Self {
        Self::new(ContentSensitivityCapability::Unsupported)
    }

    /// Returns the most recently applied supported value.
    #[must_use]
    pub const fn current(&self) -> ContentSensitivity {
        self.current
    }

    /// Returns all outcomes in request order.
    #[must_use]
    pub fn outcomes(&self) -> &[ContentSensitivityOutcome] {
        &self.outcomes
    }

    /// Clears recorded outcomes without changing the simulated native value.
    pub fn clear_outcomes(&mut self) {
        self.outcomes.clear();
    }
}

impl Default for MemoryContentSensitivityBackend {
    fn default() -> Self {
        Self::supported()
    }
}

impl ContentSensitivityBackend for MemoryContentSensitivityBackend {
    fn capability(&self) -> ContentSensitivityCapability {
        self.capability
    }

    fn apply(&mut self, sensitivity: ContentSensitivity) -> ContentSensitivityOutcome {
        let outcome = match self.capability {
            ContentSensitivityCapability::Unsupported => ContentSensitivityOutcome::NoOp {
                requested: sensitivity,
                reason: ContentSensitivityNoOpReason::Unsupported,
            },
            _ if self.current == sensitivity => ContentSensitivityOutcome::NoOp {
                requested: sensitivity,
                reason: ContentSensitivityNoOpReason::Unchanged,
            },
            _ => {
                self.current = sensitivity;
                ContentSensitivityOutcome::Applied { sensitivity }
            }
        };
        self.outcomes.push(outcome);
        outcome
    }
}
