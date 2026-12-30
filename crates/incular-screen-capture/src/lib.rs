//! Captures the screen, with the same calls on every platform: a stream of
//! frames that stays on the GPU, or one screenshot.
//!
//! ```
//! use incular_platform::device::DeviceError;
//! use incular_screen_capture as screen_capture;
//!
//! async fn save_screen() -> Result<Option<Vec<u8>>, DeviceError> {
//!     // `None`: the user closed the system's dialog.
//!     let Some(screenshot) = screen_capture::screenshot().await? else {
//!         return Ok(None);
//!     };
//!     Ok(Some(screenshot.to_png().await?))
//! }
//! ```
//!
//! [`start`] opens the system's dialog, in which the user chooses a screen or
//! a window. That is the only way in browsers, on Android and on Wayland, and
//! needs no permission beforehand. [`capabilities`] tells what else a system
//! can do, such as to capture a display that the app names.
//!
//! The functions need no context and may be called from any thread. A test
//! starts a [`TestScreen`] in place of a real one.

mod handle;
mod options;
mod output;
#[cfg(any(target_os = "android", target_os = "ios", target_os = "linux"))]
mod pacer;
mod screenshot;
#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(target_os = "ios", path = "ios.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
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
mod test_screen;

pub use handle::ScreenCapture;
pub use options::{CaptureOptions, DisplayInfo};
pub use screenshot::Screenshot;
pub use test_screen::TestScreen;

use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceFuture, DeviceHost, DeviceReply, FakeHost, spawn},
};
use std::sync::Once;

/// What the system can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScreenCaptureCapabilities {
    /// [`start`] and [`screenshot`] work.
    pub start: CapabilitySupport,
    /// Other apps are captured too. An iPhone lets an app capture only itself.
    pub other_apps: CapabilitySupport,
    /// The user chooses what to capture in a dialog of the system. Without one
    /// [`start`] captures the main display, or an iPhone's app.
    pub system_dialog: CapabilitySupport,
    /// [`displays`] and [`CaptureOptions::display`] work.
    pub choose_display: CapabilitySupport,
    /// [`CaptureOptions::without_pointer`] works. Phones, which have no
    /// pointer, say that it does.
    pub hide_pointer: CapabilitySupport,
}

/// What this platform can do. Asks neither the device nor the user, so
/// [`Unknown`](CapabilitySupport::Unknown) means that only a try tells: a Linux
/// desktop may lack the dialog. A [`TestScreen`] answers for itself.
#[must_use]
pub fn capabilities() -> ScreenCaptureCapabilities {
    test_screen::capabilities().unwrap_or_else(system::capabilities)
}

/// The displays that [`CaptureOptions::display`] takes, the main one first.
/// Never shows a prompt. Answers [`DeviceError::Unsupported`] where only the
/// user may choose.
pub fn displays() -> DeviceFuture<Vec<DisplayInfo>> {
    host().ask(|reply| ScreenCaptureRequest::Displays { reply })
}

/// Lets the user choose a screen or a window, and captures it until the
/// [`ScreenCapture`] is dropped. `None` means that the user closed the dialog.
///
/// Browsers allow this only while they handle a click or a key press, and
/// answer [`DeviceError::NeedsUserGesture`] otherwise. Android and iPhones
/// capture once at a time, and answer [`DeviceError::Busy`] to a second call.
pub fn start() -> DeviceFuture<Option<ScreenCapture>> {
    start_with(CaptureOptions::new())
}

/// [`start`] with options. One that the system cannot honor is
/// [`DeviceError::Unsupported`].
pub fn start_with(options: CaptureOptions) -> DeviceFuture<Option<ScreenCapture>> {
    host().ask(|reply| ScreenCaptureRequest::Start { options, reply })
}

/// Takes one picture of what the user chooses, like [`start`].
pub fn screenshot() -> DeviceFuture<Option<Screenshot>> {
    screenshot_with(CaptureOptions::new())
}

/// [`screenshot`] with options. With [`CaptureOptions::display`] no dialog
/// opens.
pub fn screenshot_with(options: CaptureOptions) -> DeviceFuture<Option<Screenshot>> {
    // Not inside the task: a browser wants the call while it handles a click.
    let start = start_with(options);
    spawn(async move {
        let Some(capture) = start.await? else {
            return Ok(None);
        };
        // The dialog that has just closed may still fade out.
        #[cfg(target_os = "android")]
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        // The user may stop it before the first frame.
        let Some(frame) = capture.frames().try_next().await? else {
            return Ok(None);
        };
        let pixels = frame.read().await?;
        Ok(Some(Screenshot::new(&pixels)))
    })
}

/// What an application asks of the system, or of a [`fake`].
#[derive(Debug)]
#[non_exhaustive]
pub enum ScreenCaptureRequest {
    Displays {
        reply: DeviceReply<Vec<DisplayInfo>>,
    },
    Start {
        options: CaptureOptions,
        reply: DeviceReply<Option<ScreenCapture>>,
    },
}

impl ScreenCaptureRequest {
    /// Answers with `error`.
    pub fn fail(self, error: DeviceError) {
        match self {
            Self::Displays { reply } => reply.send(Err(error)),
            Self::Start { reply, .. } => reply.send(Err(error)),
        }
    }

    /// Answers as when the user closes the dialog. There are no displays to
    /// choose from.
    pub fn cancel(self) {
        match self {
            Self::Displays { reply } => reply.send(Ok(Vec::new())),
            Self::Start { reply, .. } => reply.send(Ok(None)),
        }
    }
}

static HOST: DeviceHost<ScreenCaptureRequest> = DeviceHost::new();

fn host() -> &'static DeviceHost<ScreenCaptureRequest> {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| HOST.install(system::answer));
    &HOST
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests of what goes wrong. A [`TestScreen`] is the way to one that works.
///
/// ```
/// use incular_screen_capture as screen_capture;
///
/// let _closes_the_dialog = screen_capture::fake(|request| request.cancel());
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(ScreenCaptureRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}
