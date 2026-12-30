//! Shows notifications through Kotlin's `Notifications`, which can also do it
//! while the app does not run, and hears of the ones the user taps.

use super::with_shell;
use crate::native::{application_context, with_env};
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceReply, post_to_ui_thread},
    notifications::{
        Capabilities, Notification, NotificationHost, Response, deliver, install_host,
        install_opener,
    },
    permissions::Permission,
};
use jni::{
    jni_sig, jni_str,
    objects::{JObject, JString},
};

pub(super) fn install() {
    install_host(Capabilities::new(CapabilitySupport::Supported), Host);
    // The activity is in front already.
    install_opener(|link| {
        if link.is_some() {
            post_to_ui_thread(|| {
                with_shell(|shell| shell.engine.open_links(link));
            });
        }
    });
}

struct Host;

impl NotificationHost for Host {
    fn show(&self, notification: Notification, reply: DeviceReply<()>) {
        let shown = serde_json::to_string(&notification)
            .map_err(|error| DeviceError::Platform {
                code: 0,
                message: error.to_string(),
            })
            .and_then(|json| {
                with_env(|env| {
                    let class = env.load_class(jni_str!("dev.incular.Notifications"))?;
                    let context = application_context(env);
                    let json = env.new_string(&json)?;
                    env.call_static_method(
                        class,
                        jni_str!("show"),
                        jni_sig!("(Landroid/content/Context;Ljava/lang/String;)Z"),
                        &[(&context).into(), (&json).into()],
                    )?
                    .z()
                })
            });
        reply.send(match shown {
            Ok(true) => Ok(()),
            Ok(false) => Err(DeviceError::NotDeclared {
                permission: Permission::Notifications,
                add: "`notifications = {}` under [permissions] in Incular.toml",
            }),
            Err(error) => Err(error),
        });
    }

    fn cancel(&self, id: Option<String>, reply: DeviceReply<()>) {
        reply.send(with_env(|env| {
            let class = env.load_class(jni_str!("dev.incular.Notifications"))?;
            let context = application_context(env);
            let id = match id {
                Some(id) => env.new_string(id)?.into(),
                None => JObject::null(),
            };
            env.call_static_method(
                class,
                jni_str!("cancel"),
                jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
                &[(&context).into(), (&id).into()],
            )?
            .v()
        }));
    }
}

/// Reports the notification that sent `intent`, if one did.
pub(super) fn follow(intent: &JObject<'_>) {
    let response = with_env(|env| {
        let class = env.load_class(jni_str!("dev.incular.Notifications"))?;
        let context = application_context(env);
        let response = env
            .call_static_method(
                class,
                jni_str!("response"),
                jni_sig!("(Landroid/content/Context;Landroid/content/Intent;)Ljava/lang/String;"),
                &[(&context).into(), intent.into()],
            )?
            .l()?;
        if response.is_null() {
            return Ok(None);
        }
        env.cast_local::<JString>(response)?
            .try_to_string(env)
            .map(Some)
    });
    if let Some(response) = response
        .ok()
        .flatten()
        .as_deref()
        .and_then(Response::from_json)
    {
        deliver(&response);
    }
}
