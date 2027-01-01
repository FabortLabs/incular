//! The network that Windows uses for the internet.

use incular_platform::{
    CapabilitySupport,
    device::DeviceError,
    network::{Capabilities, Kind, Status, install_host, report},
};
use windows::Networking::Connectivity::{
    ConnectionProfile, NetworkConnectivityLevel, NetworkCostType, NetworkInformation,
    NetworkStatusChangedEventHandler,
};

/// `IANAifType` of a cable.
const ETHERNET: u32 = 6;

pub(super) fn install() {
    install_host(Capabilities::new(CapabilitySupport::Supported), || {
        // It stays until the process ends. Windows calls it on a thread of its
        // own.
        NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(|_| {
            report(status());
            Ok(())
        }))
        .map_err(|error| DeviceError::Platform {
            code: i64::from(error.code().0),
            message: error.message(),
        })?;
        report(status());
        Ok(())
    });
}

fn status() -> Status {
    // Without a network there is no profile, which reads as an error.
    let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() else {
        return Status::offline();
    };
    // The levels above say what a server of Microsoft's answered, which a
    // company's proxy may keep from it.
    if profile
        .GetNetworkConnectivityLevel()
        .is_ok_and(|level| level == NetworkConnectivityLevel::None)
    {
        return Status::offline();
    }
    Status::online(kind(&profile), is_metered(&profile))
}

fn kind(profile: &ConnectionProfile) -> Option<Kind> {
    if profile.IsWlanConnectionProfile().ok()? {
        Some(Kind::Wifi)
    } else if profile.IsWwanConnectionProfile().ok()? {
        Some(Kind::Mobile)
    } else {
        let adapter = profile.NetworkAdapter().ok()?;
        (adapter.IanaInterfaceType().ok()? == ETHERNET).then_some(Kind::Wired)
    }
}

fn is_metered(profile: &ConnectionProfile) -> Option<bool> {
    match profile.GetConnectionCost().ok()?.NetworkCostType().ok()? {
        NetworkCostType::Unrestricted => Some(false),
        NetworkCostType::Fixed | NetworkCostType::Variable => Some(true),
        _ => None,
    }
}
