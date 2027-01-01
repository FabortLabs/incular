//! The network from NetworkManager, or from the desktop portal where the app
//! cannot reach it, as in a sandbox, or the system does without.

use ashpd::desktop::network_monitor::NetworkMonitor;
use futures_util::{StreamExt as _, stream::select};
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, spawn},
    network::{Capabilities, Kind, Status, install_host, report, report_failure},
};
use std::pin::pin;
use zbus::{Connection, fdo::PropertiesProxy, proxy::CacheProperties};

pub(super) fn install() {
    install_host(Capabilities::new(CapabilitySupport::Supported), || {
        drop(spawn(async {
            if watch_manager().await.is_err() {
                let _ = watch_portal().await;
            }
            report_failure(&DeviceError::Unavailable);
            Ok(())
        }));
        Ok(())
    });
}

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager",
    default_service = "org.freedesktop.NetworkManager",
    default_path = "/org/freedesktop/NetworkManager",
    gen_blocking = false
)]
trait NetworkManager {
    #[zbus(property)]
    fn state(&self) -> zbus::Result<u32>;

    #[zbus(property)]
    fn primary_connection_type(&self) -> zbus::Result<String>;

    #[zbus(property)]
    fn metered(&self) -> zbus::Result<u32>;
}

/// Reports until the connection to the bus ends.
async fn watch_manager() -> zbus::Result<()> {
    let bus = Connection::system().await?;
    let manager = NetworkManagerProxy::builder(&bus)
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let properties = PropertiesProxy::builder(&bus)
        .destination(manager.inner().destination())?
        .path(manager.inner().path())?
        .build()
        .await?;
    let changed = properties.receive_properties_changed().await?;
    // The last status stands while the service starts again.
    let returned = manager.inner().receive_owner_changed().await?;
    let mut changes = select(changed.map(drop), returned.map(drop));
    report(manager_status(&manager).await?);
    while changes.next().await.is_some() {
        if let Ok(status) = manager_status(&manager).await {
            report(status);
        }
    }
    Ok(())
}

async fn manager_status(manager: &NetworkManagerProxy<'_>) -> zbus::Result<Status> {
    /// `NM_STATE_CONNECTED_SITE`: there is a route to other networks. The one
    /// above says what a server on the internet answered.
    const CONNECTED: u32 = 60;

    if manager.state().await? < CONNECTED {
        return Ok(Status::offline());
    }
    let kind = match manager.primary_connection_type().await?.as_str() {
        "802-11-wireless" => Some(Kind::Wifi),
        "802-3-ethernet" => Some(Kind::Wired),
        "gsm" | "cdma" => Some(Kind::Mobile),
        _ => None,
    };
    // `NMMetered`, where the last two are guesses.
    let metered = match manager.metered().await? {
        1 | 3 => Some(true),
        2 | 4 => Some(false),
        _ => None,
    };
    Ok(Status::online(kind, metered))
}

/// Reports until the connection to the bus ends.
async fn watch_portal() -> ashpd::Result<()> {
    let portal = NetworkMonitor::new().await?;
    let changed = portal.receive_changed().await?;
    let mut changed = pin!(changed);
    report(portal_status(&portal).await?);
    while changed.next().await.is_some() {
        if let Ok(status) = portal_status(&portal).await {
            report(status);
        }
    }
    Ok(())
}

async fn portal_status(portal: &NetworkMonitor) -> ashpd::Result<Status> {
    let status = portal.status().await?;
    Ok(if status.is_available() {
        Status::online(None, Some(status.is_metered()))
    } else {
        Status::offline()
    })
}
