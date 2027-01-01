//! Android's share sheet. `dev.incular.ShareSheet` in Kotlin opens it.

use crate::native::{on_activity, with_env};
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, spawn, spawn_blocking},
    share::{Capabilities, Content, Outcome, install_host},
};
use jni::{
    Env, jni_sig, jni_str,
    objects::{JObject, JString, JValue},
};
use std::path::PathBuf;

pub(super) fn install() {
    let supported = CapabilitySupport::Supported;
    install_host(Capabilities::new(supported, supported), |content, reply| {
        drop(spawn(async move {
            reply.send(send(content).await);
            Ok(())
        }));
    });
}

async fn send(content: Content) -> Result<Outcome, DeviceError> {
    let (content, paths) = spawn_blocking(move || {
        let paths = if content.files.is_empty() {
            Vec::new()
        } else {
            content.paths_in(&with_env(folder)?)?
        };
        Ok((content, paths))
    })
    .await?;
    on_activity(move |env, activity| open(env, activity, &content, &paths)).await?;
    Ok(Outcome::Unknown)
}

/// For files that have no path yet.
fn folder(env: &mut Env<'_>) -> jni::errors::Result<PathBuf> {
    let context = crate::native::application_context(env);
    let class = env.load_class(jni_str!("dev.incular.ShareSheet"))?;
    let path = env
        .call_static_method(
            class,
            jni_str!("folder"),
            jni_sig!("(Landroid/content/Context;)Ljava/lang/String;"),
            &[JValue::Object(&context)],
        )?
        .l()?;
    env.cast_local::<JString>(path)?
        .try_to_string(env)
        .map(PathBuf::from)
}

fn open(
    env: &mut Env<'_>,
    activity: &JObject<'_>,
    content: &Content,
    paths: &[PathBuf],
) -> jni::errors::Result<()> {
    let class = env.load_class(jni_str!("dev.incular.ShareSheet"))?;
    let title = string(env, content.title.as_deref())?;
    let text = string(env, content.text_with_link().as_deref())?;
    let files = env.new_object_type_array::<JString>(paths.len(), JString::null())?;
    for (index, path) in paths.iter().enumerate() {
        let path = env.new_string(path.to_string_lossy())?;
        files.set_element(env, index, &path)?;
    }
    env.call_static_method(
        class,
        jni_str!("open"),
        jni_sig!(
            "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;)V"
        ),
        &[
            JValue::Object(activity),
            JValue::Object(&title),
            JValue::Object(&text),
            JValue::Object(&files),
        ],
    )?;
    Ok(())
}

fn string<'local>(
    env: &mut Env<'local>,
    text: Option<&str>,
) -> jni::errors::Result<JObject<'local>> {
    Ok(match text {
        Some(text) => env.new_string(text)?.into(),
        None => JObject::null(),
    })
}
