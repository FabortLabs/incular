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

/// A mounted viewport's next programmatic drive.
#[doc(hidden)]
pub enum ScrollDriveRequest {
    Offset(ScrollAnimation),
    Simulation(Box<dyn incular_animation::Simulation>),
}

pub(crate) struct PendingScrollAnimation {
    pub(crate) motion: ScrollDriveRequest,
    pub(crate) completion: Option<ScrollAnimationSignal>,
}
