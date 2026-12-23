//! Android Back ownership and predictive Back stage decoding, as
//! `IncularActivity` reports them through JNI.

use incular_android::back_bridge::{self, ActivityLifecycle, BackOwnership};
use incular_core::Offset;
use incular_platform::{AppLifecycleState, BackGestureEvent, PredictiveBackEvent, SwipeEdge};

#[test]
fn root_releases_android_back_again_after_the_in_app_stack_empties() {
    let mut state = BackOwnership::default();
    assert_eq!(
        state.on_activity_lifecycle(0),
        Some(AppLifecycleState::Resumed)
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
        Some(AppLifecycleState::Resumed)
    );
    assert_eq!(state.update(true), Some(true));
    state.await_activity_lifecycle();
    assert_eq!(state.update(true), None);
    assert_eq!(
        state.on_activity_lifecycle(0),
        Some(AppLifecycleState::Resumed)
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
        Some(AppLifecycleState::Resumed)
    );
    assert_eq!(state.update(false), None);
    assert_eq!(state.update(true), Some(true));
    assert_eq!(state.update(false), Some(false));

    // Inactive and stopped states do not detach the platform callback.
    for (raw, lifecycle) in [
        (1, AppLifecycleState::Inactive),
        (2, AppLifecycleState::Paused),
    ] {
        assert_eq!(state.on_activity_lifecycle(raw), Some(lifecycle));
        assert_eq!(state.update(true), Some(true));
        assert_eq!(state.update(false), Some(false));
    }

    // Destruction resets readiness before a queued frame can sample it.
    assert_eq!(
        state.on_activity_lifecycle(3),
        Some(AppLifecycleState::Detached)
    );
    assert_eq!(state.update(true), None);
    assert_eq!(state.update(false), None);
    assert_eq!(
        state.on_activity_lifecycle(0),
        Some(AppLifecycleState::Resumed)
    );
    assert_eq!(state.update(false), None, "do not replay detached choices");
}

#[test]
fn back_registration_follows_committed_route_ownership_only_while_attached() {
    use incular_config::Constraints;
    use incular_core::Size;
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
            runtime.handle_app_lifecycle(event);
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
        let event = PredictiveBackEvent::new(Some(Offset::new(20., 100.)), 0.4, SwipeEdge::Right);
        assert_eq!(
            back_bridge::gesture(phase, 60., 300., 0.4, 1, 3.),
            Some(expected(event))
        );
    }
    assert_eq!(
        back_bridge::gesture(2, 0., 0., 0., 0, 1.),
        Some(BackGestureEvent::Commit)
    );
    assert_eq!(
        back_bridge::gesture(3, 0., 0., 0., 0, 1.),
        Some(BackGestureEvent::Cancel)
    );
    assert_eq!(back_bridge::gesture(4, 0., 0., 0., 0, 1.), None);
}

/// The table in Flutter's `LifecycleChannel.sendState`.
#[test]
fn only_a_resumed_activity_depends_on_its_windows_focus() {
    use AppLifecycleState::{Detached, Inactive, Paused, Resumed};

    let mut lifecycle = ActivityLifecycle::default();
    assert_eq!(lifecycle.on_window_focus(false), None, "no activity yet");
    assert_eq!(lifecycle.on_activity(Resumed), Inactive);
    assert_eq!(lifecycle.on_window_focus(true), Some(Resumed));
    assert_eq!(lifecycle.on_window_focus(false), Some(Inactive));
    for state in [Inactive, Paused, Detached] {
        assert_eq!(lifecycle.on_activity(state), state);
        assert_eq!(lifecycle.on_window_focus(true), Some(state));
        assert_eq!(lifecycle.on_window_focus(false), Some(state));
    }
}
