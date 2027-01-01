//! Asks the user for the camera, the location and the like, with the same
//! calls on every platform.
//!
//! [`request`] shows the system's prompt if there is one to show, and
//! [`PermissionStatus::is_allowed`] tells whether to go on. The functions
//! need no context, may be called from any thread, and start at once, so a
//! call in a click handler still counts as the user's doing in a browser.
//!
//! A call made before the application runs, such as from its first build,
//! waits until it does.

use crate::device::{DeviceError, DeviceFuture, DeviceHost, DeviceReply, FakeHost};
use std::fmt;

/// Something the user may have to allow before the app uses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Permission {
    Camera,
    Microphone,
    /// The device's location while the app is in use.
    Location,
    /// Showing notifications.
    Notifications,
    /// Capturing a display that the app names, on macOS. The system's own
    /// dialog for choosing a screen needs no permission, on any system.
    ScreenCapture,
    /// Reading the clipboard. Only some browsers have a permission for it.
    /// Elsewhere it is [`NotRequired`](PermissionStatus::NotRequired), though
    /// iOS asks the user at a read of what another app copied.
    Clipboard,
    /// Checking the user by fingerprint or face, which `incular::biometrics`
    /// does. Its errors name this. No system lets an app ask in advance, so
    /// the status is always [`PermissionStatus::NotRequired`] where there is
    /// such a check; an iPhone asks at the first use of Face ID.
    Biometrics,
    /// Finding and connecting to Bluetooth devices.
    Bluetooth,
    /// Motion/activity recognition, notably the Android step counter. iOS asks
    /// at first use of protected motion data.
    Motion,
}

impl fmt::Display for Permission {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Camera => "camera",
            Self::Microphone => "microphone",
            Self::Location => "location",
            Self::Notifications => "notifications",
            Self::ScreenCapture => "screen capture",
            Self::Clipboard => "clipboard",
            Self::Biometrics => "biometrics",
            Self::Bluetooth => "Bluetooth",
            Self::Motion => "motion and activity recognition",
        })
    }
}

/// What the user decided about a [`Permission`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PermissionStatus {
    /// The user has not decided, or the system does not tell. Android does
    /// not tell this apart from a prompt that was closed without an answer.
    NotDetermined,
    Granted,
    /// Granted in part: only the approximate location, or only quiet
    /// notifications.
    Limited,
    Denied {
        /// Whether a request may show the prompt again. If not, only the
        /// system's or browser's settings can change the answer.
        can_ask_again: bool,
    },
    /// Parental controls or an administrator decide, not the user.
    Restricted,
    /// The system has no prompt that an app can open for this. The app may go
    /// on, but using the feature can still ask the user or fail. Linux answers
    /// this for everything, Windows for notifications, and all but macOS for
    /// [`Permission::ScreenCapture`].
    NotRequired,
}

impl PermissionStatus {
    /// Whether the app may go on and use the feature, if only in part.
    #[must_use]
    pub const fn is_allowed(self) -> bool {
        matches!(self, Self::Granted | Self::Limited | Self::NotRequired)
    }

    /// For device APIs that ask before they start: `Ok` if [allowed](Self::is_allowed).
    ///
    /// # Errors
    ///
    /// [`DeviceError::PermissionDenied`] for `permission` otherwise.
    pub const fn require(self, permission: Permission) -> Result<(), DeviceError> {
        if self.is_allowed() {
            return Ok(());
        }
        Err(DeviceError::PermissionDenied {
            permission,
            can_ask_again: matches!(
                self,
                Self::NotDetermined
                    | Self::Denied {
                        can_ask_again: true
                    }
            ),
        })
    }
}

/// What the user decided so far. Never shows a prompt.
pub fn status(permission: Permission) -> DeviceFuture<PermissionStatus> {
    HOST.ask(|reply| PermissionRequest::Status { permission, reply })
}

/// Asks the user, unless the system already has a final answer, and returns
/// the decision. A refusal is a [`PermissionStatus`], not an error.
pub fn request(permission: Permission) -> DeviceFuture<PermissionStatus> {
    HOST.ask(|reply| PermissionRequest::Prompt { permission, reply })
}

/// Opens the system settings where the user can change `permission`: the
/// app's page on a phone, the privacy page on Windows and macOS. Linux and
/// browsers answer [`DeviceError::Unsupported`](crate::device::DeviceError).
/// Check [`status`] again when the app resumes.
pub fn open_settings(permission: Permission) -> DeviceFuture<()> {
    HOST.ask(|reply| PermissionRequest::OpenSettings { permission, reply })
}

/// What an application asks of its host.
#[derive(Debug)]
pub enum PermissionRequest {
    Status {
        permission: Permission,
        reply: DeviceReply<PermissionStatus>,
    },
    /// Show the prompt if it may still be shown.
    Prompt {
        permission: Permission,
        reply: DeviceReply<PermissionStatus>,
    },
    OpenSettings {
        permission: Permission,
        reply: DeviceReply<()>,
    },
}

impl PermissionRequest {
    /// Answers a status check or a prompt with `status`, and says that the
    /// settings opened. For [`fake`] hosts.
    pub fn answer(self, status: PermissionStatus) {
        match self {
            Self::Status { reply, .. } | Self::Prompt { reply, .. } => reply.send(Ok(status)),
            Self::OpenSettings { reply, .. } => reply.send(Ok(())),
        }
    }
}

static HOST: DeviceHost<PermissionRequest> = DeviceHost::new();

/// Installs what answers permission requests, in place of any earlier one.
/// Shells call it when the application starts; tests use [`fake`]. `handler`
/// runs on the thread of each caller.
pub fn install_host(handler: impl Fn(PermissionRequest) + Send + Sync + 'static) {
    HOST.install(handler);
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests.
///
/// ```
/// use incular_platform::permissions::{self, PermissionStatus};
///
/// let _allowed = permissions::fake(|request| request.answer(PermissionStatus::Granted));
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(PermissionRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}
