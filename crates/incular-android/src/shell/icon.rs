//! The shortcuts of the app's icon. Kotlin's `IconShortcuts` talks to Android.

use super::java;
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, post_to_ui_thread},
    icon_shortcuts::{Capabilities, Item, install_host},
};
use std::fmt::Write as _;

pub(super) fn install() {
    install_host(
        Capabilities::new(CapabilitySupport::Supported),
        |items, reply| {
            post_to_ui_thread(move || reply.send(set(&items)));
        },
    );
}

fn set(items: &[Item]) -> Result<(), DeviceError> {
    let mut lines = String::new();
    for item in items {
        // Writing to a `String` can't fail.
        let _ = writeln!(lines, "{} {}", item.link, item.title);
    }
    let shown = java::call_bool(
        c"setIconShortcuts",
        c"(Ljava/lang/String;)Z",
        &[java::Arg::Str(&lines)],
    );
    if shown {
        Ok(())
    } else {
        Err(DeviceError::Unavailable)
    }
}
