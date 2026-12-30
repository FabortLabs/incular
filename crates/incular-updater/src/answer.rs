//! What a call returns, and where its answer comes from.

use crate::{Progress, UpdateError};
use incular_platform::device::{DeviceEventSender, DeviceEvents, DeviceFuture, DeviceReply};
use std::{
    fmt,
    future::Future,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
};

/// The answer to a request, once awaited. The request starts with the call;
/// dropping this only gives up the answer.
#[must_use = "the answer arrives when this is awaited"]
pub struct UpdateFuture<T>(DeviceFuture<Result<T, UpdateError>>);

impl<T> UpdateFuture<T> {
    pub(crate) fn channel() -> (UpdateReply<T>, Self) {
        let (reply, answer) = DeviceFuture::channel();
        (UpdateReply(reply), Self(answer))
    }
}

impl<T> Future for UpdateFuture<T> {
    type Output = Result<T, UpdateError>;

    /// # Panics
    ///
    /// When polled again after it returned the answer.
    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.0)
            .poll(context)
            .map(|answer| answer.unwrap_or_else(|error| Err(error.into())))
    }
}

impl<T> fmt::Debug for UpdateFuture<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("UpdateFuture")
    }
}

/// Where the system, or a [`fake`](crate::fake), sends the answer. Dropping it
/// unsent answers that the application stopped.
pub struct UpdateReply<T>(DeviceReply<Result<T, UpdateError>>);

impl<T> UpdateReply<T> {
    pub fn send(self, result: Result<T, UpdateError>) {
        self.0.send(Ok(result));
    }
}

impl<T> fmt::Debug for UpdateReply<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("UpdateReply")
    }
}

/// An [`Update::install`](crate::Update::install) under way. Awaiting it waits
/// for the end.
///
/// ```no_run
/// # async fn install(update: incular_updater::Update) -> Result<(), incular_updater::UpdateError> {
/// let mut installation = update.install();
/// while let Some(progress) = installation.progress().await {
///     println!("{:.0} %", progress.fraction() * 100.);
/// }
/// installation.await
/// # }
/// ```
#[must_use = "dropping this stops the download"]
pub struct Installation {
    answer: UpdateFuture<()>,
    progress: DeviceEvents<Progress>,
    dropped: Arc<AtomicBool>,
}

impl Installation {
    pub(crate) fn channel() -> (InstallReply, Self) {
        let (reply, answer) = UpdateFuture::channel();
        // Only the newest is worth showing.
        let (sender, progress) = DeviceEvents::channel(1);
        let dropped = Arc::new(AtomicBool::new(false));
        let reply = InstallReply {
            reply,
            progress: sender,
            dropped: dropped.clone(),
        };
        (
            reply,
            Self {
                answer,
                progress,
                dropped,
            },
        )
    }

    /// Waits until more has arrived. `None` once the installation has ended,
    /// well or badly: await it to know.
    pub async fn progress(&mut self) -> Option<Progress> {
        self.progress.try_next().await.ok().flatten()
    }
}

impl Future for Installation {
    type Output = Result<(), UpdateError>;

    /// # Panics
    ///
    /// When polled again after it returned the answer.
    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.answer).poll(context)
    }
}

impl Drop for Installation {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::Relaxed);
    }
}

impl fmt::Debug for Installation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Installation")
    }
}

/// Where the system, or a [`fake`](crate::fake), reports an installation.
pub struct InstallReply {
    reply: UpdateReply<()>,
    progress: DeviceEventSender<Progress>,
    dropped: Arc<AtomicBool>,
}

impl InstallReply {
    pub fn progress(&self, progress: Progress) {
        self.progress.send(progress);
    }

    /// Whether the app gave up. An installation then stops before it changes
    /// anything.
    #[must_use]
    pub fn is_abandoned(&self) -> bool {
        self.dropped.load(Ordering::Relaxed)
    }

    pub fn send(self, result: Result<(), UpdateError>) {
        self.reply.send(result);
    }
}

impl fmt::Debug for InstallReply {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("InstallReply")
    }
}
