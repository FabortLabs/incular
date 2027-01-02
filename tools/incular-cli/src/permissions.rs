//! `[permissions]` in `Incular.toml`: what the app asks the user for, declared
//! once by capability, and what that means in an Android manifest and an
//! Apple `Info.plist`. Windows, Linux and browsers have nothing to declare,
//! apart from the sandbox of a Flatpak (see `package::linux`).
//!
//! The names are those of `incular::permissions::Permission`.

use anyhow::{Result, bail};
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor, value::MapAccessDeserializer},
};
use std::{collections::BTreeMap, fmt, marker::PhantomData};

/// `[permissions]`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct Permissions {
    pub camera: Option<Reason>,
    pub microphone: Option<Reason>,
    pub location: Option<Location>,
    pub photos: Option<Photos>,
    pub contacts: Option<Contacts>,
    pub calendar: Option<Calendar>,
    pub notifications: Option<Notifications>,
    pub bluetooth: Option<Bluetooth>,
    pub motion: Option<Reason>,
    pub speech_recognition: Option<Reason>,
    pub biometrics: Option<Reason>,
    pub local_network: Option<LocalNetwork>,
}

/// Declares an option struct that is written as a table, or as just the text
/// of its `reason` when every other key has a default.
macro_rules! declaration {
    ($(#[$meta:meta])* $name:ident { $($(#[$field_meta:meta])* $field:ident: $type:ty,)* }) => {
        $(#[$meta])*
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct $name {
            /// What the system's prompt tells the user.
            pub reason: String,
            $($(#[$field_meta])* pub $field: $type,)*
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields, rename_all = "kebab-case")]
                struct Table {
                    reason: String,
                    $(#[serde(default)] $field: $type,)*
                }
                let Table { reason, $($field,)* } = deserializer.deserialize_any(TextOrTable {
                    from_text: |reason| Table { reason, $($field: Default::default(),)* },
                    table: PhantomData,
                })?;
                Ok(Self { reason, $($field,)* })
            }
        }
    };
}

/// Reads a string through `from_text`, or a table as `T`. An untagged enum
/// would do the same, but its errors don't name the wrong key.
struct TextOrTable<F, T> {
    from_text: F,
    table: PhantomData<T>,
}

impl<'de, F: FnOnce(String) -> T, T: Deserialize<'de>> Visitor<'de> for TextOrTable<F, T> {
    type Value = T;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("the reason to show the user, or a table with a `reason`")
    }

    fn visit_str<E>(self, text: &str) -> Result<T, E> {
        Ok((self.from_text)(text.to_owned()))
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
        T::deserialize(MapAccessDeserializer::new(map))
    }
}

declaration! {
    /// A permission with nothing to choose.
    Reason {}
}

declaration! {
    /// `location`.
    Location {
        access: LocationAccess,
        precision: Precision,
    }
}

declaration! {
    /// `contacts`.
    Contacts {
        access: ContactsAccess,
    }
}

declaration! {
    /// `bluetooth`.
    Bluetooth {
        /// Whether scans tell where the user is, as finding beacons does.
        /// Android then wants the location permission too, and otherwise
        /// leaves beacons out of the results.
        finds_location: bool,
    }
}

declaration! {
    /// `local-network`.
    LocalNetwork {
        /// The Bonjour services the app looks for, like `_http._tcp`.
        services: Vec<String>,
    }
}

/// `photos`. Picking photos in the system's picker needs no permission.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Photos {
    pub access: PhotosAccess,
    pub reason: String,
}

/// `calendar`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Calendar {
    pub access: CalendarAccess,
    pub reason: String,
}

