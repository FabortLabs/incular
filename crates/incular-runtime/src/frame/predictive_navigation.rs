//! A platform swipe follows one mounted route branch in the owning view.

use std::rc::Rc;

use incular_navigation::{Navigator, PopResult, RoutePresentation};
use incular_widgets::{
    BackGestureEvent, BackGestureNotification as Notification, NavigationBackButtonDispatcher,
    WidgetsAppController,
    internal::{ElementId, dispatch_mounted_pop_route, run_mounted_back_callback},
};

use super::Runtime;

enum MountedPopRoute {
    Animated(Rc<Navigator>),
    Named(Rc<WidgetsAppController>),
    Guarded(Rc<NavigationBackButtonDispatcher>),
}

impl MountedPopRoute {
    fn can_pop(&self) -> bool {
        match self {
            Self::Animated(navigator) => navigator.can_pop(),
            Self::Named(controller) => controller.can_pop(),
            Self::Guarded(dispatcher) => dispatcher.has_blocking_pop_guard(),
        }
    }

    fn can_handle_host_back(&self) -> bool {
        self.can_pop()
            || matches!(self, Self::Animated(navigator) if navigator.current_page_blocks_pop())
    }

    fn dispatch(self) -> bool {
        match self {
            Self::Animated(navigator) => navigator.handle_mounted_pop_route(),
            Self::Named(controller) => controller.dispatch_back(),
            Self::Guarded(dispatcher) => dispatcher.dispatch_back().handled,
        }
    }
}

struct Follower {
    mount: ElementId,
    navigator: Rc<Navigator>,
    input_epoch: u64,
}

#[derive(Default)]
pub(super) struct MountedBackGesture {
    follower: Option<Follower>,
}

impl MountedBackGesture {
    pub(super) fn cancel(&mut self) -> bool {
        let Some(follower) = self.follower.take() else {
            return false;
        };
        run_mounted_back_callback(Notification::Cancel, || {
            follower.navigator.handle_cancel_back_gesture();
        });
        true
    }
}

impl Drop for MountedBackGesture {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Runtime {
    fn mounted_pop_routes(&self) -> Vec<(ElementId, MountedPopRoute)> {
        self.tree.active_pop_scopes(|value| {
            if value.is::<Navigator>() {
                value.clone().downcast().ok().map(MountedPopRoute::Animated)
            } else if value.is::<WidgetsAppController>() {
                value.clone().downcast().ok().map(MountedPopRoute::Named)
            } else if value
                .downcast_ref::<NavigationBackButtonDispatcher>()
                .is_some_and(NavigationBackButtonDispatcher::is_current_mounted_route)
            {
                value.clone().downcast().ok().map(MountedPopRoute::Guarded)
            } else {
                None
            }
        })
    }

    /// Whether the mounted view is responsible for the next Back gesture.
    /// A PopScope veto still consumes Back even though it cannot retire a
    /// route. Offstage and foreign-window stacks do not grant ownership.
    #[must_use]
    pub fn framework_handles_back(&self) -> bool {
        self.tree
            .has_dismissible_transient(incular_widgets::TransientDismissReason::Escape)
            || self
                .mounted_pop_routes()
                .into_iter()
                .any(|(_, route)| route.can_handle_host_back())
    }

    pub(super) fn dispatch_mounted_back_button(&self) -> bool {
        dispatch_mounted_pop_route(
            self.mounted_pop_routes()
                .into_iter()
                .map(|(_, route)| move || route.dispatch()),
        )
    }

    pub(super) fn dismiss_mounted_modal_on_escape(&self) -> bool {
        let nearest = self
            .mounted_pop_routes()
            .into_iter()
            .find_map(|(_, scope)| {
                let MountedPopRoute::Animated(navigator) = scope else {
                    return None;
                };
                let route = navigator.current()?;
                let dismissible = match &route.presentation {
                    RoutePresentation::Modal { barrier }
                    | RoutePresentation::Popup {
                        barrier: Some(barrier),
                        ..
                    } => barrier.dismissible,
                    RoutePresentation::Overlay { entries } => {
                        entries
                            .iter()
                            .rev()
                            .find_map(|entry| entry.barrier.as_ref())?
                            .dismissible
                    }
                    _ => return None,
                };
                Some((navigator, dismissible))
            });
        let Some((navigator, true)) = nearest else {
            return false;
        };
        matches!(
            navigator.maybe_pop(),
            PopResult::Popped(_) | PopResult::HandledLocally | PopResult::Blocked
        )
    }

    pub(super) fn handle_mounted_predictive_back(&mut self, event: BackGestureEvent) -> bool {
        if let BackGestureEvent::Start(start) = event {
            self.frame_requested |= self.predictive_navigation.cancel();
            if start.is_button_event() {
                return false;
            }
            let Some((mount, MountedPopRoute::Animated(navigator))) = self
                .mounted_pop_routes()
                .into_iter()
                .find(|(_, route)| route.can_pop())
            else {
                return false;
            };
            // A child that can consume Back owns it even if it has no
            // interactive transition or a pop guard vetoes its gesture.
            let input_epoch = navigator.input_epoch();
            let followed = run_mounted_back_callback(Notification::Start, || {
                navigator.pop_gesture_enabled()
                    && navigator.handle_start_back_gesture(1. - start.progress)
            });
            let Some(followed) = followed else {
                run_mounted_back_callback(Notification::Cancel, || {
                    navigator.handle_cancel_back_gesture();
                });
                return false;
            };
            if followed {
                self.predictive_navigation.follower = Some(Follower {
                    mount,
                    navigator,
                    input_epoch,
                });
            }
            return followed;
        }

        let Some(follower) = &self.predictive_navigation.follower else {
            return false;
        };
        if follower.navigator.input_epoch() != follower.input_epoch
            || !self
                .tree
                .is_active_pop_scope(follower.mount, &*follower.navigator)
        {
            self.frame_requested |= self.predictive_navigation.cancel();
            return false;
        }
        match event {
            BackGestureEvent::Update(event) => {
                run_mounted_back_callback(Notification::Update, || {
                    follower
                        .navigator
                        .handle_update_back_gesture_progress(1. - event.progress);
                });
            }
            BackGestureEvent::Commit => {
                let follower = self.predictive_navigation.follower.take().unwrap();
                run_mounted_back_callback(Notification::Commit, || {
                    follower.navigator.handle_commit_back_gesture();
                });
            }
            BackGestureEvent::Cancel => {
                self.predictive_navigation.cancel();
            }
            BackGestureEvent::Start(_) => unreachable!(),
        }
        true
    }
}
