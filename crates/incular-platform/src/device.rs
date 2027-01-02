//! What the device APIs share.
//!
//! An app meets [`DeviceError`], [`DeviceFuture`] and [`DeviceEvents`]. The
//! rest is for those who write such an API:
//!
//! - [`DeviceHost`] takes the calls of an app to the code that answers them,
//!   and lets a test answer instead.
//! - [`on_ui_thread`], [`spawn`], [`spawn_blocking`] and [`sleep`] run that code where it
//!   has to run, from any thread and without a context.
//! - [`request_quit`] ends the application as the user would, and [`at_quit`]
//!   runs work when it ends that way.
//! - [`DeviceReply`], [`DeviceEventSender`] and [`DeviceEventHub`] bring its
//!   answers back.

mod events;
mod host;
pub mod visibility;
mod work;

pub use events::{DeviceEventHub, DeviceEventSender, DeviceEvents};
pub use host::{DeviceHost, FakeHost};
pub use work::{
    BackgroundWork, MaybeSend, UiWork, at_quit, install_background, install_quit,
    install_ui_thread, on_ui_thread, post_to_ui_thread, request_quit, run_at_quit, sleep, spawn,
    spawn_blocking,
};
pub(crate) use work::{SpawnedFuture, boxed};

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
    /// The user or an administrator refused the permission.
    /// [`open_settings`](crate::permissions::open_settings) is the way out
    /// when the prompt cannot open again.
    #[error("the {permission} permission was refused")]
    PermissionDenied {
        permission: Permission,
        /// Whether another call may show the prompt again.
        can_ask_again: bool,
    },
    /// Browsers allow this only while they handle a click or a key press.
    #[error("the browser allows this only in response to the user")]
    NeedsUserGesture,
    /// The device has no such hardware, or the system does not answer now.
    #[error("the device or its system is not available now")]
    Unavailable,
    /// Another app uses it, or an earlier call has not finished.
    #[error("the device is in use")]
    Busy,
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

    /// An answer that is known already.
    pub fn ready(result: Result<T, DeviceError>) -> Self {
        Self(Arc::new(Mutex::new(State::Answered(result))))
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
