//! Android Back stage decoding and edge-triggered Activity registration.

use incular_platform::{BackGestureEvent, PredictiveBackEvent};

#[derive(Default)]
pub(super) struct BackOwnership(Option<bool>);

impl BackOwnership {
    /// The Activity owns the callback registration; a replacement Activity
    /// has not received anything even if its Rust navigator is retained.
    pub(super) fn replace_activity(&mut self) {
        self.0 = None;
    }

    /// Publish the initial choice even if false, then only changed choices.
    pub(super) fn update(&mut self, handles: bool) -> Option<bool> {
        (self.0.replace(handles) != Some(handles)).then_some(handles)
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
            [false, false, true, true, false, false].map(|value| state.update(value)),
            [Some(false), None, Some(true), None, Some(false), None]
        );
    }

    #[test]
    fn recreated_activity_receives_the_unchanged_child_ownership_once() {
        let mut state = BackOwnership::default();
        assert_eq!(state.update(true), Some(true));
        state.replace_activity();
        assert_eq!(state.update(true), Some(true));
        assert_eq!(state.update(true), None);
        assert_eq!(state.update(false), Some(false));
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
