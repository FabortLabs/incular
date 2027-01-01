//! `dev.incular.secrets.Secrets` in Kotlin encrypts with a key that stays in
//! the Android Keystore; this calls it on a background thread.

use crate::{SecretCapabilities, SecretRequest, Secrets, queue};
use incular_android::native::with_env;
use incular_platform::{
    CapabilitySupport::Supported,
    device::{DeviceError, spawn_blocking},
};
use jni::{
    Env, jni_sig, jni_str,
    objects::{JByteArray, JClass, JObject, JString},
};

pub(crate) fn capabilities() -> SecretCapabilities {
    SecretCapabilities {
        store: Supported,
        system_store: Supported,
    }
}

pub(crate) fn answer(request: SecretRequest) {
    if let Some(turn) = queue::push(request) {
        // The future only says when the work ended.
        drop(spawn_blocking(move || {
            turn.answer();
            Ok(())
        }));
    }
}

/// Runs `work` with the Kotlin class, the application context and the store's
/// directory.
fn with_class<T>(
    store: &Secrets,
    work: impl for<'local> FnOnce(
        &mut Env<'local>,
        &JClass<'local>,
        &JObject<'local>,
        &JString<'local>,
    ) -> jni::errors::Result<T>,
) -> Result<T, DeviceError> {
    with_env(|env| {
        let context = ndk_context::android_context().context();
        // SAFETY: the shell published a global reference to the application
        // context there, which it never deletes. `JObject` does not either.
        let context = unsafe { JObject::from_raw(env, context.cast()) };
        let class = env.load_class(jni_str!("dev.incular.secrets.Secrets"))?;
        let directory = env.new_string(format!("{}/{}", store.id(), store.name()))?;
        work(env, &class, &context, &directory)
    })
}

pub(crate) fn get(store: &Secrets, key: &str) -> Result<Option<Vec<u8>>, DeviceError> {
    with_class(store, |env, class, context, directory| {
        let key = env.new_string(key)?;
        let value = env
            .call_static_method(
                class,
                jni_str!("get"),
                jni_sig!("(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)[B"),
                &[context.into(), directory.into(), (&key).into()],
            )?
            .l()?;
        if value.is_null() {
            return Ok(None);
        }
        let value = env.cast_local::<JByteArray>(value)?;
        env.convert_byte_array(&value).map(Some)
    })
}

pub(crate) fn set(store: &Secrets, key: &str, value: &[u8]) -> Result<(), DeviceError> {
    with_class(store, |env, class, context, directory| {
        let key = env.new_string(key)?;
        let value = env.byte_array_from_slice(value)?;
        env.call_static_method(
            class,
            jni_str!("set"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;[B)V"),
            &[
                context.into(),
                directory.into(),
                (&key).into(),
                (&value).into(),
            ],
        )?;
        Ok(())
    })
}

pub(crate) fn remove(store: &Secrets, key: &str) -> Result<(), DeviceError> {
    with_class(store, |env, class, context, directory| {
        let key = env.new_string(key)?;
        env.call_static_method(
            class,
            jni_str!("remove"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V"),
            &[context.into(), directory.into(), (&key).into()],
        )?;
        Ok(())
    })
}

pub(crate) fn clear(store: &Secrets) -> Result<(), DeviceError> {
    with_class(store, |env, class, context, directory| {
        env.call_static_method(
            class,
            jni_str!("clear"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
            &[context.into(), directory.into()],
        )?;
        Ok(())
    })
}
