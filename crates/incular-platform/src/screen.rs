//! Keeps the screen on while the user looks at it without touching it: a
//! recipe, a map, a ticket to scan. The same call works on every platform.
//!
//! A video keeps the screen on by itself while it plays.

use crate::{
    CapabilitySupport,
    device::{DeviceError, DeviceFuture, DeviceHost, DeviceReply, FakeHost},
};
use std::{
    fmt,
    future::Future,
    pin::pin,
    sync::{Mutex, PoisonError},
    task::{Context, Poll, Waker},
};

/// What this system can do with the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Capabilities {
    /// Whether [`keep_on`] works.
    pub keep_on: CapabilitySupport,
}

impl Capabilities {
    #[must_use]
    pub const fn new(keep_on: CapabilitySupport) -> Self {
        Self { keep_on }
    }
}

/// What this system can do with the screen. Everything is
/// [`Unknown`](CapabilitySupport::Unknown) before the application runs.
#[must_use]
pub fn capabilities() -> Capabilities {
    let answer = HOST.ask(|reply| ScreenRequest::Capabilities { reply });
    match pin!(answer).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(Ok(capabilities)) => capabilities,
        _ => Capabilities::default(),
    }
}

/// Keeps the screen from dimming, turning off and locking until the result is
/// dropped. The user can still turn it off.
///
/// ```
/// use incular_platform::screen;
///
/// let recipe = screen::keep_on();
/// // The user cooks.
/// drop(recipe);
/// ```
///
/// With several of them the screen stays on until the last is dropped. None
/// has an effect while the app is out of sight.
pub fn keep_on() -> KeepOn {
    KeepOn(Answer::Awaited(
        HOST.ask(|reply| ScreenRequest::KeepOn { reply }),
    ))
}

/// Keeps the screen on until it is dropped. See [`keep_on`].
#[must_use = "the screen may turn off again once this is dropped"]
pub struct KeepOn(Answer);

enum Answer {
    Awaited(DeviceFuture<()>),
    Known(Result<(), DeviceError>),
}

impl KeepOn {
    /// Waits for the system's answer, for apps that tell the user when the
    /// screen will not stay on:
    ///
    /// - [`DeviceError::Unsupported`] when the system has no such setting.
    /// - [`DeviceError::Unavailable`] when it refuses now, such as a browser
    ///   when the battery is low.
    pub async fn started(&mut self) -> Result<(), DeviceError> {
        if let Answer::Awaited(answer) = &mut self.0 {
            self.0 = Answer::Known(answer.await);
        }
        match &self.0 {
            Answer::Known(answer) => answer.clone(),
            Answer::Awaited(_) => unreachable!("the answer was stored above"),
        }
    }
}

impl Drop for KeepOn {
    fn drop(&mut self) {
        HOST.send(ScreenRequest::LetGo);
    }
}

impl fmt::Debug for KeepOn {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("KeepOn")
    }
}

/// What an application asks of its host.
#[derive(Debug)]
pub enum ScreenRequest {
    /// To answer before the handler returns.
    Capabilities {
        reply: DeviceReply<Capabilities>,
    },
    KeepOn {
        reply: DeviceReply<()>,
    },
    /// A [`KeepOn`] was dropped, also one that got an error.
    LetGo,
}

static HOST: DeviceHost<ScreenRequest> = DeviceHost::new();

/// Installs what keeps the screen on, for shells, in place of any earlier one.
///
/// `on` runs for each [`KeepOn`], so also while the screen stays on already.
/// `off` runs when the last is dropped, also after an error. Both run on the
/// thread of each caller and take effect in the order of the calls.
pub fn install_host(
    capabilities: Capabilities,
    on: impl Fn(DeviceReply<()>) + Send + Sync + 'static,
    off: impl Fn() + Send + Sync + 'static,
) {
    // Below zero for a moment if one from before the application ran is
    // dropped on another thread while this installs.
    let holders = Mutex::new(0_isize);
    HOST.install(move |request| {
        let mut count = holders.lock().unwrap_or_else(PoisonError::into_inner);
        match request {
            ScreenRequest::Capabilities { reply } => reply.send(Ok(capabilities)),
            ScreenRequest::KeepOn { reply } => {
                *count += 1;
                let is_held = *count > 0;
                // The answer may drop a `KeepOn`. The caller of this one does
                // not have it yet, so `off` cannot come first.
                drop(count);
                if is_held {
                    on(reply);
                } else {
                    reply.send(Ok(()));
                }
            }
            ScreenRequest::LetGo => {
                *count -= 1;
                if *count == 0 {
                    off();
                }
            }
        }
    });
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests.
///
/// ```
/// use incular_platform::screen::{self, ScreenRequest};
///
/// let _screen = screen::fake(|request| match request {
///     ScreenRequest::KeepOn { reply } => reply.send(Ok(())),
///     ScreenRequest::LetGo => println!("the screen may turn off"),
///     ScreenRequest::Capabilities { .. } => {}
/// });
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(ScreenRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}
