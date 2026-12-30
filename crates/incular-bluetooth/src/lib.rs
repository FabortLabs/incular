#![doc = include_str!("../README.md")]

mod advertisement;
mod connection;
mod events;
// The tests run on every system.
#[cfg_attr(
    not(any(target_os = "android", target_os = "windows")),
    allow(dead_code)
)]
mod record;
mod scan;
mod uuid;

#[cfg(test)]
#[path = "../tests/unit/record.rs"]
mod tests;

#[cfg(target_os = "android")]
#[path = "android.rs"]
mod native;
#[cfg(any(target_os = "ios", target_os = "macos"))]
#[path = "apple.rs"]
mod native;
#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod native;
#[cfg(target_arch = "wasm32")]
#[path = "web.rs"]
mod native;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod native;

pub use advertisement::{Advertisement, ChosenDevice, DeviceId, ScanFilter};
pub use connection::{
    Characteristic, ConnectReply, Connection, ConnectionLink, ConnectionRequest, Disconnecting,
    OperationReply, Properties,
};
pub use scan::ScanSink;
pub use uuid::{ParseUuidError, Uuid};

use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceEvents, DeviceFuture, DeviceHost, DeviceReply, FakeHost},
};
use std::{
    future::poll_fn,
    pin::pin,
    sync::Once,
    task::{Context, Poll, Waker},
};

/// What this system can do. Whether the device has Bluetooth, and whether it
/// is on, shows when the app uses it: [`DeviceError::Unavailable`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct BluetoothCapabilities {
    /// [`scan`], everywhere but in browsers.
    pub scan: CapabilitySupport,
    /// [`choose`], in browsers based on Chromium.
    pub choose: CapabilitySupport,
    /// [`connect`], where one of the others is.
    pub connect: CapabilitySupport,
}

impl BluetoothCapabilities {
    /// For hosts and tests.
    #[must_use]
    pub const fn new(scan: bool, choose: bool) -> Self {
        Self {
            scan: CapabilitySupport::from_supported(scan),
            choose: CapabilitySupport::from_supported(choose),
            connect: CapabilitySupport::from_supported(scan || choose),
        }
    }
}

/// What this system can do, to decide which buttons to show. Never shows a
/// prompt.
#[must_use]
pub fn capabilities() -> BluetoothCapabilities {
    let answer = pin!(host().ask(|reply| BluetoothRequest::Capabilities { reply }));
    match answer.poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(Ok(capabilities)) => capabilities,
        // A fake that does not care.
        _ => BluetoothCapabilities::default(),
    }
}

/// Looks for devices until the stream is dropped. Reports each when it is
/// first heard and when it says something new; see
/// [`ScanFilter::every_advertisement`] for more.
///
/// Asks for the permission if the user never answered. In a browser it ends
/// with [`DeviceError::Unsupported`]; use [`choose`] there.
pub fn scan(filter: ScanFilter) -> DeviceEvents<Advertisement> {
    let (sink, events) = ScanSink::channel(filter);
    host().send(BluetoothRequest::Scan { sink });
    events
}

/// Lets the user pick a device in the browser's own dialog. `None` when they
/// closed it. Call it in the click handler. Other systems answer
/// [`DeviceError::Unsupported`]; use [`scan`] there.
///
/// Name every service the app uses, with [`ScanFilter::service`] or
/// [`ScanFilter::also_uses`]. The browser refuses to [`connect`] to a device
/// when there is none.
pub fn choose(filter: ScanFilter) -> DeviceFuture<Option<ChosenDevice>> {
    host().ask(|reply| BluetoothRequest::Choose { filter, reply })
}

/// Connects to a device and finds its characteristics.
///
/// Answers [`DeviceError::Unavailable`] when the device does not answer within
/// 30 seconds, and [`DeviceError::Busy`] while the app has a connection to it.
/// After dropping one, or an attempt, the new one begins when the last has
/// ended.
pub fn connect(device: &DeviceId) -> DeviceFuture<Connection> {
    let (reply, answer) = DeviceFuture::channel();
    connection::connect(device.in_one_spelling(), reply);
    answer
}

