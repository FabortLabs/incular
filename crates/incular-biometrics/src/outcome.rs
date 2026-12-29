//! What the systems' answers mean. Kept apart from the calls, so that every
//! host tests all of them.

#![cfg_attr(test, allow(dead_code))]

use crate::BiometricError;
use incular_platform::device::DeviceError;

/// The user or an administrator does not let the app use the sensor.
#[cfg(any(
    target_os = "ios",
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    test
))]
pub(crate) const REFUSED: BiometricError = BiometricError::Device(DeviceError::PermissionDenied {
    permission: incular_platform::permissions::Permission::Biometrics,
    can_ask_again: false,
});

#[cfg(any(not(target_arch = "wasm32"), test))]
const UNAVAILABLE: BiometricError = BiometricError::Device(DeviceError::Unavailable);

/// `BiometricPrompt.BIOMETRIC_ERROR_*`.
#[cfg(any(target_os = "android", test))]
pub(crate) fn android_error(code: i32, message: String) -> BiometricError {
    match code {
        // HW_UNAVAILABLE, HW_NOT_PRESENT, SECURITY_UPDATE_REQUIRED.
        1 | 12 | 15 => UNAVAILABLE,
        // UNABLE_TO_PROCESS.
        2 => BiometricError::NotRecognized,
        // TIMEOUT, CANCELED, USER_CANCELED, NEGATIVE_BUTTON.
        3 | 5 | 10 | 13 => BiometricError::Cancelled,
        // LOCKOUT, LOCKOUT_PERMANENT.
        7 | 9 => BiometricError::LockedOut,
        // NO_BIOMETRICS, NO_DEVICE_CREDENTIAL.
        11 | 14 => BiometricError::NotEnrolled,
        _ => platform(code.into(), message),
    }
}

/// `LAError`. `is_face_id` is the sensor the device has.
#[cfg(any(target_os = "ios", target_os = "macos", test))]
pub(crate) fn apple_error(code: isize, is_face_id: bool, message: String) -> BiometricError {
    match code {
        // authenticationFailed.
        -1 => BiometricError::NotRecognized,
        // userCancel, userFallback, systemCancel, appCancel, invalidContext.
        -2 | -3 | -4 | -9 | -10 => BiometricError::Cancelled,
        // passcodeNotSet, biometryNotEnrolled.
        -5 | -7 => BiometricError::NotEnrolled,
        // biometryNotAvailable: Face ID is there, but not for this app.
        -6 if is_face_id => REFUSED,
        // biometryNotAvailable, biometryNotPaired, biometryDisconnected,
        // notInteractive.
        -6 | -11 | -12 | -13 | -1004 => UNAVAILABLE,
        // biometryLockout.
        -8 => BiometricError::LockedOut,
        _ => platform(code as i64, message),
    }
}

/// `UserConsentVerificationResult`.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn windows_result(result: i32) -> Result<(), BiometricError> {
    Err(match result {
        0 => return Ok(()),
        1 => UNAVAILABLE,
        2 => BiometricError::NotEnrolled,
        3 => REFUSED,
        4 => DeviceError::Busy.into(),
        5 => BiometricError::LockedOut,
        6 => BiometricError::Cancelled,
        _ => platform(result.into(), "unknown answer of Windows Hello".into()),
    })
}

/// What `VerifyStatus` of fprintd says about the scan under way.
#[cfg(any(target_os = "linux", test))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Scan {
    Matched,
    /// This finger does not match. fprintd ends the scan.
    NoMatch,
    /// fprintd could not read the finger and goes on.
    Again,
    Failed(BiometricError),
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn fprintd_scan(status: &str, done: bool) -> Scan {
    match status {
        "verify-match" => Scan::Matched,
        "verify-no-match" => Scan::NoMatch,
        "verify-disconnected" => Scan::Failed(UNAVAILABLE),
        _ if !done => Scan::Again,
        _ => Scan::Failed(platform(0, status.into())),
    }
}

/// A D-Bus error of fprintd, or of the bus on its behalf.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn fprintd_error(name: &str, message: String) -> BiometricError {
    match name {
        "net.reactivated.Fprint.Error.NoEnrolledPrints" => BiometricError::NotEnrolled,
        "net.reactivated.Fprint.Error.AlreadyInUse" => DeviceError::Busy.into(),
        "net.reactivated.Fprint.Error.PermissionDenied"
        | "org.freedesktop.DBus.Error.AccessDenied" => REFUSED,
        "net.reactivated.Fprint.Error.NoSuchDevice"
        | "org.freedesktop.DBus.Error.ServiceUnknown"
        | "org.freedesktop.DBus.Error.NameHasNoOwner" => UNAVAILABLE,
        // fprintd is installed but does not start.
        _ if name.starts_with("org.freedesktop.DBus.Error.Spawn.") => UNAVAILABLE,
        _ => platform(0, format!("{name}: {message}")),
    }
}

/// The name of a `DOMException` that WebAuthn throws.
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn webauthn_error(name: &str, message: String) -> BiometricError {
    match name {
        // Browsers do not tell a closed prompt from most other failures.
        "NotAllowedError" | "AbortError" | "TimeoutError" => BiometricError::Cancelled,
        // Nothing on this device checks its user.
        "ConstraintError" => BiometricError::NotEnrolled,
        // An address without a name, such as 192.168.0.2, or a device without
        // the usual keys.
        "SecurityError" | "NotSupportedError" => DeviceError::Unsupported.into(),
        _ => platform(0, format!("{name}: {message}")),
    }
}

/// Whether the browser's authenticator data says that the device checked its
/// user, not only that somebody touched it.
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn is_user_verified(data: &[u8]) -> bool {
    // After the hash of the site's name.
    const FLAGS: usize = 32;
    const USER_VERIFIED: u8 = 1 << 2;
    data.get(FLAGS)
        .is_some_and(|flags| flags & USER_VERIFIED != 0)
}

fn platform(code: i64, message: String) -> BiometricError {
    DeviceError::Platform { code, message }.into()
}
