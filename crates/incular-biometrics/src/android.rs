//! `dev.incular.biometrics.Biometrics` in Kotlin talks to Android; this calls
//! it on the main thread and gets its answers there.

use crate::{
    BiometricCapabilities, BiometricError, BiometricRequest, BiometricStatus, VerifyOptions,
    VerifyReply, outcome::android_error,
};
use incular_android::native::{activity, start_activity_for_result, with_env};
use incular_platform::{
    CapabilitySupport::Supported,
    device::{DeviceError, post_to_ui_thread, spawn},
    permissions::Permission,
};
use jni::{
    Env, NativeMethod, jni_sig, jni_str, native_method,
    objects::{JClass, JObject, JString, JValue},
    refs::Global,
    sys::{jint, jlong},
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

pub(crate) const CAPABILITIES: BiometricCapabilities = BiometricCapabilities {
    verify: Supported,
    biometrics_only: Supported,
    system_prompt: Supported,
};

thread_local! {
    static CLASS: RefCell<Option<Global<JClass<'static>>>> = const { RefCell::new(None) };
    static OPEN: RefCell<HashMap<jlong, VerifyReply>> = RefCell::default();
    static NEXT: Cell<jlong> = const { Cell::new(0) };
}

/// What `Biometrics.route` answers.
const ROUTE_PROMPT: jint = 0;
const ROUTE_LOCK_SCREEN: jint = 1;
const ROUTE_NOT_ENROLLED: jint = 2;
const ROUTE_UNSUPPORTED: jint = 3;

pub(crate) fn answer(request: BiometricRequest) {
    post_to_ui_thread(move || match request {
        BiometricRequest::Status { reply } => reply.send(status()),
        BiometricRequest::Verify { options, reply } => verify(options, reply),
    });
}

/// Runs `work` with the current activity and the Kotlin class. Main thread.
fn with_class<T>(
    work: impl for<'local> FnOnce(
        &mut Env<'local>,
        &JClass<'static>,
        &JObject<'local>,
    ) -> jni::errors::Result<T>,
) -> Result<T, DeviceError> {
    with_env(|env| {
        let Some(activity) = activity(env)? else {
            return Ok(None);
        };
        let known = CLASS.with_borrow(|class| {
            class
                .as_ref()
                .map(|class| env.new_global_ref(class))
                .transpose()
        })?;
        let class = match known {
            Some(class) => class,
            None => {
                let class = load(env)?;
                let kept = env.new_global_ref(&class)?;
                CLASS.set(Some(kept));
                class
            }
        };
        work(env, &class, &activity).map(Some)
    })?
    .ok_or(DeviceError::Unavailable)
}

