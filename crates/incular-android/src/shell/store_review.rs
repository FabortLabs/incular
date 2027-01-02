//! Google Play's review prompt, which Kotlin's `dev.incular.review.StoreReview`
//! asks for.

use super::java::{self, JavaClass};
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceReply, post_to_ui_thread},
    store_review::{Capabilities, install_host},
};
use jni_sys::{JNIEnv, jboolean, jclass};
use std::{cell::RefCell, collections::VecDeque, ffi::c_void};

static STORE: JavaClass = JavaClass::new();

thread_local! {
    static WAITING: RefCell<VecDeque<DeviceReply<()>>> = RefCell::default();
}

/// Registers the natives of `StoreReview`; false when the class is missing.
///
/// # Safety
///
/// `env` is the calling thread's environment, inside `JNI_OnLoad`.
pub(super) unsafe fn register(env: *mut JNIEnv) -> bool {
    let methods = [java::method(
        c"nativeAnswer",
        c"(Z)V",
        native_answer as *mut c_void,
    )];
    // SAFETY: guaranteed by the caller; the signature is `native_answer`'s.
    unsafe { STORE.load(env, c"dev/incular/review/StoreReview", &methods) }
}

pub(super) fn install() {
    install_host(Capabilities::new(CapabilitySupport::Supported), |reply| {
        post_to_ui_thread(|| {
            WAITING.with_borrow_mut(|waiting| waiting.push_back(reply));
            STORE.call_void(c"request", c"()V", &[]);
        });
    });
}

extern "system" fn native_answer(_env: *mut JNIEnv, _class: jclass, asked: jboolean) {
    let reply = WAITING.with_borrow_mut(VecDeque::pop_front);
    if let Some(reply) = reply {
        reply.send(if asked != 0 {
            Ok(())
        } else {
            Err(DeviceError::Unavailable)
        });
    }
}
