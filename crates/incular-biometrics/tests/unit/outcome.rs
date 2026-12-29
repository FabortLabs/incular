//! The systems' codes. Only the one code for success may let the user pass.

use crate::{
    BiometricError,
    outcome::{
        REFUSED, Scan, android_error, apple_error, fprintd_error, fprintd_scan, windows_result,
    },
};
use incular_platform::device::DeviceError;

fn is_platform(error: &BiometricError) -> bool {
    matches!(error, BiometricError::Device(DeviceError::Platform { .. }))
}

const UNAVAILABLE: BiometricError = BiometricError::Device(DeviceError::Unavailable);

#[test]
fn android_errors_name_what_an_app_can_act_on() {
    let read = |code| android_error(code, "text".into());
    assert_eq!(read(1), UNAVAILABLE);
    assert_eq!(read(5), BiometricError::Cancelled);
    assert_eq!(read(7), BiometricError::LockedOut);
    assert_eq!(read(9), BiometricError::LockedOut);
    assert_eq!(read(10), BiometricError::Cancelled);
    assert_eq!(read(11), BiometricError::NotEnrolled);
    assert_eq!(read(12), UNAVAILABLE);
    assert_eq!(read(14), BiometricError::NotEnrolled);
    // Of the vendor, or of a later Android.
    assert!(is_platform(&read(8)));
    assert!(is_platform(&read(1000)));
}

#[test]
fn apple_errors_tell_a_refused_face_id_from_a_missing_sensor() {
    let read = |code| apple_error(code, false, "text".into());
    assert_eq!(read(-1), BiometricError::NotRecognized);
    assert_eq!(read(-2), BiometricError::Cancelled);
    assert_eq!(read(-4), BiometricError::Cancelled);
    assert_eq!(read(-5), BiometricError::NotEnrolled);
    assert_eq!(read(-6), UNAVAILABLE);
    assert_eq!(apple_error(-6, true, "text".into()), REFUSED);
    assert_eq!(read(-7), BiometricError::NotEnrolled);
    assert_eq!(read(-8), BiometricError::LockedOut);
    assert!(is_platform(&read(-9999)));
}

#[test]
fn windows_lets_only_a_verified_user_pass() {
    assert_eq!(windows_result(0), Ok(()));
    for code in (-1..=20).filter(|code| *code != 0) {
        assert!(windows_result(code).is_err(), "{code}");
    }
    assert_eq!(windows_result(5), Err(BiometricError::LockedOut));
    assert_eq!(windows_result(6), Err(BiometricError::Cancelled));
}

#[test]
fn a_badly_read_finger_does_not_end_the_scan() {
    for status in [
        "verify-retry-scan",
        "verify-swipe-too-short",
        "verify-finger-not-centered",
        "verify-remove-and-retry",
    ] {
        assert_eq!(fprintd_scan(status, false), Scan::Again);
    }
    assert_eq!(fprintd_scan("verify-match", true), Scan::Matched);
    assert_eq!(fprintd_scan("verify-no-match", true), Scan::NoMatch);
    assert_eq!(
        fprintd_scan("verify-disconnected", true),
        Scan::Failed(UNAVAILABLE)
    );
    assert!(matches!(
        fprintd_scan("verify-unknown-error", true),
        Scan::Failed(_)
    ));
}

#[test]
fn a_missing_fprintd_is_a_missing_sensor() {
    let read = |name| fprintd_error(name, "text".into());
    for name in [
        "org.freedesktop.DBus.Error.ServiceUnknown",
        "org.freedesktop.DBus.Error.Spawn.ServiceNotFound",
        "net.reactivated.Fprint.Error.NoSuchDevice",
    ] {
        assert_eq!(read(name), UNAVAILABLE);
    }
    assert_eq!(
        read("net.reactivated.Fprint.Error.AlreadyInUse"),
        BiometricError::Device(DeviceError::Busy)
    );
    assert_eq!(
        read("net.reactivated.Fprint.Error.PermissionDenied"),
        REFUSED
    );
    assert_eq!(
        read("net.reactivated.Fprint.Error.NoEnrolledPrints"),
        BiometricError::NotEnrolled
    );
    assert!(is_platform(&read("net.reactivated.Fprint.Error.Internal")));
}
