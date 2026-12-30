//! What the systems' answers mean. Kept apart from the calls, and built on
//! every system, so that every host tests all of them.

// Each system uses only its own answers.
#![allow(dead_code)]

use crate::BiometricError;
use incular_platform::device::DeviceError;
use std::fmt::Write as _;

/// The user or an administrator does not let the app use the sensor.
pub(crate) const REFUSED: BiometricError = BiometricError::Device(DeviceError::PermissionDenied {
    permission: incular_platform::permissions::Permission::Biometrics,
    can_ask_again: false,
});

const UNAVAILABLE: BiometricError = BiometricError::Device(DeviceError::Unavailable);

/// `BiometricPrompt.BIOMETRIC_ERROR_*`.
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Scan {
    Matched,
    /// This finger does not match. fprintd ends the scan.
    NoMatch,
    /// fprintd could not read the finger and goes on.
    Again,
    Failed(BiometricError),
}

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

/// What a page keeps of its passkey: `<user>:<credential>` in hexadecimal, with
/// `?` in front once a check with it failed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct StoredPasskey {
    /// Whose passkey it is. A new one for the same user takes its place.
    pub(crate) user: Vec<u8>,
    /// `None` until the browser made one.
    pub(crate) credential: Option<Vec<u8>>,
    pub(crate) is_doubted: bool,
}

impl StoredPasskey {
    /// `None` for anything [`Self::to_text`] does not write.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let (is_doubted, text) = match text.strip_prefix('?') {
            Some(text) => (true, text),
            None => (false, text),
        };
        let (user, credential) = text.split_once(':')?;
        Some(Self {
            user: from_hex(user)?,
            credential: from_hex(credential),
            is_doubted,
        })
    }

    pub(crate) fn to_text(&self) -> String {
        let mut text = String::from(if self.is_doubted { "?" } else { "" });
        push_hex(&mut text, &self.user);
        text.push(':');
        push_hex(&mut text, self.credential.as_deref().unwrap_or_default());
        text
    }

    /// The check with it failed. Browsers do not tell a passkey that the user
    /// deleted from a closed prompt. After two failures in a row the next check
    /// makes a new one.
    pub(crate) fn doubt(&mut self) {
        if self.is_doubted {
            self.credential = None;
        }
        self.is_doubted = !self.is_doubted;
    }
}

fn push_hex(text: &mut String, bytes: &[u8]) {
    for byte in bytes {
        // Writing to a `String` can't fail.
        let _ = write!(text, "{byte:02x}");
    }
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    if text.is_empty() || !text.is_ascii() || !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|start| u8::from_str_radix(&text[start..start + 2], 16).ok())
        .collect()
}
