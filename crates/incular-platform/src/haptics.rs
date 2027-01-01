//! Short vibrations that go with what happens on the screen, with the same
//! call on every platform.
//!
//! Widgets with a long press or a selection play theirs by themselves. This is
//! for the app's own moments, such as a timer that ends or a value that snaps.

use crate::{
    CapabilitySupport,
    device::{DeviceFuture, DeviceHost, DeviceReply, FakeHost},
};
use std::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

pub use crate::HapticFeedbackType as Haptic;

/// What this device can play.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Capabilities {
    /// Whether [`play`] works. Settings of the user that turn haptics off do
    /// not count.
    pub play: CapabilitySupport,
}

impl Capabilities {
    #[must_use]
    pub const fn new(play: CapabilitySupport) -> Self {
        Self { play }
    }
}

/// What this device can play. Everything is
/// [`Unknown`](CapabilitySupport::Unknown) before the application runs.
#[must_use]
pub fn capabilities() -> Capabilities {
    let answer = HOST.ask(|reply| HapticRequest::Capabilities { reply });
    match pin!(answer).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(Ok(capabilities)) => capabilities,
        _ => Capabilities::default(),
    }
}

/// Plays one effect.
///
/// ```
/// use incular_platform::haptics::{self, Haptic};
///
/// drop(haptics::play(Haptic::SuccessNotification));
/// ```
///
/// Dropping the answer, as here, is the usual way. Otherwise it is `Ok` once
/// the system took the effect, which it may still keep silent, or:
///
/// - [`DeviceError::Unsupported`](crate::device::DeviceError::Unsupported)
///   when the device has nothing to play it with.
/// - [`DeviceError::Unavailable`](crate::device::DeviceError::Unavailable)
///   when Android says that it does not play now, such as when the user turned
///   haptics off.
/// - [`DeviceError::NeedsUserGesture`](crate::device::DeviceError::NeedsUserGesture)
///   in a browser whose page the user has not touched yet.
pub fn play(haptic: Haptic) -> DeviceFuture<()> {
    HOST.ask(|reply| HapticRequest::Play { haptic, reply })
}

/// What an application asks of its host.
#[derive(Debug)]
pub enum HapticRequest {
    /// To answer before the handler returns.
    Capabilities { reply: DeviceReply<Capabilities> },
    Play {
        haptic: Haptic,
        reply: DeviceReply<()>,
    },
}

static HOST: DeviceHost<HapticRequest> = DeviceHost::new();

/// Installs what plays effects, for shells, in place of any earlier one.
/// `play` runs on the thread of each caller.
pub fn install_host(
    capabilities: Capabilities,
    play: impl Fn(Haptic, DeviceReply<()>) + Send + Sync + 'static,
) {
    HOST.install(move |request| match request {
        HapticRequest::Capabilities { reply } => reply.send(Ok(capabilities)),
        HapticRequest::Play { haptic, reply } => play(haptic, reply),
    });
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests.
///
/// ```
/// use incular_platform::haptics::{self, HapticRequest};
///
/// let _haptics = haptics::fake(|request| {
///     if let HapticRequest::Play { haptic, reply } = request {
///         println!("{haptic:?}");
///         reply.send(Ok(()));
///     }
/// });
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(HapticRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}
