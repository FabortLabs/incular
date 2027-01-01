//! `navigator.onLine`, and the kind of the network where the browser tells.

use crate::{
    background::is_online,
    permissions::{get, text},
};
use incular_platform::{
    CapabilitySupport,
    device::DeviceError,
    network::{Capabilities, Kind, Status, install_host, report},
};
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
use web_sys::EventTarget;

pub(crate) fn install() {
    // Browsers based on Chromium have it, on phones and tablets.
    let tells_kind = connection().is_some_and(|connection| text(&connection, "type").is_some());
    install_host(
        Capabilities::new(CapabilitySupport::Supported)
            .kind(CapabilitySupport::from_supported(tells_kind))
            .metered(CapabilitySupport::Unsupported),
        watch,
    );
}

/// The listeners live as long as the page.
fn watch() -> Result<(), DeviceError> {
    let window = web_sys::window().ok_or(DeviceError::Unavailable)?;
    let changed = Closure::<dyn Fn()>::new(|| report(status())).into_js_value();
    let changed = changed.unchecked_ref();
    for event in ["online", "offline"] {
        let _ = window.add_event_listener_with_callback(event, changed);
    }
    if let Some(connection) = connection().and_then(|found| found.dyn_into::<EventTarget>().ok()) {
        let _ = connection.add_event_listener_with_callback("change", changed);
    }
    report(status());
    Ok(())
}

fn status() -> Status {
    if !is_online() {
        return Status::offline();
    }
    let kind = connection().and_then(|connection| text(&connection, "type"));
    let kind = match kind.as_deref() {
        Some("wifi") => Some(Kind::Wifi),
        Some("cellular") => Some(Kind::Mobile),
        Some("ethernet") => Some(Kind::Wired),
        _ => None,
    };
    Status::online(kind, None)
}

fn connection() -> Option<JsValue> {
    get(&web_sys::window()?.navigator(), "connection")
}
