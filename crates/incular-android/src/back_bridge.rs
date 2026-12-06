//! Android Back stage decoding and edge-triggered Activity registration.
//!
//! `IncularActivity` reports lifecycle states and predictive Back stages as
//! the integer codes decoded here, and registers its Back callback only when
//! [`BackOwnership::update`] reports a change. The decoding is
//! platform-independent so it is checked on every host.

use incular_platform::{BackGestureEvent, PlatformLifecycle, PredictiveBackEvent};

/// Whether the Activity can receive Back registration updates, and
/// whether its callback is currently registered.
#[derive(Debug, Default)]
pub struct BackOwnership {
    activity_ready: bool,
    registered: bool,
}

impl BackOwnership {
    /// A newly attached Activity has not reached a lifecycle notification
    /// and owns no callback. Detached updates also reset to this state.
    pub fn await_activity_lifecycle(&mut self) {
        *self = Self::default();
    }

    /// Decodes the lifecycle sent by IncularActivity. A stopped Activity
    /// is still attached. Detaching only resets the native Back bridge;
    /// the application's retained runtime can outlive this Activity.
    #[must_use = "a decoded lifecycle must reach the runtime"]
    pub fn on_activity_lifecycle(&mut self, state: i32) -> Option<PlatformLifecycle> {
        let lifecycle = match state {
            0 => PlatformLifecycle::Active,
            1 => PlatformLifecycle::Inactive,
            2 => PlatformLifecycle::Suspended,
            3 => {
                self.await_activity_lifecycle();
                return None;
            }
            _ => return None,
        };
        self.activity_ready = true;
        Some(lifecycle)
    }

    /// The native dispatcher is initially unclaimed. Do not send a
    /// speculative update before the Activity can receive it, or another
    /// removal while the callback is already absent.
    #[must_use = "a changed registration must reach the Activity"]
    pub fn update(&mut self, handles: bool) -> Option<bool> {
        if !self.activity_ready || self.registered == handles {
            return None;
        }
        self.registered = handles;
        Some(handles)
    }
}

/// Decodes a predictive Back stage reported by `IncularActivity`: 0 starts,
/// 1 updates, 2 commits and 3 cancels the gesture. Unknown stages are
/// ignored.
#[must_use]
pub fn gesture(
    phase: i32,
    x: f32,
    y: f32,
    progress: f32,
    edge: i32,
    density: f32,
) -> Option<BackGestureEvent> {
    let sample = || PredictiveBackEvent::from_android(x, y, progress, edge, density);
    match phase {
        0 => Some(BackGestureEvent::Start(sample())),
        1 => Some(BackGestureEvent::Update(sample())),
        2 => Some(BackGestureEvent::Commit),
        3 => Some(BackGestureEvent::Cancel),
        _ => None,
    }
}
