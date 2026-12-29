//! fprintd, the fingerprint service of Linux desktops, over the system bus.
//! It has no prompt of its own.

use crate::{
    BiometricCapabilities, BiometricError, BiometricRequest, BiometricStatus,
    outcome::{Scan, fprintd_error, fprintd_scan},
};
use futures_util::StreamExt as _;
use incular_platform::{
    CapabilitySupport::{Supported, Unsupported},
    device::{DeviceError, spawn},
};
use std::time::Duration;
use tokio::sync::{Mutex, oneshot};
use zbus::{Connection, zvariant::OwnedObjectPath};

pub(crate) const CAPABILITIES: BiometricCapabilities = BiometricCapabilities {
    verify: Supported,
    biometrics_only: Supported,
    system_prompt: Unsupported,
};

/// Wrong fingers before the check fails, as at the login screen.
const ATTEMPTS: usize = 3;

/// A check that was just given up still holds the sensor for a moment.
const HANDOVER: Duration = Duration::from_secs(2);
static SENSOR: Mutex<()> = Mutex::const_new(());

#[zbus::proxy(
    interface = "net.reactivated.Fprint.Manager",
    default_service = "net.reactivated.Fprint",
    default_path = "/net/reactivated/Fprint/Manager",
    gen_blocking = false
)]
trait Manager {
    fn get_default_device(&self) -> zbus::Result<OwnedObjectPath>;
}

/// An empty user name means the one who runs the app.
#[zbus::proxy(
    interface = "net.reactivated.Fprint.Device",
    default_service = "net.reactivated.Fprint",
    gen_blocking = false
)]
trait Device {
    fn list_enrolled_fingers(&self, user: &str) -> zbus::Result<Vec<String>>;
    fn claim(&self, user: &str) -> zbus::Result<()>;
    fn release(&self) -> zbus::Result<()>;
    fn verify_start(&self, finger: &str) -> zbus::Result<()>;
    fn verify_stop(&self) -> zbus::Result<()>;

    #[zbus(signal)]
    fn verify_status(&self, result: &str, done: bool) -> zbus::Result<()>;
}

pub(crate) fn answer(request: BiometricRequest) {
    // The future of `spawn` only says when the work ended.
    drop(match request {
        BiometricRequest::Status { reply } => spawn(async move {
            reply.send(status().await);
            Ok(())
        }),
        BiometricRequest::Verify { reply, .. } => {
            let (cancel, cancelled) = oneshot::channel();
            reply.on_cancel(move || {
                // Fails when the check has ended.
                let _ = cancel.send(());
            });
            spawn(async move {
                reply.send(verify(cancelled).await);
                Ok(())
            })
        }
    });
}

/// A connection of its own, so that fprintd frees the sensor when it closes,
/// whatever happened.
async fn device() -> Result<DeviceProxy<'static>, BiometricError> {
    let connection = Connection::system().await.map_err(bus_error)?;
    let manager = ManagerProxy::new(&connection).await.map_err(bus_error)?;
    let path = manager.get_default_device().await.map_err(bus_error)?;
    DeviceProxy::new(&connection, path).await.map_err(bus_error)
}

async fn status() -> Result<BiometricStatus, DeviceError> {
    let fingers = async {
        let device = device().await?;
        device.list_enrolled_fingers("").await.map_err(bus_error)
    };
    match fingers.await {
        Ok(fingers) if fingers.is_empty() => Ok(BiometricStatus::NotEnrolled),
        Ok(_) => Ok(BiometricStatus::Ready),
        Err(BiometricError::NotEnrolled) => Ok(BiometricStatus::NotEnrolled),
        Err(BiometricError::Device(DeviceError::Unavailable)) => Ok(BiometricStatus::Unavailable),
        Err(BiometricError::Device(error)) => Err(error),
        Err(_) => Err(DeviceError::Unavailable),
    }
}

async fn verify(mut cancelled: oneshot::Receiver<()>) -> Result<(), BiometricError> {
    let _sensor = tokio::time::timeout(HANDOVER, SENSOR.lock())
        .await
        .map_err(|_| DeviceError::Busy)?;
    let device = device().await?;
    device.claim("").await.map_err(bus_error)?;
    let result = scan(&device, &mut cancelled).await;
    // The answer stands. Should this fail, closing the connection frees the
    // sensor.
    let _ = device.release().await;
    let _ = device.inner().connection().clone().close().await;
    result
}

/// Waits for a finger on the claimed `device`.
async fn scan(
    device: &DeviceProxy<'_>,
    cancelled: &mut oneshot::Receiver<()>,
) -> Result<(), BiometricError> {
    // Before the scan starts, so that a quick answer is not missed, but after
    // the claim: from then on fprintd reports only this scan. The stream drops
    // signals that other programs send.
    let mut statuses = device.receive_verify_status().await.map_err(bus_error)?;
    let mut owners = device
        .inner()
        .receive_owner_changed()
        .await
        .map_err(bus_error)?;
    for _ in 0..ATTEMPTS {
        device.verify_start("any").await.map_err(bus_error)?;
        let scan = loop {
            let status = tokio::select! {
                biased;
                _ = &mut *cancelled => break Scan::Failed(BiometricError::Cancelled),
                status = statuses.next() => status,
                // fprintd ended, and with it the scan.
                Some(None) = owners.next() => None,
            };
            let Some(status) = status else {
                break Scan::Failed(DeviceError::Unavailable.into());
            };
            let status = status.args().map_err(bus_error)?;
            match fprintd_scan(status.result(), *status.done()) {
                Scan::Again => {}
                scan => break scan,
            }
        };
        // Also needed after fprintd ended the scan. The outcome is known, so a
        // failure changes nothing.
        let _ = device.verify_stop().await;
        match scan {
            Scan::Matched => return Ok(()),
            Scan::Failed(error) => return Err(error),
            Scan::NoMatch | Scan::Again => {}
        }
    }
    Err(BiometricError::NotRecognized)
}

fn bus_error(error: zbus::Error) -> BiometricError {
    match error {
        zbus::Error::MethodError(name, message, _) => {
            fprintd_error(name.as_str(), message.unwrap_or_default())
        }
        // There is no system bus, as in some containers.
        zbus::Error::InputOutput(_) | zbus::Error::Address(_) => DeviceError::Unavailable.into(),
        error => DeviceError::Platform {
            code: 0,
            message: error.to_string(),
        }
        .into(),
    }
}
