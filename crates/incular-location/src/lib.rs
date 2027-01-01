//! Where the device is, once or as it moves, with the same calls on every
//! platform.
//!
//! [`current`] answers one [`Position`], and [`positions`] reports them until
//! it is dropped. Both ask the user for the location first, if they never
//! answered, and run only while the app is in use.
//!
//! ```
//! use incular_location as location;
//! use incular_platform::device::DeviceError;
//!
//! async fn nearby() -> Result<String, DeviceError> {
//!     let position = location::current().await?;
//!     Ok(if position.is_approximate {
//!         format!("somewhere within {:.0} km", position.accuracy / 1_000.0)
//!     } else {
//!         format!("{}, {}", position.latitude, position.longitude)
//!     })
//! }
//! ```
//!
//! The functions need no context and may be called from any thread.

mod position;
mod request;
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

pub use position::Position;
pub use request::{LocationRequest, PositionSender};

use futures_core::Stream;
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceEvents, DeviceHost, FakeHost, spawn},
    permissions::{self, Permission, PermissionStatus},
};
use std::{
    future::Future,
    pin::Pin,
    sync::Once,
    task::{Context, Poll},
};

/// What the system can do, whether or not the user allows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct LocationCapabilities {
    /// [`current`] and [`positions`] work.
    pub position: CapabilitySupport,
}

/// What this platform can do. Never asks the user.
#[must_use]
pub fn capabilities() -> LocationCapabilities {
    LocationCapabilities {
        position: system::support(),
    }
}

/// How [`current_with`] and [`positions_with`] look for the device.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LocationOptions {
    is_approximate: bool,
    meters: f64,
}

impl LocationOptions {
    /// As exact as the device and the user allow, and every position.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            is_approximate: false,
            meters: 0.0,
        }
    }

    /// The part of town is enough, as for the weather or shops nearby. This
    /// answers sooner and saves battery. A position may still be more exact
    /// than that.
    #[must_use]
    pub const fn approximate(mut self) -> Self {
        self.is_approximate = true;
        self
    }

    /// [`positions_with`] leaves out positions less than `meters` from the one
    /// before. Saves battery too, where the system can wait for the movement.
    #[must_use]
    pub const fn every_meters(mut self, meters: f64) -> Self {
        self.meters = meters.max(0.0);
        self
    }

    #[must_use]
    pub const fn is_approximate(&self) -> bool {
        self.is_approximate
    }

    /// How far the device moves between two positions, or 0.
    #[must_use]
    pub const fn meters(&self) -> f64 {
        self.meters
    }
}

/// Finds out where the device is now.
///
/// That can take a while: satellites are hard to hear indoors. Drop the
/// result to give up, which also stops the search.
///
/// Fails with:
///
/// - [`DeviceError::PermissionDenied`] when the user said no.
/// - [`DeviceError::NotDeclared`] when the app's configuration lacks the
///   permission.
/// - [`DeviceError::Unavailable`] when the location is turned off for the
///   whole device, or nothing can tell it.
pub fn current() -> CurrentPosition {
    current_with(LocationOptions::new())
}

/// [`current`] with options.
pub fn current_with(options: LocationOptions) -> CurrentPosition {
    CurrentPosition(start(options, true, 1))
}

/// Reports where the device is, first now and then as it moves, until the
/// result is dropped. Fails like [`current`].
///
/// ```
/// use incular_location as location;
///
/// # async fn track() -> Result<(), incular_platform::device::DeviceError> {
/// let mut walk = location::positions();
/// while let Some(position) = walk.try_next().await? {
///     println!("{} m/s", position.speed.unwrap_or_default());
/// }
/// # Ok(())
/// # }
/// ```
pub fn positions() -> DeviceEvents<Position> {
    positions_with(LocationOptions::new())
}

/// [`positions`] with options.
pub fn positions_with(options: LocationOptions) -> DeviceEvents<Position> {
    /// Systems report about one a second.
    const QUEUE: usize = 32;

    start(options, false, QUEUE)
}

fn start(options: LocationOptions, once: bool, queue: usize) -> DeviceEvents<Position> {
    let (request, positions) = LocationRequest::new(options, once, queue);
    host().send(request);
    positions
}

/// The answer to [`current`].
#[must_use = "dropping this stops the search"]
#[derive(Debug)]
pub struct CurrentPosition(DeviceEvents<Position>);

impl Future for CurrentPosition {
    type Output = Result<Position, DeviceError>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.0)
            .poll_next(context)
            .map(|position| position.unwrap_or(Err(DeviceError::Stopped)))
    }
}

static HOST: DeviceHost<LocationRequest> = DeviceHost::new();

fn host() -> &'static DeviceHost<LocationRequest> {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| HOST.install(answer));
    &HOST
}

/// Asks the user, and then the system.
fn answer(request: LocationRequest) {
    if system::support() == CapabilitySupport::Unsupported {
        return request.positions.fail(DeviceError::Unsupported);
    }
    // At once: a browser may want the user's click for it.
    let allowed = permissions::request(Permission::Location);
    drop(spawn(async move {
        let status = allowed.await.and_then(|status| {
            status.require(Permission::Location)?;
            Ok(status)
        });
        match status {
            Ok(_) if request.positions.is_stopped() => {}
            Ok(status) => system::start(request, status == PermissionStatus::Limited),
            Err(error) => request.positions.fail(error),
        }
        Ok(())
    }));
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests. Nobody is asked for a permission then.
///
/// ```
/// use incular_location::{self as location, Position};
///
/// let _paris = location::fake(|request| {
///     request.positions.send(Position::new(48.858, 2.294, 5.0));
/// });
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(LocationRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}
