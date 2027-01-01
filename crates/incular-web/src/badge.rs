//! The number on the icon of a page that is installed as an app.

use crate::permissions::js_error;
use incular_platform::{
    CapabilitySupport,
    badge::{Capabilities, install_host, install_unsupported},
    device::DeviceError,
};
use js_sys::Reflect;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[wasm_bindgen]
extern "C" {
    /// `web-sys` has no badges yet.
    type Navigator;

    #[wasm_bindgen(method, catch, js_name = setAppBadge)]
    async fn set_app_badge(this: &Navigator, number: u32) -> Result<(), JsValue>;
}

fn navigator() -> Option<Navigator> {
    let navigator = JsValue::from(web_sys::window()?.navigator());
    let has_badges = Reflect::has(&navigator, &"setAppBadge".into()).unwrap_or(false);
    has_badges.then(|| navigator.unchecked_into())
}

pub(crate) fn install() {
    if navigator().is_none() {
        return install_unsupported();
    }
    install_host(
        Capabilities::new(CapabilitySupport::Supported),
        |number, reply| {
            spawn_local(async move {
                // 0 takes it away.
                reply.send(match navigator() {
                    Some(navigator) => navigator
                        .set_app_badge(number)
                        .await
                        .map_err(|error| js_error(&error)),
                    None => Err(DeviceError::Unsupported),
                });
            });
        },
    );
}
