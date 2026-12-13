use std::{
    cell::RefCell,
    future::poll_fn,
    rc::{Rc, Weak},
    task::{Poll, Waker},
};

use crate::navigator::{deliver_isolated, resume_isolated};

type Waiter = RefCell<Option<Waker>>;

struct ResultState<T> {
    completed: bool,
    value: Option<T>,
    waiters: Vec<Weak<Waiter>>,
}

/// A typed one-shot result shared by a route and its caller.
///
/// Clones refer to the same completion and the same value. The value can
/// only be taken once, either synchronously or by an async waiter.
pub struct RouteResult<T> {
    state: Rc<RefCell<ResultState<T>>>,
}

impl<T> Clone for RouteResult<T> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
        }
    }
}

impl<T> Default for RouteResult<T> {
    fn default() -> Self {
        Self {
            state: Rc::new(RefCell::new(ResultState {
                completed: false,
                value: None,
                waiters: Vec::new(),
            })),
        }
    }
}

impl<T> RouteResult<T> {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn has_no_consumer(&self) -> bool {
        Rc::strong_count(&self.state) == 1
    }

    /// Completes the result once, even after a caller takes the value.
    pub fn complete(&self, value: T) -> Result<(), T> {
        let waiters = {
            let mut state = self.state.borrow_mut();
            if state.completed {
                return Err(value);
            }
            state.completed = true;
            state.value = Some(value);
            std::mem::take(&mut state.waiters)
        };
        let mut pending = None;
        for waiter in waiters.into_iter().filter_map(|waiter| waiter.upgrade()) {
            let waker = waiter.borrow_mut().take();
            if let Some(waker) = waker {
                deliver_isolated(&mut pending, move || waker.wake());
            }
        }
        resume_isolated(pending);
        Ok(())
    }

    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.state.borrow().completed
    }

    #[must_use]
    pub fn take(&self) -> Option<T> {
        self.state.borrow_mut().value.take()
    }

    /// Waits for completion and takes the value. Returns None if another
    /// consumer already took it. Dropping a pending wait drops its waker.
    pub async fn wait(&self) -> Option<T> {
        let waiter = Rc::new(Waiter::default());
        let mut registered = false;
        poll_fn(|context| {
            // A foreign waker can run code from clone and drop. Do not
            // hold a channel borrow while calling either operation.
            let latest = context.waker().clone();
            {
                let mut state = self.state.borrow_mut();
                if state.completed {
                    return Poll::Ready(state.value.take());
                }
                if !registered {
                    state.waiters.retain(|waiter| waiter.strong_count() != 0);
                    state.waiters.push(Rc::downgrade(&waiter));
                    registered = true;
                }
            }
            let retired = waiter.borrow_mut().replace(latest);
            drop(retired);
            Poll::Pending
        })
        .await
    }
}
