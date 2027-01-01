//! Asks the store that the app came from to let the user rate it, without
//! leaving the app.

use crate::{
    CapabilitySupport,
    device::{DeviceError, DeviceFuture, DeviceHost, DeviceReply, FakeHost},
};
use std::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

/// What this system can do with reviews.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Capabilities {
    /// Whether [`request`] reaches a store.
    pub request: CapabilitySupport,
}

impl Capabilities {
    #[must_use]
    pub const fn new(request: CapabilitySupport) -> Self {
        Self { request }
    }
}

/// What this system can do with reviews. Everything is
/// [`Unknown`](CapabilitySupport::Unknown) before the application runs.
#[must_use]
pub fn capabilities() -> Capabilities {
    let answer = HOST.ask(|reply| StoreReviewRequest::Capabilities { reply });
    match pin!(answer).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(Ok(capabilities)) => capabilities,
        _ => Capabilities::default(),
    }
}

/// Asks the store to show its review prompt.
///
/// ```
/// # let _ =
/// incular_platform::store_review::request();
/// ```
///
/// An answer means that the store was asked. **No store says whether it showed
/// the prompt**, or what the user did: each limits how often one user sees it,
/// to a few times a year. So call it after the user finished something, go on
/// whatever the answer is, and never behind a button, which would often do
/// nothing. Apple and Google refuse apps that ask for a good rating first.
///
/// - Android needs the `store-review` feature of `incular`, which brings in
///   Google Play's library, and an app that Play installed.
/// - Windows needs an app that the Microsoft Store installed.
/// - Linux and browsers answer [`DeviceError::Unsupported`], as do Android
///   without that feature and Windows for an app without a package.
/// - [`DeviceError::Unavailable`] says that the store could not be reached, or
///   that no window of the app is open.
pub fn request() -> DeviceFuture<()> {
    HOST.ask(|reply| StoreReviewRequest::Request { reply })
}

/// What an application asks of its host.
#[derive(Debug)]
pub enum StoreReviewRequest {
    /// To answer before the handler returns.
    Capabilities { reply: DeviceReply<Capabilities> },
    /// To answer once the store was asked.
    Request { reply: DeviceReply<()> },
}

static HOST: DeviceHost<StoreReviewRequest> = DeviceHost::new();

/// Installs what asks the store, for shells, in place of any earlier one.
/// `request` runs on the thread of each caller.
pub fn install_host(
    capabilities: Capabilities,
    request: impl Fn(DeviceReply<()>) + Send + Sync + 'static,
) {
    HOST.install(move |asked| match asked {
        StoreReviewRequest::Capabilities { reply } => reply.send(Ok(capabilities)),
        StoreReviewRequest::Request { reply } => request(reply),
    });
}

/// Installs a host for systems without a store.
pub fn install_unsupported() {
    install_host(Capabilities::new(CapabilitySupport::Unsupported), |reply| {
        reply.send(Err(DeviceError::Unsupported))
    });
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests.
///
/// ```
/// use incular_platform::store_review::{self, StoreReviewRequest};
///
/// let _store = store_review::fake(|request| {
///     if let StoreReviewRequest::Request { reply } = request {
///         reply.send(Ok(()));
///     }
/// });
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(StoreReviewRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}
