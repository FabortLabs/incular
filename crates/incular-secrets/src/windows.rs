//! One file for each secret, encrypted by Windows with a key of the user's
//! account. The Credential Manager would take only 2,560 bytes.

use crate::{SecretCapabilities, SecretRequest, Secrets, platform_error, queue};
use incular_platform::{
    CapabilitySupport::Supported,
    application_data_local_directory,
    device::{DeviceError, spawn_blocking},
};
use std::{
    fs::{self, File},
    io::{self, ErrorKind, Write as _},
    path::PathBuf,
};
use windows::{
    Win32::{
        Foundation::{ERROR_INVALID_DATA, HLOCAL, LocalFree, NTE_BAD_KEY_STATE},
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    },
    core::PCWSTR,
};

pub(crate) fn capabilities() -> SecretCapabilities {
    SecretCapabilities {
        store: Supported,
        system_store: Supported,
    }
}

pub(crate) fn answer(request: SecretRequest) {
    if let Some(turn) = queue::push(request) {
        // The future only says when the work ended.
        drop(spawn_blocking(move || {
            turn.answer();
            Ok(())
        }));
    }
}

fn directory(store: &Secrets) -> Result<PathBuf, DeviceError> {
    application_data_local_directory(store.id())
        .map(|data| data.join("secrets").join(file_name(store.name())))
        .ok_or(DeviceError::Unavailable)
}

/// In hexadecimal digits, because Windows ignores case and refuses some names.
fn file_name(name: &str) -> String {
    name.bytes().map(|byte| format!("{byte:02x}")).collect()
}

fn file(store: &Secrets, key: &str) -> Result<PathBuf, DeviceError> {
    Ok(directory(store)?.join(file_name(key)))
}

pub(crate) fn get(store: &Secrets, key: &str) -> Result<Option<Vec<u8>>, DeviceError> {
    let Some(encrypted) = found(fs::read(file(store, key)?))? else {
        return Ok(None);
    };
    match decrypt(&encrypted) {
        Ok(value) => Ok(Some(value)),
        // An administrator reset the password, or the file came from another
        // account. Nothing brings the value back.
        Err(error)
            if [NTE_BAD_KEY_STATE, ERROR_INVALID_DATA.to_hresult()].contains(&error.code()) =>
        {
            Ok(None)
        }
        Err(error) => Err(windows_error(&error)),
    }
}

pub(crate) fn set(store: &Secrets, key: &str, value: &[u8]) -> Result<(), DeviceError> {
    let encrypted = encrypt(value).map_err(|error| windows_error(&error))?;
    let file = file(store, key)?;
    fs::create_dir_all(directory(store)?).map_err(file_error)?;
    // The old value stays until the new one is on the disk.
    let new = file.with_extension("new");
    File::create(&new)
        .and_then(|mut file| {
            file.write_all(&encrypted)?;
            file.sync_all()
        })
        .map_err(file_error)?;
    fs::rename(new, file).map_err(file_error)
}

pub(crate) fn remove(store: &Secrets, key: &str) -> Result<(), DeviceError> {
    found(fs::remove_file(file(store, key)?)).map(drop)
}

pub(crate) fn clear(store: &Secrets) -> Result<(), DeviceError> {
    found(fs::remove_dir_all(directory(store)?)).map(drop)
}

fn blob(data: &[u8]) -> windows::core::Result<CRYPT_INTEGER_BLOB> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: data.len().try_into()?,
        // Windows only reads it.
        pbData: data.as_ptr().cast_mut(),
    })
}

fn encrypt(value: &[u8]) -> windows::core::Result<Vec<u8>> {
    let mut encrypted = CRYPT_INTEGER_BLOB::default();
    // SAFETY: the input is valid during the call, which fills the output.
    unsafe {
        CryptProtectData(
            &blob(value)?,
            PCWSTR::null(),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut encrypted,
        )?;
    }
    Ok(take(encrypted))
}

fn decrypt(encrypted: &[u8]) -> windows::core::Result<Vec<u8>> {
    let mut value = CRYPT_INTEGER_BLOB::default();
    // SAFETY: the input is valid during the call, which fills the output.
    unsafe {
        CryptUnprotectData(
            &blob(encrypted)?,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut value,
        )?;
    }
    Ok(take(value))
}

fn take(output: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    if output.pbData.is_null() {
        return Vec::new();
    }
    // SAFETY: Windows allocated `cbData` bytes there with `LocalAlloc` and
    // leaves them to the caller, who frees them once.
    unsafe {
        let data = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(output.pbData.cast())));
        data
    }
}

fn found<T>(result: io::Result<T>) -> Result<Option<T>, DeviceError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(file_error(error)),
    }
}

fn file_error(error: io::Error) -> DeviceError {
    platform_error(
        error.raw_os_error().unwrap_or_default().into(),
        error.to_string(),
    )
}

fn windows_error(error: &windows::core::Error) -> DeviceError {
    platform_error(error.code().0.into(), error.message())
}
