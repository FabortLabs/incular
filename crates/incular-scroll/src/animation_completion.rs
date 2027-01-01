//! Completion of one driven scroll request, independent of later requests.

use std::{
    cell::RefCell,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};

use crate::controller::ScrollAnimation;

#[derive(Debug)]
struct State {
    remaining: usize,
    waker: Option<Waker>,
}

/// Resolves when one driven scroll animation stops, including when another
/// activity interrupts it. Like Flutter's scroll future, completion does
/// not imply the target was reached.
#[derive(Debug)]
#[must_use = "await the completion to observe when this scroll request ends"]
pub struct ScrollAnimationCompletion(Option<Rc<RefCell<State>>>);

impl ScrollAnimationCompletion {
    /// A request that completed immediately, with no driven animation.
    pub const fn ready() -> Self {
        Self(None)
    }

    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.0
            .as_ref()
            .is_none_or(|state| state.borrow().remaining == 0)
    }

    pub(crate) fn pending() -> (Self, ScrollAnimationSignal) {
        let state = Rc::new(RefCell::new(State {
            remaining: 1,
            waker: None,
        }));
        (Self(Some(state.clone())), ScrollAnimationSignal(state))
    }
}

impl Future for ScrollAnimationCompletion {
    type Output = ();

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        let Some(state) = &self.0 else {
            return Poll::Ready(());
        };
        let mut state = state.borrow_mut();
        if state.remaining == 0 {
            return Poll::Ready(());
        }
        if state
            .waker
            .as_ref()
            .is_none_or(|old| !old.will_wake(context.waker()))
        {
            state.waker = Some(context.waker().clone());
        }
        Poll::Pending
    }
}

/// Owned by one pending position request and then by its driver. A shared
/// request finishes once all its position drivers finish or are replaced.
#[doc(hidden)]
pub struct ScrollAnimationSignal(Rc<RefCell<State>>);

impl ScrollAnimationSignal {
    pub(crate) fn fork(&self) -> Self {
        let mut state = self.0.borrow_mut();
        state.remaining = state
            .remaining
            .checked_add(1)
            .expect("too many scroll animation drivers");
        Self(self.0.clone())
    }
}

impl Drop for ScrollAnimationSignal {
    fn drop(&mut self) {
        let waker = {
            let mut state = self.0.borrow_mut();
            state.remaining -= 1;
            if state.remaining == 0 {
                state.waker.take()
            } else {
                None
            }
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

/// A proposed absolute position from a driven simulation and the live bounds
/// against which it will be applied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollDriveSample {
    /// The mounted metrics just before this sample.
    pub metrics: crate::ScrollMetrics,
    /// The simulation's proposed absolute logical pixel offset.
    pub position: f32,
    /// The simulation's current velocity in logical pixels per second.
    pub velocity: f32,
    /// Whether the simulation is done, so this is its last sample.
    pub finished: bool,
}

/// How a driven scroll should apply the proposed position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScrollDriveMove {
    /// Try this absolute position and continue if the bounds allow it.
    Continue(f32),
    /// Try this absolute position, then end the activity.
    FinishAt(f32),
    /// End without applying the proposed move.
    Stop,
}

pub(crate) type ScrollDriveMoveCallback = Box<dyn Fn(ScrollDriveSample) -> ScrollDriveMove>;

/// A mounted viewport's next programmatic drive.
#[doc(hidden)]
pub enum ScrollDriveRequest {
    Offset(ScrollAnimation),
    Simulation {
        simulation: Box<dyn incular_animation::Simulation>,
        move_to: Option<ScrollDriveMoveCallback>,
        /// Goes straight to the destination under reduced motion, for a
        /// drive whose destination is known.
        land: Option<Box<dyn FnOnce()>>,
    },
}

pub(crate) struct PendingScrollAnimation {
    pub(crate) motion: ScrollDriveRequest,
    pub(crate) completion: Option<ScrollAnimationSignal>,
}
