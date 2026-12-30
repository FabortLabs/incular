//! What the systems' answers mean. Kept apart from the calls, and built on
//! every system, so that every host tests all of them.

// Each system uses only its own answers.
#![allow(dead_code)]

use crate::PrintOutcome;
use incular_platform::device::DeviceError;

/// `PrintJobInfo.STATE_*`, once Android has closed its print window.
pub(crate) fn android_state(state: i32) -> Result<PrintOutcome, DeviceError> {
    match state {
        // QUEUED, STARTED, BLOCKED, COMPLETED. A blocked job waits for the
        // printer.
        2..=5 => Ok(PrintOutcome::Sent),
        // FAILED.
        6 => Err(platform(6, "Android could not print the document".into())),
        // CANCELED.
        7 => Ok(PrintOutcome::Cancelled),
        // CREATED: the window went away without a decision.
        _ => Ok(PrintOutcome::Unknown),
    }
}

/// The first number of `org.freedesktop.portal.Request::Response`.
pub(crate) fn portal_response(response: u32) -> Result<PrintOutcome, DeviceError> {
    match response {
        0 => Ok(PrintOutcome::Sent),
        1 => Ok(PrintOutcome::Cancelled),
        code => Err(platform(
            code.into(),
            "the desktop's print window ended with an error".into(),
        )),
    }
}

/// A D-Bus error of the desktop portal, or of the bus on its behalf.
pub(crate) fn portal_error(name: &str, message: String) -> DeviceError {
    match name {
        "org.freedesktop.DBus.Error.ServiceUnknown"
        | "org.freedesktop.DBus.Error.NameHasNoOwner"
        // The portal runs, but this desktop gave it nothing to print with.
        | "org.freedesktop.DBus.Error.UnknownInterface"
        | "org.freedesktop.DBus.Error.UnknownMethod"
        | "org.freedesktop.DBus.Error.UnknownObject"
        | "org.freedesktop.DBus.Error.NoReply"
        | "org.freedesktop.DBus.Error.Disconnected"
        | "org.freedesktop.portal.Error.NotFound" => DeviceError::Unavailable,
        // The portal is installed but does not start.
        _ if name.starts_with("org.freedesktop.DBus.Error.Spawn.") => DeviceError::Unavailable,
        _ => platform(0, format!("{name}: {message}")),
    }
}

/// Whether an `HRESULT` of Windows says that the user stopped the job, such as
/// in the window where "Microsoft Print to PDF" asks for a file.
pub(crate) fn is_windows_cancel(code: i32) -> bool {
    // E_ABORT, and the Win32 errors PRINT_CANCELLED and CANCELLED.
    const CANCELS: [u32; 3] = [0x8000_4004, 0x8007_003F, 0x8007_04C7];
    CANCELS.contains(&code.cast_unsigned())
}

pub(crate) fn platform(code: i64, message: String) -> DeviceError {
    DeviceError::Platform { code, message }
}
