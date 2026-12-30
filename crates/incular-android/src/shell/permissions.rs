//! Answers `incular_platform::permissions` on the main thread. Kotlin's
//! `Permissions` talks to Android.

use super::java;
use crate::permissions::{
    PromptQueue, SETTINGS_ONLY, permission_code, permission_from_code, permission_status,
};
use incular_platform::{
    device::DeviceError,
    permissions::{Permission, PermissionRequest, PermissionStatus, install_host},
};
use incular_runtime::RuntimeWake;
use jni_sys::{JNIEnv, jclass, jint};
use std::{
    cell::RefCell,
    sync::{Arc, Mutex, PoisonError},
};

static REQUESTS: Mutex<Vec<PermissionRequest>> = Mutex::new(Vec::new());

thread_local! {
    static PROMPTS: RefCell<PromptQueue> = RefCell::default();
}

/// Takes requests from any thread; `wake` leads to [`answer`].
pub(super) fn install(wake: Arc<dyn RuntimeWake>) {
    install_host(move |request| {
        REQUESTS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request);
        wake.wake();
    });
}

/// Answers what was asked since the last call.
pub(super) fn answer() {
    let requests = std::mem::take(&mut *REQUESTS.lock().unwrap_or_else(PoisonError::into_inner));
    for request in requests {
        match request {
            PermissionRequest::Status { permission, reply } => reply.send(status(permission)),
            PermissionRequest::Prompt { permission, reply } => {
                PROMPTS.with_borrow_mut(|prompts| prompts.add(permission, reply));
            }
            PermissionRequest::OpenSettings { reply, .. } => {
                reply.send(if java::call_bool(c"openAppSettings", c"()Z", &[]) {
                    Ok(())
                } else {
                    Err(DeviceError::Unavailable)
                });
            }
        }
    }
    open_prompts();
}

/// Works through the queue until a prompt is on screen. Kotlin and the
/// callers may call back in, so the queue is not borrowed meanwhile.
fn open_prompts() {
    while let Some(permission) = PROMPTS.with_borrow_mut(PromptQueue::open_next) {
        if let Some(result) = prompt(permission).transpose() {
            close(permission, &result);
        }
    }
}

fn close(permission: Permission, result: &Result<PermissionStatus, DeviceError>) {
    for reply in PROMPTS.with_borrow_mut(|prompts| prompts.close(permission)) {
        reply.send(result.clone());
    }
}

/// Opens the prompt, or returns the status when there is nothing to ask.
fn prompt(permission: Permission) -> Result<Option<PermissionStatus>, DeviceError> {
    let code = permission_code(permission).ok_or(DeviceError::Unsupported)?;
    let flags = flags(code)?;
    let status = permission_status(permission, flags)?;
    if status == PermissionStatus::Granted || flags & SETTINGS_ONLY != 0 {
        Ok(Some(status))
    } else if java::call_bool(c"requestPermission", c"(I)Z", &[java::Arg::Int(code)]) {
        Ok(None)
    } else {
        Err(DeviceError::Unavailable)
    }
}

fn status(permission: Permission) -> Result<PermissionStatus, DeviceError> {
    let code = permission_code(permission).ok_or(DeviceError::Unsupported)?;
    permission_status(permission, flags(code)?)
}

fn flags(code: i32) -> Result<i32, DeviceError> {
    java::call_int(c"permissionFlags", c"(I)I", &[java::Arg::Int(code)])
        .ok_or(DeviceError::Unavailable)
}

/// The prompt for the permission `code` closed, or never will.
pub(super) extern "system" fn native_result(_env: *mut JNIEnv, _class: jclass, code: jint) {
    if let Some(permission) = permission_from_code(code) {
        close(permission, &status(permission));
        open_prompts();
    }
}
