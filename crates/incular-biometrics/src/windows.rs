//! Windows Hello, for the app's window. It asks for a face, a finger or the
//! PIN, as the user prefers, and does not tell which it was.

use crate::{
    BiometricCapabilities, BiometricError, BiometricRequest, BiometricStatus, VerifyOptions,
    VerifyReply, outcome::windows_result,
};
use incular_platform::{
    CapabilitySupport::{Supported, Unsupported},
    device::{DeviceError, DeviceReply, post_to_ui_thread},
};
use windows::{
    Security::Credentials::UI::{
        UserConsentVerificationResult, UserConsentVerifier, UserConsentVerifierAvailability,
    },
    Win32::{
        Foundation::{HWND, LPARAM},
        System::{Threading::GetCurrentThreadId, WinRT::IUserConsentVerifierInterop},
        UI::{
            Input::KeyboardAndMouse::GetActiveWindow,
            WindowsAndMessaging::{EnumThreadWindows, IsWindowVisible},
        },
    },
    core::{BOOL, HSTRING, factory},
};
use windows_future::IAsyncOperation;

pub(crate) const CAPABILITIES: BiometricCapabilities = BiometricCapabilities {
    verify: Supported,
    biometrics_only: Unsupported,
    system_prompt: Supported,
};

pub(crate) fn answer(request: BiometricRequest) {
    match request {
        BiometricRequest::Status { reply } => status(reply),
        BiometricRequest::Verify { options, reply } if options.is_biometrics_only() => {
            reply.send(Err(DeviceError::Unsupported.into()));
        }
        BiometricRequest::Verify { options, reply } => {
            post_to_ui_thread(move || verify(&options, reply));
        }
    }
}

fn status(reply: DeviceReply<BiometricStatus>) {
    match UserConsentVerifier::CheckAvailabilityAsync() {
        // Should Windows refuse the callback, the dropped reply answers.
        Ok(asked) => {
            let _ = asked.when(move |availability| {
                reply.send(availability.map_err(platform_error).and_then(read_status));
            });
        }
        Err(error) => reply.send(Err(platform_error(error))),
    }
}

fn read_status(
    availability: UserConsentVerifierAvailability,
) -> Result<BiometricStatus, DeviceError> {
    match availability {
        UserConsentVerifierAvailability::Available => Ok(BiometricStatus::Ready),
        UserConsentVerifierAvailability::NotConfiguredForUser => Ok(BiometricStatus::NotEnrolled),
        UserConsentVerifierAvailability::DeviceBusy => Err(DeviceError::Busy),
        _ => Ok(BiometricStatus::Unavailable),
    }
}

fn verify(options: &VerifyOptions, reply: VerifyReply) {
    let asked = match ask(options.reason()) {
        Ok(asked) => asked,
        Err(error) => return reply.send(Err(error)),
    };
    let prompt = asked.clone();
    reply.on_cancel(move || {
        // Fails when the prompt has closed.
        let _ = prompt.Cancel();
    });
    // Should Windows refuse the callback, the dropped reply answers.
    let _ = asked.when(move |result| {
        reply.send(
            result
                .map_err(|error| platform_error(error).into())
                .and_then(|result| windows_result(result.0)),
        );
    });
}

/// `UserConsentVerifier::RequestVerificationAsync` is not for desktop apps:
/// its prompt can open behind the window.
fn ask(reason: &str) -> Result<IAsyncOperation<UserConsentVerificationResult>, BiometricError> {
    let window = window().ok_or(DeviceError::Unavailable)?;
    let verifier =
        factory::<UserConsentVerifier, IUserConsentVerifierInterop>().map_err(platform_error)?;
    // SAFETY: `window` belongs to this thread, so it cannot close meanwhile.
    unsafe { verifier.RequestVerificationForWindowAsync(window, &HSTRING::from(reason)) }
        .map_err(|error| platform_error(error).into())
}

/// The window the user works in, or any other of the app. On the UI thread.
fn window() -> Option<HWND> {
    unsafe extern "system" fn take_visible(window: HWND, found: LPARAM) -> BOOL {
        // SAFETY: Windows passes a live window.
        if !unsafe { IsWindowVisible(window) }.as_bool() {
            return true.into();
        }
        // SAFETY: `found` is the pointer below, valid during the enumeration.
        unsafe { *(found.0 as *mut Option<HWND>) = Some(window) };
        false.into()
    }

    // SAFETY: no arguments.
    let active = unsafe { GetActiveWindow() };
    if !active.is_invalid() {
        return Some(active);
    }
    let mut found: Option<HWND> = None;
    // SAFETY: the callback only runs during the call and writes a live local.
    // The result only tells whether it stopped early.
    let _ = unsafe {
        EnumThreadWindows(
            GetCurrentThreadId(),
            Some(take_visible),
            LPARAM(&raw mut found as isize),
        )
    };
    found
}

fn platform_error(error: windows::core::Error) -> DeviceError {
    DeviceError::Platform {
        code: i64::from(error.code().0),
        message: error.message(),
    }
}
