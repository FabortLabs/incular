//! What devices say about themselves, and which of them the app wants.

use crate::Uuid;
use std::{fmt, sync::Arc};

/// Names a device to [`connect`](crate::connect) to.
///
/// The text may be saved to connect again later. It means something to this
/// system only: on iOS and macOS to this app on this device, and in a browser
/// until the page closes. A device that changes its address gets a new one,
/// unless it is paired.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeviceId(Arc<str>);

impl DeviceId {
    /// The device that an earlier id wrote as `text`.
    #[must_use]
    pub fn new(text: impl Into<Arc<str>>) -> Self {
        Self(text.into())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The text as a scan reports it. An id that another program saved may
    /// differ in case, and must not pass for another device.
    pub(crate) fn in_one_spelling(&self) -> Self {
        // Of iOS and macOS. Shorter texts are ids of browsers.
        if self.0.len() >= 32
            && let Ok(uuid) = self.0.parse::<Uuid>()
        {
            return Self::new(uuid.to_string());
        }
        // Of Android, Linux and Windows, which adds something behind it.
        match self.0.split_at_checked(17) {
            Some((address, rest))
                if address.split(':').count() == 6
                    && address
                        .split(':')
                        .all(|byte| byte.len() == 2 && u8::from_str_radix(byte, 16).is_ok()) =>
            {
                Self::new(address.to_ascii_uppercase() + rest)
            }
            _ => self.clone(),
        }
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// The device the user picked with [`choose`](crate::choose).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChosenDevice {
    pub id: DeviceId,
    pub name: Option<String>,
}

/// What a device has said about itself since the scan began.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Advertisement {
    pub id: DeviceId,
    pub name: Option<String>,
    /// The strength of the signal in dBm. Nearer 0 is stronger.
    pub rssi: Option<i16>,
    /// The strength at which the device says it sends, in dBm.
    pub tx_power: Option<i16>,
    /// Services the device names. It may have more.
    pub services: Vec<Uuid>,
    /// Data by the number of the company that defined it.
    pub manufacturer_data: Vec<(u16, Vec<u8>)>,
    pub service_data: Vec<(Uuid, Vec<u8>)>,
}

impl Advertisement {
    /// An advertisement that says nothing yet, for hosts and tests.
    #[must_use]
    pub const fn new(id: DeviceId) -> Self {
        Self {
            id,
            name: None,
            rssi: None,
            tx_power: None,
            services: Vec::new(),
            manufacturer_data: Vec::new(),
            service_data: Vec::new(),
        }
    }

    /// Adds what `newer` says. Returns whether that is news, apart from the
    /// strength of the signal, which never stays the same.
    pub(crate) fn update(&mut self, newer: Self) -> bool {
        self.rssi = newer.rssi.or(self.rssi);
        let mut news = false;
        if let Some(name) = newer.name.filter(|name| {
            // A device may send a shortened name as well.
            !name.is_empty() && !self.name.as_ref().is_some_and(|old| old.starts_with(name))
        }) {
            self.name = Some(name);
            news = true;
        }
        if newer.tx_power.is_some() && newer.tx_power != self.tx_power {
            self.tx_power = newer.tx_power;
            news = true;
        }
        for service in newer.services {
            if !self.services.contains(&service) {
                self.services.push(service);
                news = true;
            }
        }
        news |= update_data(&mut self.manufacturer_data, newer.manufacturer_data);
        news |= update_data(&mut self.service_data, newer.service_data);
        news
    }
}

fn update_data<K: PartialEq>(old: &mut Vec<(K, Vec<u8>)>, new: Vec<(K, Vec<u8>)>) -> bool {
    let mut news = false;
    for (key, data) in new {
        match old.iter_mut().find(|(known, _)| *known == key) {
            Some((_, known)) if *known == data => continue,
            Some((_, known)) => *known = data,
            None => old.push((key, data)),
        }
        news = true;
    }
    news
}

/// Which devices the app looks for: those that match everything that is set.
/// The empty filter matches all.
///
/// ```
/// use incular_bluetooth::{ScanFilter, Uuid};
///
/// const HEART_RATE: Uuid = Uuid::short(0x180D);
/// const BATTERY: Uuid = Uuid::short(0x180F);
///
/// let monitors = ScanFilter::new().service(HEART_RATE).also_uses(BATTERY);
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanFilter {
    pub(crate) services: Vec<Uuid>,
    pub(crate) name_prefix: Option<String>,
    pub(crate) manufacturer: Option<u16>,
    pub(crate) also_uses: Vec<Uuid>,
    pub(crate) every_advertisement: bool,
}

impl ScanFilter {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Devices that name `service`. With several, naming one is enough. Set
    /// it if you can: systems save much power, and iOS scans in the background
    /// only with it.
    #[must_use]
    pub fn service(mut self, service: Uuid) -> Self {
        self.services.push(service);
        self
    }

    /// Devices whose name starts so.
    #[must_use]
    pub fn name_prefix(mut self, prefix: impl Into<String>) -> Self {
        self.name_prefix = Some(prefix.into());
        self
    }

    /// Devices that send data of this company.
    #[must_use]
    pub const fn manufacturer(mut self, company: u16) -> Self {
        self.manufacturer = Some(company);
        self
    }

    /// Names a service that the app uses but does not look for. It changes
    /// nothing about which devices match. A browser hides every service from
    /// the page that neither this nor [`service`](Self::service) names; other
    /// systems ignore it.
    #[must_use]
    pub fn also_uses(mut self, service: Uuid) -> Self {
        self.also_uses.push(service);
        self
    }

    /// Reports each advertisement, several a second for each device, instead
    /// of only news. For the strength of the signal, and it costs power.
    #[must_use]
    pub const fn every_advertisement(mut self) -> Self {
        self.every_advertisement = true;
        self
    }

    /// Whether the app looks for the device that sends this.
    #[must_use]
    pub fn matches(&self, advertisement: &Advertisement) -> bool {
        let is_named = |service| {
            advertisement.services.contains(service)
                || advertisement
                    .service_data
                    .iter()
                    .any(|(id, _)| id == service)
        };
        (self.services.is_empty() || self.services.iter().any(is_named))
            && self.name_prefix.as_ref().is_none_or(|prefix| {
                advertisement
                    .name
                    .as_ref()
                    .is_some_and(|name| name.starts_with(prefix))
            })
            && self.manufacturer.is_none_or(|company| {
                advertisement
                    .manufacturer_data
                    .iter()
                    .any(|(id, _)| *id == company)
            })
    }
}
