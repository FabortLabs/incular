//! The number on the app's icon, such as how many messages are unread.

use crate::{
    CapabilitySupport,
    device::{DeviceError, DeviceFuture, DeviceHost, DeviceReply, FakeHost},
};
use std::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

/// What this system can do with badges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Capabilities {
    /// Whether [`set`] works. It stays
    /// [`Unknown`](CapabilitySupport::Unknown) on Linux, whose desktops do not
    /// tell whether they show a number. KDE and Ubuntu do.
    pub number: CapabilitySupport,
}

impl Capabilities {
    #[must_use]
    pub const fn new(number: CapabilitySupport) -> Self {
        Self { number }
    }
}

/// What this system can do with badges. Everything is
/// [`Unknown`](CapabilitySupport::Unknown) before the application runs.
#[must_use]
pub fn capabilities() -> Capabilities {
    let answer = HOST.ask(|reply| BadgeRequest::Capabilities { reply });
    match pin!(answer).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(Ok(capabilities)) => capabilities,
        _ => Capabilities::default(),
    }
}

/// Shows `number` on the app's icon. 0 takes it away.
///
/// ```
/// # let _ =
/// incular_platform::badge::set(3);
/// ```
///
/// - iOS shows it only when the user allows
///   [notifications](crate::permissions::Permission::Notifications).
/// - Windows shows it on the taskbar buttons of the windows that are open, in
///   place of an overlay icon, and `9+` above 9.
/// - Browsers show it for a site that is installed as an app.
/// - Android answers [`DeviceError::Unsupported`]: its launchers count the
///   app's notifications themselves, if at all.
pub fn set(number: u32) -> DeviceFuture<()> {
    HOST.ask(|reply| BadgeRequest::Set { number, reply })
}

/// What an application asks of its host.
#[derive(Debug)]
pub enum BadgeRequest {
    /// To answer before the handler returns.
    Capabilities {
        reply: DeviceReply<Capabilities>,
    },
    Set {
        number: u32,
        reply: DeviceReply<()>,
    },
}

static HOST: DeviceHost<BadgeRequest> = DeviceHost::new();

/// Installs what shows badges, for shells, in place of any earlier one. `set`
/// runs on the thread of each caller.
pub fn install_host(
    capabilities: Capabilities,
    set: impl Fn(u32, DeviceReply<()>) + Send + Sync + 'static,
) {
    HOST.install(move |request| match request {
        BadgeRequest::Capabilities { reply } => reply.send(Ok(capabilities)),
        BadgeRequest::Set { number, reply } => set(number, reply),
    });
}

/// Installs a host for systems without badges.
pub fn install_unsupported() {
    install_host(
        Capabilities::new(CapabilitySupport::Unsupported),
        |_, reply| reply.send(Err(DeviceError::Unsupported)),
    );
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests.
///
/// ```
/// use incular_platform::badge::{self, BadgeRequest};
///
/// let _badge = badge::fake(|request| {
///     if let BadgeRequest::Set { number, reply } = request {
///         println!("the icon shows {number}");
///         reply.send(Ok(()));
///     }
/// });
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(BadgeRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}
