//! The network that Android has the app use. `dev.incular.NetworkWatcher` in
//! Kotlin listens.

use crate::native::{application_context, with_env};
use incular_platform::{
    CapabilitySupport,
    device::DeviceError,
    network::{Capabilities, Kind, Status, install_host, report},
};
use jni::{jni_sig, jni_str, objects::JValue};
use jni_sys::{JNIEnv, jboolean, jclass, jint};

pub(super) fn install() {
    install_host(Capabilities::new(CapabilitySupport::Supported), watch);
}

fn watch() -> Result<(), DeviceError> {
    let watches = with_env(|env| {
        let class = env.load_class(jni_str!("dev.incular.NetworkWatcher"))?;
        let context = application_context(env);
        env.call_static_method(
            class,
            jni_str!("watch"),
            jni_sig!("(Landroid/content/Context;)Z"),
            &[JValue::Object(&context)],
        )?
        .z()
    })?;
    if watches {
        Ok(())
    } else {
        Err(DeviceError::Unavailable)
    }
}

pub(super) extern "system" fn native_changed(
    _env: *mut JNIEnv,
    _class: jclass,
    is_online: jboolean,
    kind: jint,
    is_metered: jboolean,
) {
    report(if is_online != 0 {
        Status::online(self::kind(kind), Some(is_metered != 0))
    } else {
        Status::offline()
    });
}

/// By the numbers of `NetworkWatcher`.
fn kind(number: jint) -> Option<Kind> {
    match number {
        1 => Some(Kind::Wifi),
        2 => Some(Kind::Wired),
        3 => Some(Kind::Mobile),
        _ => None,
    }
}