#[allow(deprecated, reason = "code that jni's `native_method!` writes")]
fn load(env: &mut Env<'_>) -> jni::errors::Result<Global<JClass<'static>>> {
    const METHODS: [NativeMethod<'static>; 2] = [
        native_method! {
            static fn native_verified(id: jlong),
            fn = native_verified,
        },
        native_method! {
            static fn native_failed(id: jlong, code: jint, message: JString),
            fn = native_failed,
        },
    ];
    let class = env.load_class(jni_str!("dev.incular.biometrics.Biometrics"))?;
    // SAFETY: both are static methods of the class, with these signatures.
    unsafe { env.register_native_methods(&class, &METHODS)? };
    env.new_global_ref(&class)
}

/// Android 9 introduced the permission, which it grants without asking.
fn check_declared(
    env: &mut Env<'_>,
    class: &JClass<'static>,
    activity: &JObject<'_>,
) -> jni::errors::Result<Result<(), DeviceError>> {
    let is_declared = env
        .call_static_method(
            class,
            jni_str!("isDeclared"),
            jni_sig!("(Landroid/content/Context;)Z"),
            &[JValue::Object(activity)],
        )?
        .z()?;
    Ok(if is_declared {
        Ok(())
    } else {
        Err(DeviceError::NotDeclared {
            permission: Permission::Biometrics,
            add: "\"android.permission.USE_BIOMETRIC\" to `permissions` under [android] in \
                  Incular.toml",
        })
    })
}

fn status() -> Result<BiometricStatus, DeviceError> {
    with_class(|env, class, activity| {
        if let Err(error) = check_declared(env, class, activity)? {
            return Ok(Err(error));
        }
        let mut ask = |method| {
            env.call_static_method(
                class,
                method,
                jni_sig!("(Landroid/content/Context;)Z"),
                &[JValue::Object(activity)],
            )?
            .z()
        };
        Ok(Ok(if ask(jni_str!("isEnrolled"))? {
            BiometricStatus::Ready
        } else if ask(jni_str!("hasScreenLock"))? {
            BiometricStatus::ScreenLockOnly
        } else {
            BiometricStatus::NotEnrolled
        }))
    })?
}

fn verify(options: VerifyOptions, reply: VerifyReply) {
    let route = with_class(|env, class, activity| {
        if let Err(error) = check_declared(env, class, activity)? {
            return Ok(Err(error));
        }
        env.call_static_method(
            class,
            jni_str!("route"),
            jni_sig!("(Landroid/content/Context;Z)I"),
            &[
                JValue::Object(activity),
                JValue::Bool(options.is_biometrics_only()),
            ],
        )?
        .i()
        .map(Ok)
    });
    match route.flatten() {
        Ok(ROUTE_PROMPT) => open_prompt(&options, reply),
        Ok(ROUTE_LOCK_SCREEN) => open_lock_screen(options, reply),
        Ok(ROUTE_NOT_ENROLLED) => reply.send(Err(BiometricError::NotEnrolled)),
        Ok(ROUTE_UNSUPPORTED) => reply.send(Err(DeviceError::Unsupported.into())),
        // Never sent.
        Ok(_) => reply.send(Err(DeviceError::Unavailable.into())),
        Err(error) => reply.send(Err(error.into())),
    }
}

fn open_prompt(options: &VerifyOptions, reply: VerifyReply) {
    let id = NEXT.replace(NEXT.get() + 1);
    reply.on_cancel(move || post_to_ui_thread(move || cancel(id)));
    // First, because Android may answer at once.
    OPEN.with_borrow_mut(|open| open.insert(id, reply));
    let opened = with_class(|env, class, activity| {
        let reason = env.new_string(options.reason())?;
        env.call_static_method(
            class,
            jni_str!("open"),
            jni_sig!("(Landroid/app/Activity;JLjava/lang/String;Z)V"),
            &[
                JValue::Object(activity),
                JValue::Long(id),
                JValue::Object(&reason),
                JValue::Bool(options.is_biometrics_only()),
            ],
        )?;
        Ok(())
    });
    if let Err(error) = opened {
        finish(id, Err(error.into()));
    }
}

fn cancel(id: jlong) {
    let cancelled = with_class(|env, class, _activity| {
        env.call_static_method(
            class,
            jni_str!("cancel"),
            jni_sig!("(J)V"),
            &[JValue::Long(id)],
        )?;
        Ok(())
    });
    // Without an activity there is no prompt either.
    if let Err(error) = cancelled {
        finish(id, Err(error.into()));
    }
}

/// Before Android 11 the system's own page asks for the PIN, and takes a
/// fingerprint too.
fn open_lock_screen(options: VerifyOptions, reply: VerifyReply) {
    let closed = start_activity_for_result(move |env, activity| {
        let class = env.load_class(jni_str!("dev.incular.biometrics.Biometrics"))?;
        let reason = env.new_string(options.reason())?;
        env.call_static_method(
            class,
            jni_str!("lockScreen"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;)Landroid/content/Intent;"),
            &[JValue::Object(activity), JValue::Object(&reason)],
        )?
        .l()
    });
    // The future of `spawn` only says when the work ended.
    drop(spawn(async move {
        reply.send(match closed.await {
            Ok(result) if result.is_ok() => Ok(()),
            Ok(_) => Err(BiometricError::Cancelled),
            Err(error) => Err(error.into()),
        });
        Ok(())
    }));
}

fn finish(id: jlong, result: Result<(), BiometricError>) {
    let reply = OPEN.with_borrow_mut(|open| open.remove(&id));
    if let Some(reply) = reply {
        reply.send(result);
    }
}

fn native_verified<'local>(
    _env: &mut Env<'local>,
    _class: JClass<'local>,
    id: jlong,
) -> jni::errors::Result<()> {
    finish(id, Ok(()));
    Ok(())
}

fn native_failed<'local>(
    env: &mut Env<'local>,
    _class: JClass<'local>,
    id: jlong,
    code: jint,
    message: JString<'local>,
) -> jni::errors::Result<()> {
    // The check has failed, whether or not the text can be read.
    let message = message.try_to_string(env).unwrap_or_default();
    finish(id, Err(android_error(code, message)));
    Ok(())
}
