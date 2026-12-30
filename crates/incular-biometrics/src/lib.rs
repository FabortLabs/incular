//! Asks the system to check that the device's owner is there, by fingerprint
//! or face, with the same call on every platform.
//!
//! [`verify`] shows the system's prompt. It returns a [`Verified`] only when
//! the system said yes: a closed prompt, a wrong finger and a platform that
//! cannot check are all errors, so `verify(reason).await?` never lets anyone
//! past.
//!
//! ```
//! use incular_biometrics::{self as biometrics, BiometricError};
//!
//! async fn open_diary() -> Result<String, BiometricError> {
//!     biometrics::verify("Open your diary").await?;
//!     Ok("Dear diary".into())
//! }
//! ```
//!
//! This guards a screen, not a secret: whoever controls the device or the
//! process can skip it. Do not let it stand for a key or a server's login.
//!
//! The functions need no context and may be called from any thread.

mod outcome;
#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(any(target_os = "ios", target_os = "macos"), path = "apple.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "windows", path = "windows.rs")]
#[cfg_attr(target_arch = "wasm32", path = "web.rs")]
#[cfg_attr(
    not(any(
        target_os = "android",
        target_os = "ios",
        target_os = "macos",
        target_os = "linux",
        target_os = "windows",
        target_arch = "wasm32"
    )),
    path = "unsupported.rs"
)]
mod system;
mod verification;

#[cfg(test)]
#[path = "../tests/unit/outcome.rs"]
mod tests;

pub use verification::{Verification, Verified, VerifyReply};

use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceFuture, DeviceHost, DeviceReply, FakeHost},
};
use std::sync::Once;

/// Why the user was not verified.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BiometricError {
    /// The user closed the prompt, or the system did, such as when the app
    /// went to the background.
    #[error("the check was cancelled")]
    Cancelled,
    /// The finger or face did not match, and the system gave up. Another call
    /// may ask again.
    #[error("the user was not recognized")]
    NotRecognized,
    /// The user has set up nothing on this device that the call accepts.
    #[error("the user has not set up a way to be recognized on this device")]
    NotEnrolled,
    /// Too many failed attempts. The system wants the screen lock first, or
    /// some time to pass.
    #[error("too many failed attempts")]
    LockedOut,
    #[error(transparent)]
    Device(#[from] DeviceError),
}

/// What [`status`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BiometricStatus {
    /// The user has set up a fingerprint or face. Windows and browsers
    /// also say so when there is only a PIN, since they do not tell them apart.
    Ready,
    /// Only the device's PIN, pattern or password can be asked for now, which
    /// [`VerifyOptions::biometrics_only`] refuses.
    ScreenLockOnly,
    /// The user has set up nothing yet.
    NotEnrolled,
    /// There is no sensor, or its service does not run.
    Unavailable,
}

impl BiometricStatus {
    /// Whether [`verify`] has something to ask for.
    #[must_use]
    pub const fn can_verify(self) -> bool {
        matches!(self, Self::Ready | Self::ScreenLockOnly)
    }
}

/// What the system can do, whether or not this device has a sensor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct BiometricCapabilities {
    /// [`verify`] works.
    pub verify: CapabilitySupport,
    /// [`VerifyOptions::biometrics_only`] works. Windows and browsers always
    /// take a PIN too. Android needs version 9.
    pub biometrics_only: CapabilitySupport,
    /// The system's prompt always shows the reason. Browsers show only their
    /// own text, and Linux has no prompt at all: show the reason yourself while
    /// you wait there, with a way to cancel that drops the [`Verification`].
    /// Face ID on iPhones shows none and scans at once, so for anything a glance
    /// must not approve, show it and wait for a tap before you call [`verify`].
    pub shows_reason: CapabilitySupport,
}

/// What this platform can do. Asks neither the device nor the user; see
/// [`status`] for this device.
#[must_use]
pub const fn capabilities() -> BiometricCapabilities {
    system::CAPABILITIES
}

/// How [`verify_with`] asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifyOptions {
    reason: String,
    biometrics_only: bool,
}

impl VerifyOptions {
    /// `reason` tells the user what they allow, such as "Open your diary". Not
    /// every system shows it; see [`BiometricCapabilities::shows_reason`].
    #[must_use]
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            biometrics_only: false,
        }
    }

    /// Does not accept the device's PIN, pattern or password in place of a
    /// finger or face. Someone who cannot use a sensor is then left without a
    /// way in, unless the app has another. Answers
    /// [`DeviceError::Unsupported`] where the system cannot tell them apart.
    #[must_use]
    pub const fn biometrics_only(mut self) -> Self {
        self.biometrics_only = true;
        self
    }

    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }

    #[must_use]
    pub const fn is_biometrics_only(&self) -> bool {
        self.biometrics_only
    }
}

/// Asks the user to show that they own the device: by fingerprint or face, or
/// where the system offers it by the device's PIN, pattern or password.
/// `reason` tells them what for.
///
/// Browsers want the call in a click handler. The first one there makes a
/// passkey for the site, which is how a page can ask. They want HTTPS too.
pub fn verify(reason: impl Into<String>) -> Verification {
    verify_with(VerifyOptions::new(reason))
}

/// [`verify`] with options.
pub fn verify_with(options: VerifyOptions) -> Verification {
    // Android and Apple's systems end the app over an empty reason.
    if options.reason.trim().is_empty() {
        return Verification::failed(
            DeviceError::Platform {
                code: 0,
                message: "the reason to show the user is empty".into(),
            }
            .into(),
        );
    }
    let (reply, answer) = Verification::channel();
    host().send(BiometricRequest::Verify { options, reply });
    answer
}

/// Whether [`verify`] can check the user on this device now. Never shows a
/// prompt.
pub fn status() -> DeviceFuture<BiometricStatus> {
    host().ask(|reply| BiometricRequest::Status { reply })
}

/// What an application asks of the system, or of a [`fake`].
#[derive(Debug)]
#[non_exhaustive]
pub enum BiometricRequest {
    Status {
        reply: DeviceReply<BiometricStatus>,
    },
    Verify {
        options: VerifyOptions,
        reply: VerifyReply,
    },
}

impl BiometricRequest {
    /// Lets the user pass with `Ok`, or fails the check. A [`status`] call
    /// gets the status that goes with it.
    pub fn answer(self, result: Result<(), BiometricError>) {
        match self {
            Self::Verify { reply, .. } => reply.send(result),
            Self::Status { reply } => reply.send(match result {
                Err(BiometricError::NotEnrolled) => Ok(BiometricStatus::NotEnrolled),
                Err(BiometricError::Device(DeviceError::Unavailable)) => {
                    Ok(BiometricStatus::Unavailable)
                }
                Err(BiometricError::Device(error)) => Err(error),
                Ok(()) | Err(_) => Ok(BiometricStatus::Ready),
            }),
        }
    }
}

static HOST: DeviceHost<BiometricRequest> = DeviceHost::new();

fn host() -> &'static DeviceHost<BiometricRequest> {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| HOST.install(system::answer));
    &HOST
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests.
///
/// ```
/// use incular_biometrics::{self as biometrics, BiometricError};
///
/// let _wrong_finger =
///     biometrics::fake(|request| request.answer(Err(BiometricError::NotRecognized)));
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(BiometricRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}
