//! What the device APIs share: their error, and how an answer travels from a
//! host to the caller.

use crate::permissions::Permission;
use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::{Context, Poll, Waker},
};

/// Why the device or its system could not do what the app asked.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum DeviceError {
    #[error("this platform does not support the operation")]
    Unsupported,
    /// The app's configuration lacks something the system needs first. An
    /// iPhone would end the app instead.
    #[error("the {permission} permission is not declared: add {add}")]
    NotDeclared {
        permission: Permission,
        /// What to add, and where.
        add: &'static str,
    },
    /// Browsers allow this only while they handle a click or a key press.
    #[error("the browser allows this only in response to the user")]
    NeedsUserGesture,
    /// The device has no such hardware, or the system does not answer now.
    #[error("the device or its system is not available now")]
    Unavailable,
    #[error("the application stopped before the system answered")]
    Stopped,
    #[error("the system reported an error: {message} ({code})")]
    Platform { code: i64, message: String },
}

enum State<T> {
    Waiting(Option<Waker>),
    Answered(Result<T, DeviceError>),
    Taken,
}

type Shared<T> = Arc<Mutex<State<T>>>;

/// No code runs under the lock that could leave the state half written.
fn lock<T>(shared: &Shared<T>) -> MutexGuard<'_, State<T>> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The answer to a device request. The request starts with the call that
/// returns this; dropping it only gives up the answer.
#[must_use = "the answer arrives when this is awaited"]
pub struct DeviceFuture<T>(Shared<T>);

impl<T> DeviceFuture<T> {
    /// A request and the way to answer it, for hosts.
    pub fn channel() -> (DeviceReply<T>, Self) {
        let shared = Arc::new(Mutex::new(State::Waiting(None)));
        (DeviceReply(shared.clone()), Self(shared))
    }
}

impl<T> Future for DeviceFuture<T> {
    type Output = Result<T, DeviceError>;

    /// # Panics
    ///
    /// When polled again after it returned the answer.
    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let mut state = lock(&self.0);
        match std::mem::replace(&mut *state, State::Taken) {
            State::Answered(result) => Poll::Ready(result),
            State::Waiting(_) => {
                *state = State::Waiting(Some(context.waker().clone()));
                Poll::Pending
            }
            State::Taken => panic!("a device request was polled after its answer"),
        }
    }
}

impl<T> std::fmt::Debug for DeviceFuture<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("DeviceFuture")
    }
}

/// Where a host sends the answer, from any thread. Dropping it unsent answers
/// [`DeviceError::Stopped`].
pub struct DeviceReply<T>(Shared<T>);

impl<T> DeviceReply<T> {
    pub fn send(self, result: Result<T, DeviceError>) {
        self.answer(result);
    }

    /// Whether the caller no longer waits.
    #[must_use]
    pub fn is_abandoned(&self) -> bool {
        Arc::strong_count(&self.0) == 1
    }

    fn answer(&self, result: Result<T, DeviceError>) {
        let mut state = lock(&self.0);
        if let State::Waiting(waker) = &mut *state {
            let waker = waker.take();
            *state = State::Answered(result);
            // The waker may poll at once.
            drop(state);
            if let Some(waker) = waker {
                waker.wake();
            }
        }
    }
}

impl<T> Drop for DeviceReply<T> {
    fn drop(&mut self) {
        // Does nothing after `send`.
        self.answer(Err(DeviceError::Stopped));
    }
}

impl<T> std::fmt::Debug for DeviceReply<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("DeviceReply")
    }
}
