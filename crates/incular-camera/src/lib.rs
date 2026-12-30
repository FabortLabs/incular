//! The device's cameras, with the same calls on every platform: a preview that
//! stays on the GPU, photos, and frames for barcodes or machine vision.
//!
//! ```
//! use incular_camera as camera;
//! use incular_platform::device::DeviceError;
//!
//! async fn take_portrait() -> Result<Vec<u8>, DeviceError> {
//!     let camera = camera::open_with(camera::CameraOptions::new().front()).await?;
//!     // `camera.view()` is a widget with the preview.
//!     let photo = camera.photo().await?;
//!     Ok(photo.into_jpeg())
//! } // Dropping the last `Camera` turns it off.
//! ```
//!
//! [`open`] asks the user for permission if that is still needed. While a phone
//! shows another app the camera pauses, and it goes on by itself afterwards.
//!
//! The functions need no context and may be called from any thread. A test
//! opens a [`TestCamera`] in place of a real one.

mod handle;
#[cfg(any(target_os = "linux", target_os = "windows"))]
mod mode;
mod options;
mod output;
mod photo;
#[cfg(any(target_os = "linux", target_os = "windows"))]
mod pool;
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
mod test_camera;

#[cfg(test)]
#[path = "../tests/unit/mod.rs"]
mod tests;

pub use handle::Camera;
pub use options::{CameraInfo, CameraOptions, Facing};
pub use photo::Photo;
pub use test_camera::TestCamera;

use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceFuture, DeviceHost, DeviceReply, FakeHost},
};
use std::sync::Once;

/// What the system can do, whether or not this device has a camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CameraCapabilities {
    /// [`open`] works, and with it the preview, photos, frames and zoom.
    pub open: CapabilitySupport,
    /// [`Camera::set_torch`] works on cameras with a light.
    pub torch: CapabilitySupport,
    /// Photos have the full resolution of the sensor. Elsewhere they have the
    /// size of the preview, see [`CameraOptions::size`].
    pub full_size_photos: CapabilitySupport,
}

/// What this platform can do. Asks neither the device nor the user.
#[must_use]
pub const fn capabilities() -> CameraCapabilities {
    system::CAPABILITIES
}

/// The cameras of this device, the one that [`open`] takes first. Never shows
/// a prompt. Browsers tell no names, and maybe only one camera, before the user
/// has allowed the page to use one.
pub fn cameras() -> DeviceFuture<Vec<CameraInfo>> {
    host().ask(|reply| CameraRequest::List { reply })
}

/// Opens the camera on the back of a phone, or the first one of a computer.
/// Asks the user for permission if that is still needed.
///
/// Answers [`DeviceError::Unavailable`] without a camera, and
/// [`DeviceError::Busy`] when another app has it.
pub fn open() -> DeviceFuture<Camera> {
    open_with(CameraOptions::new())
}

/// [`open`] with options.
pub fn open_with(options: CameraOptions) -> DeviceFuture<Camera> {
    host().ask(|reply| CameraRequest::Open { options, reply })
}

/// What an application asks of the system, or of a [`fake`].
#[derive(Debug)]
#[non_exhaustive]
pub enum CameraRequest {
    List {
        reply: DeviceReply<Vec<CameraInfo>>,
    },
    Open {
        options: CameraOptions,
        reply: DeviceReply<Camera>,
    },
}

impl CameraRequest {
    /// Answers with `error`.
    pub fn fail(self, error: DeviceError) {
        match self {
            Self::List { reply } => reply.send(Err(error)),
            Self::Open { reply, .. } => reply.send(Err(error)),
        }
    }
}

static HOST: DeviceHost<CameraRequest> = DeviceHost::new();

fn host() -> &'static DeviceHost<CameraRequest> {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| HOST.install(system::answer));
    &HOST
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests of what goes wrong. A [`TestCamera`] is the way to one that works.
///
/// ```
/// use incular_camera as camera;
/// use incular_platform::device::DeviceError;
///
/// let _no_camera = camera::fake(|request| request.fail(DeviceError::Unavailable));
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(CameraRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}
