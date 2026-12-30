//! Opens addresses through the shell, and registers the app's schemes in the
//! user's part of the registry. Windows then starts the app with the link as
//! its argument.

use crate::link_command::{Handler, link_command, should_register};
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, spawn_blocking},
    links::{Capabilities, DeclaredLinks, install_host},
};
use windows_sys::Win32::{
    Foundation::{ERROR_SUCCESS, WIN32_ERROR},
    System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
    System::Registry::{
        HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegGetValueW,
        RegSetKeyValueW,
    },
    UI::{
        Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, ShellExecuteW},
        WindowsAndMessaging::SW_SHOWNORMAL,
    },
};

/// Names the app beside the scheme it registered.
const APP_ID: &str = "IncularAppId";

pub(super) fn install(declared: Option<&DeclaredLinks>) {
    let supported = CapabilitySupport::Supported;
    install_host(Capabilities::new(supported, supported), |url, reply| {
        // Starting another program may take a while.
        drop(spawn_blocking(move || {
            // Windows puts the address in quotes on a command line, and one of
            // its own would end them.
            reply.send(open(&url.as_str().replace('"', "%22")));
            Ok(())
        }));
    });
    if let Some(declared) = declared.cloned() {
        drop(spawn_blocking(move || {
            register(&declared);
            Ok(())
        }));
    }
}

/// Opens an address without quotes. Not on the UI thread, which would wait for
/// the program to start.
pub(super) fn open(address: &str) -> Result<(), DeviceError> {
    let address = wide(address);
    // SAFETY: `address` is a NUL-terminated UTF-16 string that outlives the
    // call; the other strings may be null. The shell may use COM objects to
    // open it, which this thread has to be ready for, and every success of
    // that is undone.
    let result = unsafe {
        let ready = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let result = ShellExecuteW(
            0,
            std::ptr::null(),
            address.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
        if ready {
            CoUninitialize();
        }
        result
    };
    // Up to 32 are error codes.
    if result > 32 {
        Ok(())
    } else {
        Err(DeviceError::Unavailable)
    }
}

fn register(declared: &DeclaredLinks) {
    let program = std::env::current_exe().ok();
    let Some(command) = program.as_deref().and_then(link_command) else {
        return;
    };
    let mut changed = false;
    for scheme in declared.schemes() {
        let current = Handler {
            command: read(
                HKEY_CLASSES_ROOT,
                &format!(r"{scheme}\shell\open\command"),
                "",
            ),
            app_id: read(HKEY_CLASSES_ROOT, scheme, APP_ID),
        };
        if !should_register(&current, declared.app_id(), &command, |path| path.exists()) {
            continue;
        }
        if let Err(code) = write_scheme(scheme, declared.app_id(), &command) {
            incular_core::console_error!(
                "Incular: cannot register {scheme}: links with Windows (error {code})"
            );
        }
        changed = true;
    }
    if changed {
        // SAFETY: this event takes no items.
        unsafe {
            SHChangeNotify(
                SHCNE_ASSOCCHANGED as i32,
                SHCNF_IDLIST,
                std::ptr::null(),
                std::ptr::null(),
            );
        }
    }
}

fn write_scheme(scheme: &str, app_id: &str, command: &str) -> Result<(), WIN32_ERROR> {
    let key = format!(r"Software\Classes\{scheme}");
    write(&key, "", &format!("URL:{scheme}"))?;
    write(&key, "URL Protocol", "")?;
    write(&key, APP_ID, app_id)?;
    write(&format!(r"{key}\shell\open\command"), "", command)
}

/// Sets a text value for this user, with the keys it needs. The name "" is the
/// key's default value.
pub(crate) fn write(key: &str, name: &str, value: &str) -> Result<(), WIN32_ERROR> {
    let (key, name, value) = (wide(key), wide(name), wide(value));
    let bytes = u32::try_from(size_of_val(value.as_slice())).unwrap_or(u32::MAX);
    // SAFETY: the strings end with NUL and outlive the call, and `value` has
    // `bytes` bytes.
    let code = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            REG_SZ,
            value.as_ptr().cast(),
            bytes,
        )
    };
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(code)
    }
}

/// A text value, or `None` when there is none, or it is too long for a command.
fn read(root: HKEY, key: &str, name: &str) -> Option<String> {
    let (key, name) = (wide(key), wide(name));
    let mut value = [0_u16; 2048];
    let mut bytes = size_of_val(&value) as u32;
    // SAFETY: the strings end with NUL, and `value` has room for `bytes` bytes.
    // The type may be left out.
    let code = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            value.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if code != ERROR_SUCCESS {
        return None;
    }
    let end = value.iter().position(|unit| *unit == 0)?;
    Some(String::from_utf16_lossy(&value[..end]))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