/// What an application asks of its host.
#[derive(Debug)]
pub enum BluetoothRequest {
    /// Answered before the call returns.
    Capabilities {
        reply: DeviceReply<BluetoothCapabilities>,
    },
    Scan {
        sink: ScanSink,
    },
    Choose {
        filter: ScanFilter,
        reply: DeviceReply<Option<ChosenDevice>>,
    },
    Connect {
        device: DeviceId,
        reply: ConnectReply,
    },
}

impl BluetoothRequest {
    /// Answers with `error`, for tests of what an app does then.
    pub fn refuse(self, error: DeviceError) {
        match self {
            Self::Capabilities { reply } => reply.send(Err(error)),
            Self::Scan { sink } => sink.fail(error),
            Self::Choose { reply, .. } => reply.send(Err(error)),
            Self::Connect { reply, .. } => reply.fail(error),
        }
    }
}

static HOST: DeviceHost<BluetoothRequest> = DeviceHost::new();

/// The system's code is installed with the first call, so that an app that
/// makes none pays nothing.
fn host() -> &'static DeviceHost<BluetoothRequest> {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| {
        #[cfg(any(
            target_os = "android",
            target_os = "ios",
            target_os = "linux",
            target_os = "macos",
            target_os = "windows",
            target_arch = "wasm32"
        ))]
        HOST.install(native::answer);
        #[cfg(not(any(
            target_os = "android",
            target_os = "ios",
            target_os = "linux",
            target_os = "macos",
            target_os = "windows",
            target_arch = "wasm32"
        )))]
        HOST.install(|request| request.refuse(DeviceError::Unsupported));
    });
    &HOST
}

/// Lets `handler` play the devices until the result is dropped, for tests.
///
/// ```
/// use incular_bluetooth::{
///     self as bluetooth, BluetoothRequest, Characteristic, ConnectionRequest, DeviceId,
///     Properties, Uuid,
/// };
///
/// const HEART_RATE: Uuid = Uuid::short(0x180D);
/// const MEASUREMENT: Uuid = Uuid::short(0x2A37);
///
/// let _monitor = bluetooth::fake(|request| {
///     let BluetoothRequest::Connect { reply, .. } = request else {
///         return;
///     };
///     let measurement = Characteristic::new(HEART_RATE, MEASUREMENT, Properties::NOTIFY);
///     reply.connected([measurement], 20, |link| {
///         move |request| {
///             if let ConnectionRequest::Notify { characteristic, reply, .. } = request {
///                 reply.send(Ok(()));
///                 link.changed(characteristic, vec![0, 72]);
///             }
///         }
///     });
/// });
/// # pollster::block_on(async {
/// let monitor = bluetooth::connect(&DeviceId::new("any")).await?;
/// let mut rates = monitor.subscribe(monitor.characteristic(HEART_RATE, MEASUREMENT)?);
/// assert_eq!(rates.try_next().await?, Some(vec![0, 72]));
/// # Ok::<_, incular_platform::device::DeviceError>(())
/// # }).unwrap();
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(BluetoothRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}

/// Asks the user, as every use of the radio must on these systems.
#[cfg(any(target_os = "android", target_os = "ios", target_os = "macos"))]
async fn permit() -> Result<(), DeviceError> {
    use incular_platform::permissions::{Permission, request};
    request(Permission::Bluetooth)
        .await?
        .require(Permission::Bluetooth)
}

/// Limits an attempt to connect: some systems never give up. It also ends soon
/// after the app does, by dropping `attempt`.
async fn within_time<T>(
    reply: &ConnectReply,
    attempt: impl Future<Output = Result<T, DeviceError>>,
) -> Result<T, DeviceError> {
    let mut attempt = pin!(attempt);
    let mut limit = pin!(async {
        for _ in 0..60 {
            half_a_second().await;
            if reply.is_abandoned() {
                return DeviceError::Stopped;
            }
        }
        DeviceError::Unavailable
    });
    poll_fn(|context| match attempt.as_mut().poll(context) {
        Poll::Ready(result) => Poll::Ready(result),
        Poll::Pending => limit.as_mut().poll(context).map(Err),
    })
    .await
}

#[cfg(not(target_arch = "wasm32"))]
async fn half_a_second() {
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
}

#[cfg(target_arch = "wasm32")]
use native::half_a_second;
