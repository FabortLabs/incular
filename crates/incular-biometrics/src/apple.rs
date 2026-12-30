//! `LAContext`: Touch ID and Face ID, and the passcode or password behind
//! them. The system shows the prompt.

use crate::{
    BiometricCapabilities, BiometricError, BiometricRequest, BiometricStatus, VerifyOptions,
    VerifyReply, outcome::apple_error,
};
use block2::RcBlock;
use incular_platform::{
    CapabilitySupport::{Supported, Unsupported},
    device::{DeviceError, post_to_ui_thread},
};
use objc2::{rc::Retained, runtime::Bool};
use objc2_foundation::{NSError, NSString};
use objc2_local_authentication::{LABiometryType, LAContext, LAPolicy};
use std::cell::{Cell, RefCell};

pub(crate) const CAPABILITIES: BiometricCapabilities = BiometricCapabilities {
    verify: Supported,
    biometrics_only: Supported,
    // Touch ID does, but Face ID scans at once, without a word.
    shows_reason: if cfg!(target_os = "ios") {
        Unsupported
    } else {
        Supported
    },
};

thread_local! {
    /// The contexts of the open prompts, on the main thread. A prompt closes
    /// when its context goes away.
    static OPEN: RefCell<Vec<(u64, Retained<LAContext>)>> = const { RefCell::new(Vec::new()) };
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

pub(crate) fn answer(request: BiometricRequest) {
    post_to_ui_thread(move || match request {
        BiometricRequest::Status { reply } => reply.send(status()),
        BiometricRequest::Verify { options, reply } => verify(&options, reply),
    });
}

/// An iPhone with Face ID refuses an app that does not say why it asks. The
/// others are checked too, so that a missing text shows on any device.
fn check_declared() -> Result<(), DeviceError> {
    #[cfg(target_os = "ios")]
    if objc2_foundation::NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&NSString::from_str("NSFaceIDUsageDescription"))
        .is_none()
    {
        return Err(DeviceError::NotDeclared {
            permission: incular_platform::permissions::Permission::Biometrics,
            add: "NSFaceIDUsageDescription, the reason to show the user, to `info` under [ios] in \
                  Incular.toml",
        });
    }
    Ok(())
}

/// Whether `policy` could be asked for now.
fn can_evaluate(context: &LAContext, policy: LAPolicy) -> Result<(), BiometricError> {
    // SAFETY: a plain query, on the main thread and outside a reply block.
    unsafe { context.canEvaluatePolicy_error(policy) }.map_err(|error| {
        // SAFETY: a plain getter, valid after `canEvaluatePolicy`.
        let is_face_id = unsafe { context.biometryType() } == LABiometryType::FaceID;
        read(&error, is_face_id)
    })
}

fn read(error: &NSError, is_face_id: bool) -> BiometricError {
    apple_error(
        error.code(),
        is_face_id,
        error.localizedDescription().to_string(),
    )
}

fn status() -> Result<BiometricStatus, DeviceError> {
    check_declared()?;
    // SAFETY: a plain constructor.
    let context = unsafe { LAContext::new() };
    let error = match can_evaluate(&context, LAPolicy::DeviceOwnerAuthenticationWithBiometrics) {
        Ok(()) => return Ok(BiometricStatus::Ready),
        Err(error) => error,
    };
    if can_evaluate(&context, LAPolicy::DeviceOwnerAuthentication).is_ok() {
        return Ok(BiometricStatus::ScreenLockOnly);
    }
    Ok(match error {
        BiometricError::NotEnrolled => BiometricStatus::NotEnrolled,
        _ => BiometricStatus::Unavailable,
    })
}

fn verify(options: &VerifyOptions, reply: VerifyReply) {
    // SAFETY: a plain constructor.
    let context = unsafe { LAContext::new() };
    let policy = if options.is_biometrics_only() {
        // Otherwise the prompt offers a password that nothing would check.
        // SAFETY: a plain setter.
        unsafe { context.setLocalizedFallbackTitle(Some(&NSString::new())) };
        LAPolicy::DeviceOwnerAuthenticationWithBiometrics
    } else {
        LAPolicy::DeviceOwnerAuthentication
    };
    let ready = check_declared()
        .map_err(BiometricError::from)
        .and_then(|()| can_evaluate(&context, policy));
    if let Err(error) = ready {
        return reply.send(Err(error));
    }

    let id = NEXT.replace(NEXT.get() + 1);
    OPEN.with_borrow_mut(|open| open.push((id, context.clone())));
    reply.on_cancel(move || post_to_ui_thread(move || close(id)));

    // Called once, on a thread of the system.
    let reply = Cell::new(Some(reply));
    let done = RcBlock::new(move |verified: Bool, error: *mut NSError| {
        if let Some(reply) = reply.take() {
            // SAFETY: null, or an error that lives through this call.
            let error = unsafe { error.as_ref() };
            reply.send(match error {
                None if verified.as_bool() => Ok(()),
                None => Err(BiometricError::NotRecognized),
                Some(error) => Err(read(error, false)),
            });
        }
        post_to_ui_thread(move || close(id));
    });
    // SAFETY: the reason is not empty, and the block may run on any thread:
    // everything it holds may move there.
    unsafe {
        context.evaluatePolicy_localizedReason_reply(
            policy,
            &NSString::from_str(options.reason()),
            &done,
        );
    }
}

fn close(id: u64) {
    let context = OPEN.with_borrow_mut(|open| {
        let index = open.iter().position(|(open, _)| *open == id)?;
        Some(open.swap_remove(index).1)
    });
    if let Some(context) = context {
        // SAFETY: closes the prompt, if it is still there.
        unsafe { context.invalidate() };
    }
}
