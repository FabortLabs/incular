//! Opens addresses from the page, and reports the page's own.

use incular_platform::{
    CapabilitySupport,
    device::DeviceError,
    links::{self, Capabilities, Url, install_host},
};
use js_sys::Reflect;
use wasm_bindgen::JsValue;

pub(crate) fn install() {
    let supported = CapabilitySupport::Supported;
    install_host(Capabilities::new(supported, supported), |url, reply| {
        reply.send(open(&url));
    });
    let address = web_sys::window().and_then(|window| window.location().href().ok());
    if let Some(page) = address.and_then(|address| Url::parse(&address).ok()) {
        // Not to the router, which reads it from the session history.
        links::deliver(&page);
    }
}

fn open(url: &Url) -> Result<(), DeviceError> {
    let window = web_sys::window().ok_or(DeviceError::Unavailable)?;
    // A browser would drop the call without a word.
    if !handles_user(&window) {
        return Err(DeviceError::NeedsUserGesture);
    }
    let opened = if matches!(url.scheme(), "http" | "https") {
        // The other page must not reach this one.
        window
            .open_with_url_and_target_and_features(url.as_str(), "_blank", "noopener")
            .map(drop)
    } else {
        // Another app opens it and the page stays. A new tab would stay empty.
        window.location().assign(url.as_str())
    };
    opened.map_err(|_| DeviceError::Unavailable)
}

/// Whether the user clicked or pressed a key a moment ago. Browsers from before
/// 2023 do not tell and get the benefit of the doubt.
fn handles_user(window: &web_sys::Window) -> bool {
    let get = |object: &JsValue, name: &str| Reflect::get(object, &JsValue::from_str(name));
    get(&window.navigator(), "userActivation")
        .and_then(|activation| get(&activation, "isActive"))
        .ok()
        .and_then(|active| active.as_bool())
        .unwrap_or(true)
}
