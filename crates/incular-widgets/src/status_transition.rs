//! Flutter's status-driven transition builder.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_animation::{AnimationStatus, DoubleAnimation};
use incular_core::reactivity::{DependencySource, Subscription, TrackingGuard};

use crate::{BuildContext, Widget, tree::RetainedState};

type StatusBuilder = dyn for<'a> Fn(&BuildContext<'a>, AnimationStatus) -> Widget;

/// Rebuilds its subtree when an animation's status changes, not on each
/// intermediate animation value. The builder is the Rust counterpart to
/// overriding Flutter's `StatusTransitionWidget.build`.
#[derive(Clone)]
pub struct StatusTransitionWidget {
    animation: DoubleAnimation,
    builder: Rc<StatusBuilder>,
}

impl StatusTransitionWidget {
    #[must_use]
    pub fn new(
        animation: impl Into<DoubleAnimation>,
        builder: impl for<'a> Fn(&BuildContext<'a>, AnimationStatus) -> Widget + 'static,
    ) -> Self {
        Self {
            animation: animation.into(),
            builder: Rc::new(builder),
        }
    }

    #[must_use]
    pub fn animation(&self) -> &DoubleAnimation {
        &self.animation
    }
}

#[derive(Default)]
struct StatusTransitionState {
    status: Cell<AnimationStatus>,
    changes: DependencySource,
    attachment: RefCell<Option<(DoubleAnimation, Subscription)>>,
}

impl RetainedState for StatusTransitionState {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}

    fn dispose(&self) {
        self.attachment.borrow_mut().take();
    }
}

impl StatusTransitionState {
    fn follow(self: &Rc<Self>, animation: &DoubleAnimation) {
        if self
            .attachment
            .borrow()
            .as_ref()
            .is_some_and(|(current, _)| current == animation)
        {
            return;
        }
        self.attachment.borrow_mut().take();
        {
            // The controller's direct status getter shares value tracking.
            // Subscribe to the distinct status stream instead.
            let _ignore_animation_reads = TrackingGuard::untracked();
            self.status.set(animation.status());
        }
        let state = Rc::downgrade(self);
        let subscription = animation.observe_status(move |status| {
            if let Some(state) = state.upgrade()
                && state.status.replace(status) != status
            {
                state.changes.notify();
            }
        });
        self.attachment
            .replace(Some((animation.clone(), subscription)));
    }
}

impl From<StatusTransitionWidget> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: StatusTransitionWidget) -> Self {
        Widget::mount_scoped_builder(
            |_| StatusTransitionState::default(),
            move |state, context| {
                state.follow(&value.animation);
                state.changes.track();
                let child = (value.builder)(context, state.status.get());
                // Independently tick self-ticking animations without
                // binding their per-value frame revisions to this builder.
                value
                    .animation
                    .controllers()
                    .into_iter()
                    .fold(child, |child, controller| {
                        Widget::animation_ticker(controller, child)
                    })
            },
        )
    }
}