/// `notifications`: no system shows a reason.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Notifications {}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum LocationAccess {
    /// While the app is on screen.
    #[default]
    WhenInUse,
    /// In the background too.
    Always,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Precision {
    #[default]
    Precise,
    Approximate,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum PhotosAccess {
    /// Save to the library without seeing it.
    AddOnly,
    /// See the whole library.
    Read,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum ContactsAccess {
    #[default]
    Read,
    /// Change them too. Only Android tells the two apart.
    Full,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum CalendarAccess {
    /// Add events without seeing the others.
    WriteOnly,
    Full,
}

/// How the manifest declares one Android permission.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AndroidPermission {
    /// The newest API level that needs it; `None` for all.
    pub max_sdk: Option<u32>,
    /// `BLUETOOTH_SCAN` without beacons.
    pub never_for_location: bool,
}

/// `Info.plist` keys and the reason each one gives.
type Usage<'a> = Vec<(&'static str, &'a str)>;

impl Permissions {
    /// The declared names, as written in `Incular.toml`.
    #[must_use]
    pub fn names(&self) -> Vec<&'static str> {
        [
            ("camera", self.camera.is_some()),
            ("microphone", self.microphone.is_some()),
            ("location", self.location.is_some()),
            ("photos", self.photos.is_some()),
            ("contacts", self.contacts.is_some()),
            ("calendar", self.calendar.is_some()),
            ("notifications", self.notifications.is_some()),
            ("bluetooth", self.bluetooth.is_some()),
            ("motion", self.motion.is_some()),
            ("speech-recognition", self.speech_recognition.is_some()),
            ("biometrics", self.biometrics.is_some()),
            ("local-network", self.local_network.is_some()),
        ]
        .into_iter()
        .filter_map(|(name, declared)| declared.then_some(name))
        .collect()
    }

    pub(crate) fn validate(&self) -> Result<()> {
        // Every reason ends up in an `Info.plist` key.
        if let Some((key, _)) = self
            .apple_usage()
            .into_iter()
            .find(|(_, reason)| reason.trim().is_empty())
        {
            bail!(
                "permissions: a reason is empty; Apple rejects apps whose {key} doesn't tell the \
                 user what the permission is for"
            );
        }
        if let Some(service) = self
            .local_network
            .iter()
            .flat_map(|network| &network.services)
            .find(|service| !is_bonjour_service(service))
        {
            bail!(
                "permissions.local-network.services: {service:?} is not a Bonjour service like \
                 \"_http._tcp\""
            );
        }
        Ok(())
    }

    /// The `<uses-permission>`s, by full name. `extra` are the ones that
    /// `[android] permissions` and the app's crates name, which apply to every Android version.
    #[must_use]
    pub fn android(&self, extra: &[String]) -> BTreeMap<String, AndroidPermission> {
        let mut manifest = BTreeMap::new();
        let mut declare = |name: &str, max_sdk| {
            let name = format!("android.permission.{name}");
            merge(&mut manifest, name, max_sdk);
        };
        declare("INTERNET", None);
        // To tell whether there is a network. The user is asked for neither.
        declare("ACCESS_NETWORK_STATE", None);
        if self.camera.is_some() {
            declare("CAMERA", None);
        }
        if self.microphone.is_some() || self.speech_recognition.is_some() {
            declare("RECORD_AUDIO", None);
        }
        if let Some(location) = &self.location {
            declare("ACCESS_COARSE_LOCATION", None);
            if location.precision == Precision::Precise {
                declare("ACCESS_FINE_LOCATION", None);
            }
            if location.access == LocationAccess::Always {
                declare("ACCESS_BACKGROUND_LOCATION", None);
            }
        }
        match self.photos.as_ref().map(|photos| photos.access) {
            Some(PhotosAccess::Read) => {
                declare("READ_MEDIA_IMAGES", None);
                declare("READ_MEDIA_VIDEO", None);
                declare("READ_MEDIA_VISUAL_USER_SELECTED", None);
                declare("READ_EXTERNAL_STORAGE", Some(32));
            }
            Some(PhotosAccess::AddOnly) => declare("WRITE_EXTERNAL_STORAGE", Some(28)),
            None => {}
        }
        if let Some(contacts) = &self.contacts {
            declare("READ_CONTACTS", None);
            if contacts.access == ContactsAccess::Full {
                declare("WRITE_CONTACTS", None);
            }
        }
        if let Some(calendar) = &self.calendar {
            declare("WRITE_CALENDAR", None);
            if calendar.access == CalendarAccess::Full {
                declare("READ_CALENDAR", None);
            }
        }
        if self.notifications.is_some() {
            declare("POST_NOTIFICATIONS", None);
            // Those to show later are forgotten when the device restarts.
            declare("RECEIVE_BOOT_COMPLETED", None);
        }
        if let Some(bluetooth) = &self.bluetooth {
            declare("BLUETOOTH_SCAN", None);
            declare("BLUETOOTH_CONNECT", None);
            // Android 11 and older had these, and took every scan for a way
            // to find the user.
            declare("BLUETOOTH", Some(30));
            declare("BLUETOOTH_ADMIN", Some(30));
            let location = (!bluetooth.finds_location).then_some(30);
            declare("ACCESS_COARSE_LOCATION", location);
            declare("ACCESS_FINE_LOCATION", location);
        }
        if self.motion.is_some() {
            declare("ACTIVITY_RECOGNITION", None);
        }
        if self.biometrics.is_some() {
            declare("USE_BIOMETRIC", None);
        }
        for name in extra {
            merge(&mut manifest, name.clone(), None);
        }
        if self
            .bluetooth
            .as_ref()
            .is_some_and(|bluetooth| !bluetooth.finds_location)
            && let Some(scan) = manifest.get_mut("android.permission.BLUETOOTH_SCAN")
        {
            scan.never_for_location = true;
        }
        manifest
    }

    /// The hardware Google Play would take the permissions to require, which
    /// would hide the app from devices without it.
    #[must_use]
    pub fn android_features(&self) -> Vec<&'static str> {
        let mut features = Vec::new();
        if self.camera.is_some() {
            features.extend([
                "android.hardware.camera",
                "android.hardware.camera.autofocus",
            ]);
        }
        if self.microphone.is_some() || self.speech_recognition.is_some() {
            features.push("android.hardware.microphone");
        }
        if self.location.is_some() || self.bluetooth.is_some() {
            features.push("android.hardware.location");
        }
        if self.bluetooth.is_some() {
            features.push("android.hardware.bluetooth");
        }
        features
    }

    /// The declared permissions that Google Play asks about in its console.
    #[must_use]
    pub fn play_reviewed(&self) -> Vec<&'static str> {
        let always = |location: &Location| location.access == LocationAccess::Always;
        let read = |photos: &Photos| photos.access == PhotosAccess::Read;
        [
            (
                "location (always)",
                self.location.as_ref().is_some_and(always),
            ),
            ("photos (read)", self.photos.as_ref().is_some_and(read)),
        ]
        .into_iter()
        .filter_map(|(name, declared)| declared.then_some(name))
        .collect()
    }

    /// The usage descriptions of an iOS or macOS `Info.plist`. An app that
    /// uses something without its description is stopped by the system.
    #[must_use]
    pub fn apple_usage(&self) -> Usage<'_> {
        let mut usage = Usage::new();
        let simple = [
            ("NSCameraUsageDescription", &self.camera),
            ("NSMicrophoneUsageDescription", &self.microphone),
            ("NSMotionUsageDescription", &self.motion),
            (
                "NSSpeechRecognitionUsageDescription",
                &self.speech_recognition,
            ),
            ("NSFaceIDUsageDescription", &self.biometrics),
        ];
        for (key, declared) in simple {
            usage.extend(declared.iter().map(|reason| (key, reason.reason.as_str())));
        }
        if let Some(Location { reason, access, .. }) = &self.location {
            usage.push(("NSLocationWhenInUseUsageDescription", reason));
            // macOS reads this older key.
            usage.push(("NSLocationUsageDescription", reason));
            if *access == LocationAccess::Always {
                usage.push(("NSLocationAlwaysAndWhenInUseUsageDescription", reason));
            }
        }
        if let Some(Photos { access, reason }) = &self.photos {
            usage.push(match access {
                PhotosAccess::Read => ("NSPhotoLibraryUsageDescription", reason),
                PhotosAccess::AddOnly => ("NSPhotoLibraryAddUsageDescription", reason),
            });
        }
        if let Some(contacts) = &self.contacts {
            usage.push(("NSContactsUsageDescription", &contacts.reason));
        }
        if let Some(Calendar { access, reason }) = &self.calendar {
            usage.push(match access {
                CalendarAccess::Full => ("NSCalendarsFullAccessUsageDescription", reason),
                CalendarAccess::WriteOnly => ("NSCalendarsWriteOnlyAccessUsageDescription", reason),
            });
            // Before iOS 17 and macOS 14.
            usage.push(("NSCalendarsUsageDescription", reason));
        }
        if let Some(bluetooth) = &self.bluetooth {
            usage.push(("NSBluetoothAlwaysUsageDescription", &bluetooth.reason));
        }
        if let Some(network) = &self.local_network {
            usage.push(("NSLocalNetworkUsageDescription", &network.reason));
        }
        usage
    }
}

/// Adds `name`, keeping the highest API level when it is there already.
fn merge(manifest: &mut BTreeMap<String, AndroidPermission>, name: String, max_sdk: Option<u32>) {
    manifest
        .entry(name)
        .and_modify(|declared| {
            declared.max_sdk = declared.max_sdk.zip(max_sdk).map(|(a, b)| a.max(b))
        })
        .or_insert(AndroidPermission {
            max_sdk,
            never_for_location: false,
        });
}

/// `_name._tcp` or `_name._udp`.
fn is_bonjour_service(service: &str) -> bool {
    let name = service
        .strip_suffix("._tcp")
        .or_else(|| service.strip_suffix("._udp"))
        .and_then(|service| service.strip_prefix('_'));
    name.is_some_and(|name| crate::config::is_word(name, "-"))
}
