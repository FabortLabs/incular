//! The keychain: on iOS the app's own part of it, on macOS the user's login
//! keychain.

use crate::{SecretCapabilities, SecretRequest, Secrets, platform_error, queue};
use incular_platform::{
    CapabilitySupport::Supported,
    device::{DeviceError, spawn_blocking},
};
use security_framework::{
    base::Error,
    item::{ItemClass, ItemSearchOptions},
    passwords::{PasswordOptions, delete_generic_password, generic_password},
};

pub(crate) fn capabilities() -> SecretCapabilities {
    SecretCapabilities {
        store: Supported,
        system_store: Supported,
    }
}

const USER_CANCELED: i32 = -128;
const NOT_AVAILABLE: i32 = -25291;
const ITEM_NOT_FOUND: i32 = -25300;
/// The device was not unlocked since it started, or the keychain is locked
/// and may not ask.
const INTERACTION_NOT_ALLOWED: i32 = -25308;

pub(crate) fn answer(request: SecretRequest) {
    if let Some(turn) = queue::push(request) {
        // The future only says when the work ended.
        drop(spawn_blocking(move || {
            turn.answer();
            Ok(())
        }));
    }
}

fn service(store: &Secrets) -> String {
    format!("{}/{}", store.id(), store.name())
}

pub(crate) fn get(store: &Secrets, key: &str) -> Result<Option<Vec<u8>>, DeviceError> {
    found(generic_password(PasswordOptions::new_generic_password(
        &service(store),
        key,
    )))
}

#[cfg(target_os = "macos")]
pub(crate) fn set(store: &Secrets, key: &str, value: &[u8]) -> Result<(), DeviceError> {
    security_framework::passwords::set_generic_password(&service(store), key, value)
        .map_err(keychain_error)
}

/// Work in the background may read the value while the device is locked. It
/// goes into no backup for another device.
#[cfg(target_os = "ios")]
pub(crate) fn set(store: &Secrets, key: &str, value: &[u8]) -> Result<(), DeviceError> {
    use core_foundation::data::CFData;
    use security_framework::{
        access_control::{ProtectionMode, SecAccessControl},
        item::{ItemUpdateOptions, ItemUpdateValue, update_item},
        passwords::set_generic_password_options,
    };

    let service = service(store);
    let mut item = ItemSearchOptions::new();
    item.class(ItemClass::generic_password())
        .service(&service)
        .account(key);
    let mut update = ItemUpdateOptions::new();
    update.set_value(ItemUpdateValue::Data(CFData::from_buffer(value)));
    if found(update_item(&item, &update))?.is_some() {
        return Ok(());
    }
    let protection = SecAccessControl::create_with_protection(
        Some(ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly),
        0,
    )
    .map_err(keychain_error)?;
    let mut options = PasswordOptions::new_generic_password(&service, key);
    options.set_access_control(protection);
    set_generic_password_options(value, options).map_err(keychain_error)
}

pub(crate) fn remove(store: &Secrets, key: &str) -> Result<(), DeviceError> {
    found(delete_generic_password(&service(store), key)).map(drop)
}

pub(crate) fn clear(store: &Secrets) -> Result<(), DeviceError> {
    let mut items = ItemSearchOptions::new();
    items
        .class(ItemClass::generic_password())
        .service(&service(store));
    // One call may delete only one of them.
    while found(items.delete())?.is_some() {}
    Ok(())
}

fn found<T>(result: Result<T, Error>) -> Result<Option<T>, DeviceError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.code() == ITEM_NOT_FOUND => Ok(None),
        Err(error) => Err(keychain_error(error)),
    }
}

fn keychain_error(error: Error) -> DeviceError {
    match error.code() {
        USER_CANCELED | NOT_AVAILABLE | INTERACTION_NOT_ALLOWED => DeviceError::Unavailable,
        code => platform_error(code.into(), error.to_string()),
    }
}
