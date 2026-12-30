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

use crate::device::{DeviceFuture, DeviceReply};
use std::{
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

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
}

impl fmt::Display for Permission {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Camera => "camera",
            Self::Microphone => "microphone",
            Self::Location => "location",
            Self::Notifications => "notifications",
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
    /// this for everything, Windows for notifications.
    NotRequired,
}

impl PermissionStatus {
    /// Whether the app may go on and use the feature, if only in part.
    #[must_use]
    pub const fn is_allowed(self) -> bool {
        matches!(self, Self::Granted | Self::Limited | Self::NotRequired)
    }
}

/// What the user decided so far. Never shows a prompt.
pub fn status(permission: Permission) -> DeviceFuture<PermissionStatus> {
    ask(|reply| PermissionRequest::Status { permission, reply })
}

/// Asks the user, unless the system already has a final answer, and returns
/// the decision. A refusal is a [`PermissionStatus`], not an error.
pub fn request(permission: Permission) -> DeviceFuture<PermissionStatus> {
    ask(|reply| PermissionRequest::Prompt { permission, reply })
}

/// Opens the system settings where the user can change `permission`: the
/// app's page on a phone, the privacy page on Windows and macOS. Linux and
/// browsers answer [`DeviceError::Unsupported`](crate::device::DeviceError).
/// Check [`status`] again when the app resumes.
pub fn open_settings(permission: Permission) -> DeviceFuture<()> {
    ask(|reply| PermissionRequest::OpenSettings { permission, reply })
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

type Handler = Arc<dyn Fn(PermissionRequest) + Send + Sync>;

enum Host {
    /// Requests from before the application ran.
    Awaited(Vec<PermissionRequest>),
    Installed(Handler),
}

static HOST: Mutex<Host> = Mutex::new(Host::Awaited(Vec::new()));

fn host() -> MutexGuard<'static, Host> {
    // Nothing panics under the lock.
    HOST.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Installs what answers permission requests, in place of any earlier one.
/// Hosts call it when the application starts; a test may call it with fixed
/// answers. `handler` runs on the thread of each caller.
pub fn install_host(handler: impl Fn(PermissionRequest) + Send + Sync + 'static) {
    let handler: Handler = Arc::new(handler);
    let previous = std::mem::replace(&mut *host(), Host::Installed(handler.clone()));
    if let Host::Awaited(requests) = previous {
        requests.into_iter().for_each(|request| handler(request));
    }
}

fn ask<T>(request: impl FnOnce(DeviceReply<T>) -> PermissionRequest) -> DeviceFuture<T> {
    let (reply, future) = DeviceFuture::channel();
    let request = request(reply);
    let handler = match &mut *host() {
        Host::Awaited(requests) => {
            requests.push(request);
            return future;
        }
        Host::Installed(handler) => handler.clone(),
    };
    handler(request);
    future
}
