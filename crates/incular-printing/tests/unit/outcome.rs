//! The systems' codes.

use crate::{
    PrintOutcome,
    outcome::{android_state, is_windows_cancel, portal_error, portal_response},
};
use incular_platform::device::DeviceError;

#[test]
fn only_a_job_in_the_queue_is_sent_on_android() {
    // Created, but never confirmed.
    assert_eq!(android_state(1), Ok(PrintOutcome::Unknown));
    for in_queue in 2..=5 {
        assert_eq!(android_state(in_queue), Ok(PrintOutcome::Sent));
    }
    assert!(matches!(
        android_state(6),
        Err(DeviceError::Platform { code: 6, .. })
    ));
    assert_eq!(android_state(7), Ok(PrintOutcome::Cancelled));
}

#[test]
fn the_portal_tells_cancelled_from_failed() {
    assert_eq!(portal_response(0), Ok(PrintOutcome::Sent));
    assert_eq!(portal_response(1), Ok(PrintOutcome::Cancelled));
    for failed in [2, 3] {
        assert!(matches!(
            portal_response(failed),
            Err(DeviceError::Platform { .. })
        ));
    }
}

#[test]
fn a_desktop_without_a_print_portal_is_unavailable() {
    for name in [
        "org.freedesktop.DBus.Error.ServiceUnknown",
        "org.freedesktop.DBus.Error.UnknownMethod",
        "org.freedesktop.DBus.Error.UnknownInterface",
        "org.freedesktop.DBus.Error.Spawn.ServiceNotFound",
    ] {
        assert_eq!(portal_error(name, String::new()), DeviceError::Unavailable);
    }
    let other = portal_error("org.freedesktop.portal.Error.Failed", "no paper".into());
    assert!(matches!(other, DeviceError::Platform { message, .. } if message.contains("no paper")));
}

#[test]
fn windows_reports_a_cancelled_job_as_an_error() {
    // HRESULT_FROM_WIN32(ERROR_PRINT_CANCELLED).
    assert!(is_windows_cancel(0x8007_003F_u32.cast_signed()));
    // E_FAIL.
    assert!(!is_windows_cancel(0x8000_4005_u32.cast_signed()));
    assert!(!is_windows_cancel(0));
}
