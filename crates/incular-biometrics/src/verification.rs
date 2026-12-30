//! A check under way, seen from the app and from the system.

use crate::BiometricError;
use incular_platform::device::{DeviceFuture, DeviceReply};
use std::{
    fmt,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, PoisonError},
    task::{Context, Poll},
};

type Outcome = Result<Verified, BiometricError>;

/// The system recognized the user. Only [`verify`](crate::verify) returns one,
/// so a function that takes it cannot run without the check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verified(());

/// What closes the prompt when the app gives up.
enum Prompt {
    Open(Option<Box<dyn FnOnce() + Send>>),
    GivenUp,
}

type SharedPrompt = Arc<Mutex<Prompt>>;

/// Returns the last state. What it holds is dropped or called outside the
/// lock.
fn replace(prompt: &SharedPrompt, state: Prompt) -> Prompt {
    std::mem::replace(
        &mut *prompt.lock().unwrap_or_else(PoisonError::into_inner),
        state,
    )
}

/// The answer to [`verify`](crate::verify), once awaited. The prompt opens
/// with the call. Dropping this closes it, except for Android's own
/// screen-lock page before Android 11.
#[must_use = "the user is verified only when this is awaited and returns `Ok`"]
pub struct Verification {
    answer: DeviceFuture<Outcome>,
    prompt: SharedPrompt,
}

impl Verification {
    pub(crate) fn channel() -> (VerifyReply, Self) {
        let (reply, answer) = DeviceFuture::channel();
        let prompt = Arc::new(Mutex::new(Prompt::Open(None)));
        (
            VerifyReply {
                reply,
                prompt: prompt.clone(),
            },
            Self { answer, prompt },
        )
    }

    pub(crate) fn failed(error: BiometricError) -> Self {
        let (reply, answer) = Self::channel();
        reply.send(Err(error));
        answer
    }
}

impl Future for Verification {
    type Output = Outcome;

    /// # Panics
    ///
    /// When polled again after it returned the answer.
    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.answer)
            .poll(context)
            .map(|answer| answer.unwrap_or_else(|error| Err(error.into())))
    }
}

impl Drop for Verification {
    fn drop(&mut self) {
        if let Prompt::Open(Some(close)) = replace(&self.prompt, Prompt::GivenUp) {
            close();
        }
    }
}

impl fmt::Debug for Verification {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Verification")
    }
}

/// Where the system, or a [`fake`](crate::fake), sends the outcome of a check.
/// Dropping it unsent fails the check.
pub struct VerifyReply {
    reply: DeviceReply<Outcome>,
    prompt: SharedPrompt,
}

impl VerifyReply {
    pub fn send(self, result: Result<(), BiometricError>) {
        // The prompt has closed by itself.
        replace(&self.prompt, Prompt::Open(None));
        self.reply.send(Ok(result.map(|()| Verified(()))));
    }

    /// Runs `close` when the app gives up the check, or now if it has already.
    pub fn on_cancel(&self, close: impl FnOnce() + Send + 'static) {
        let mut prompt = self.prompt.lock().unwrap_or_else(PoisonError::into_inner);
        if let Prompt::Open(last) = &mut *prompt {
            *last = Some(Box::new(close));
        } else {
            drop(prompt);
            close();
        }
    }
}

impl fmt::Debug for VerifyReply {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("VerifyReply")
    }
}
