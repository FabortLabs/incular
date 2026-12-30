//! Links in the intents that open the app, and the addresses the app opens.

use super::{java, with_shell};
use crate::native::with_env;
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, post_to_ui_thread},
    links::{Capabilities, Url, install_host},
};
use jni::{
    Env, jni_sig, jni_str,
    objects::{JObject, JString},
};

const VIEW: &str = "android.intent.action.VIEW";

pub(super) fn install() {
    let supported = CapabilitySupport::Supported;
    install_host(Capabilities::new(supported, supported), |url, reply| {
        post_to_ui_thread(move || {
            let opened = java::call_bool(
                c"openLink",
                c"(Ljava/lang/String;)Z",
                &[java::Arg::Str(url.as_str())],
            );
            reply.send(if opened {
                Ok(())
            } else {
                Err(DeviceError::Unavailable)
            });
        });
    });
}

/// Follows the address in `intent`, if it is there to view one. Files come the
/// same way and are left out later.
pub(super) fn follow(intent: &JObject<'_>) {
    let address = with_env(|env| {
        let action = text(env, intent, jni_str!("getAction"))?;
        if action.as_deref() == Some(VIEW) {
            text(env, intent, jni_str!("getDataString"))
        } else {
            Ok(None)
        }
    });
    let link = address
        .ok()
        .flatten()
        .and_then(|address| Url::parse(&address).ok());
    if let Some(link) = link {
        with_shell(|shell| shell.engine.open_links([link]));
    }
}

/// What a getter of `object` returns, or `None` for null.
fn text(
    env: &mut Env<'_>,
    object: &JObject<'_>,
    getter: &'static jni::strings::JNIStr,
) -> jni::errors::Result<Option<String>> {
    let value = env
        .call_method(object, getter, jni_sig!("()Ljava/lang/String;"), &[])?
        .l()?;
    if value.is_null() {
        return Ok(None);
    }
    env.cast_local::<JString>(value)?
        .try_to_string(env)
        .map(Some)
}
