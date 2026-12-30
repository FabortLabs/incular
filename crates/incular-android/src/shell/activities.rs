//! Other activities the app opens, and the intents that open the app, for
//! [`crate::native`]. All on the main thread.

use crate::{
    activity_requests::ActivityRequests,
    native::{ActivityResult, Intent, with_env},
};
use incular_platform::device::{DeviceError, DeviceEventHub, DeviceEvents, DeviceReply};
use jni::{
    errors::LogErrorAndDefault,
    jni_sig, jni_str,
    objects::{JObject, JValue},
};
use jni_sys::{JNIEnv, jclass, jint, jobject};
use std::{cell::RefCell, sync::Arc};

thread_local! {
    static REQUESTS: RefCell<ActivityRequests<ActivityResult>> = RefCell::default();
}

static INTENTS: DeviceEventHub<Intent> = DeviceEventHub::keeping_last(INTENT_QUEUE);

/// Intents wait for a slow or late reader; a person opens them one by one.
const INTENT_QUEUE: usize = 16;

pub(crate) fn open(
    make_intent: impl for<'local> FnOnce(
        &mut jni::Env<'local>,
        &JObject<'local>,
    ) -> jni::errors::Result<JObject<'local>>,
    reply: DeviceReply<ActivityResult>,
) {
    let code = REQUESTS.with_borrow_mut(|requests| requests.add(reply));
    let opened = with_env(|env| {
        let Some(activity) = crate::native::activity(env)? else {
            return Ok(false);
        };
        let intent = make_intent(env, &activity)?;
        let class = env.load_class(jni_str!("dev.incular.ActivityResults"))?;
        env.call_static_method(
            class,
            jni_str!("start"),
            jni_sig!("(Landroid/app/Activity;Landroid/content/Intent;I)Z"),
            &[
                JValue::Object(&activity),
                JValue::Object(&intent),
                JValue::Int(code),
            ],
        )?
        .z()
    });
    let error = match opened {
        Ok(true) => return,
        Ok(false) => DeviceError::Unavailable,
        Err(error) => error,
    };
    if let Some(reply) = take(code) {
        reply.send(Err(error));
    }
}

pub(crate) fn intents() -> DeviceEvents<Intent> {
    INTENTS.subscribe(INTENT_QUEUE)
}

fn take(code: i32) -> Option<DeviceReply<ActivityResult>> {
    REQUESTS.with_borrow_mut(|requests| requests.take(code))
}

/// Keeps a Java object beyond the call that brought it; `None` for null.
///
/// # Safety
///
/// `env` is this thread's environment and `object` null or a live reference.
unsafe fn keep(env: *mut JNIEnv, object: jobject) -> Option<Intent> {
    if object.is_null() {
        return None;
    }
    // SAFETY: guaranteed by the caller. The two crates' types name the same
    // pointers, and `JObject` does not delete the reference it wraps.
    let mut env = unsafe { jni::EnvUnowned::from_raw(env.cast()) };
    env.with_env(|env| {
        // SAFETY: as above.
        let object = unsafe { JObject::from_raw(env, object.cast()) };
        env.new_global_ref(&object).map(|kept| Some(Arc::new(kept)))
    })
    .resolve::<LogErrorAndDefault>()
}

pub(super) extern "system" fn native_result(
    env: *mut JNIEnv,
    _class: jclass,
    code: jint,
    result: jint,
    data: jobject,
) {
    if let Some(reply) = take(code) {
        // SAFETY: JNI passes this thread's environment and a live reference.
        let data = unsafe { keep(env, data) };
        reply.send(Ok(ActivityResult { code: result, data }));
    }
}

/// The activity that waited was closed for good.
pub(super) extern "system" fn native_abandoned(_env: *mut JNIEnv, _class: jclass, code: jint) {
    // Dropped, the reply says that the application stopped.
    drop(take(code));
}

pub(super) extern "system" fn native_intent(env: *mut JNIEnv, _class: jclass, intent: jobject) {
    // SAFETY: JNI passes this thread's environment and a live reference.
    if let Some(intent) = unsafe { keep(env, intent) } {
        INTENTS.send(&intent);
        super::links::follow(&intent);
        super::notifications::follow(&intent);
    }
}
