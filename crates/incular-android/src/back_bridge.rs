//! Android Back stage decoding and edge-triggered Activity registration.

use incular_platform::{BackGestureEvent, PlatformLifecycle, PredictiveBackEvent};

#[derive(Default)]
pub(super) struct BackOwnership {
    activity_ready: bool,
    registered: bool,
}

impl BackOwnership {
    /// A newly attached Activity has not reached a lifecycle notification
    /// and owns no callback. Detached updates also reset to this state.
    pub(super) fn await_activity_lifecycle(&mut self) {
        *self = Self::default();
    }

    /// Decodes the lifecycle sent by IncularActivity. A stopped Activity
    /// is still attached. Detaching only resets the native Back bridge;
    /// the application's retained runtime can outlive this Activity.
    pub(super) fn on_activity_lifecycle(&mut self, state: i32) -> Option<PlatformLifecycle> {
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
    pub(super) fn update(&mut self, handles: bool) -> Option<bool> {
        if !self.activity_ready || self.registered == handles {
            return None;
        }
        self.registered = handles;
        Some(handles)
    }
}

pub(super) fn gesture(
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

#[cfg(test)]
mod tests {
    use incular_core::Offset;
    use incular_platform::SwipeEdge;

    use super::*;

    #[test]
    fn root_releases_android_back_again_after_the_in_app_stack_empties() {
        let mut state = BackOwnership::default();
        assert_eq!(
            state.on_activity_lifecycle(0),
            Some(PlatformLifecycle::Active)
        );
        assert_eq!(
            [false, false, true, true, false, false].map(|value| state.update(value)),
            [None, None, Some(true), None, Some(false), None]
        );
    }

    #[test]
    fn recreated_activity_receives_the_unchanged_child_ownership_once() {
        let mut state = BackOwnership::default();
        assert_eq!(
            state.on_activity_lifecycle(0),
            Some(PlatformLifecycle::Active)
        );
        assert_eq!(state.update(true), Some(true));
        state.await_activity_lifecycle();
        assert_eq!(state.update(true), None);
        assert_eq!(
            state.on_activity_lifecycle(0),
            Some(PlatformLifecycle::Active)
        );
        assert_eq!(state.update(true), Some(true));
        assert_eq!(state.update(true), None);
        assert_eq!(state.update(false), Some(false));
    }

    #[test]
    fn lifecycle_readiness_suppresses_startup_and_detached_updates() {
        let mut state = BackOwnership::default();
        assert_eq!(state.on_activity_lifecycle(99), None);
        assert_eq!(state.update(true), None);
        assert_eq!(state.update(false), None);

        // Resume accepts both transitions with no speculative initial release.
        assert_eq!(
            state.on_activity_lifecycle(0),
            Some(PlatformLifecycle::Active)
        );
        assert_eq!(state.update(false), None);
        assert_eq!(state.update(true), Some(true));
        assert_eq!(state.update(false), Some(false));

        // Inactive and stopped states do not detach the platform callback.
        for (raw, lifecycle) in [
            (1, PlatformLifecycle::Inactive),
            (2, PlatformLifecycle::Suspended),
        ] {
            assert_eq!(state.on_activity_lifecycle(raw), Some(lifecycle));
            assert_eq!(state.update(true), Some(true));
            assert_eq!(state.update(false), Some(false));
        }

        // Destruction resets readiness before a queued frame can sample it.
        assert_eq!(state.on_activity_lifecycle(3), None);
        assert_eq!(state.update(true), None);
        assert_eq!(state.update(false), None);
        assert_eq!(
            state.on_activity_lifecycle(0),
            Some(PlatformLifecycle::Active)
        );
        assert_eq!(state.update(false), None, "do not replay detached choices");
    }

    #[test]
    fn back_registration_follows_committed_route_ownership_only_while_attached() {
        use incular_config::Constraints;
        use incular_core::Size;
        use incular_platform::PlatformEvent;
        use incular_runtime::Runtime;
        use incular_widgets::{PopScope, SizedBox, WidgetsApp};

        let guard = PopScope::new(SizedBox::expand()).can_pop(true);
        let current = guard.controller();
        let mut runtime = Runtime::new(WidgetsApp::new(guard).into()).unwrap();
        let mut bridge = BackOwnership::default();
        let bounds = Constraints::tight(Size::new(320., 240.));

        let after_frame = |runtime: &mut Runtime, bridge: &mut BackOwnership| {
            runtime.run_frame(bounds).unwrap();
            let handles = runtime.framework_handles_back();
            (handles, bridge.update(handles))
        };
        let change_lifecycle = |runtime: &mut Runtime, bridge: &mut BackOwnership, state| {
            if let Some(event) = bridge.on_activity_lifecycle(state) {
                let _ = runtime.handle_platform_event(PlatformEvent::Lifecycle(event));
            }
        };

        current.set_can_pop(false);
        assert_eq!(after_frame(&mut runtime, &mut bridge), (true, None));
        current.set_can_pop(true);
        assert_eq!(after_frame(&mut runtime, &mut bridge), (false, None));
        for state in [0, 1] {
            change_lifecycle(&mut runtime, &mut bridge, state);
            assert_eq!(after_frame(&mut runtime, &mut bridge), (false, None));
            current.set_can_pop(false);
            assert_eq!(after_frame(&mut runtime, &mut bridge), (true, Some(true)));
            assert_eq!(after_frame(&mut runtime, &mut bridge), (true, None));
            current.set_can_pop(true);
            assert_eq!(after_frame(&mut runtime, &mut bridge), (false, Some(false)));
        }

        change_lifecycle(&mut runtime, &mut bridge, 3);
        current.set_can_pop(false);
        assert_eq!(after_frame(&mut runtime, &mut bridge), (true, None));
        current.set_can_pop(true);
        assert_eq!(after_frame(&mut runtime, &mut bridge), (false, None));
        current.set_can_pop(false);
        assert_eq!(after_frame(&mut runtime, &mut bridge), (true, None));

        change_lifecycle(&mut runtime, &mut bridge, 0);
        assert_eq!(after_frame(&mut runtime, &mut bridge), (true, Some(true)));
        assert_eq!(after_frame(&mut runtime, &mut bridge), (true, None));
    }

    #[test]
    fn native_phases_preserve_progress_edge_and_logical_coordinates() {
        for (phase, expected) in [
            (0, BackGestureEvent::Start as fn(_) -> _),
            (1, BackGestureEvent::Update as fn(_) -> _),
        ] {
            let event =
                PredictiveBackEvent::new(Some(Offset::new(20., 100.)), 0.4, SwipeEdge::Right);
            assert_eq!(gesture(phase, 60., 300., 0.4, 1, 3.), Some(expected(event)));
        }
        assert_eq!(
            gesture(2, 0., 0., 0., 0, 1.),
            Some(BackGestureEvent::Commit)
        );
        assert_eq!(
            gesture(3, 0., 0., 0., 0, 1.),
            Some(BackGestureEvent::Cancel)
        );
        assert_eq!(gesture(4, 0., 0., 0., 0, 1.), None);
    }
}
