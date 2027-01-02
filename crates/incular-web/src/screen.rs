//! Keeps the screen on while the page shows, through `screen.js`.

use incular_platform::{
    CapabilitySupport,
    device::DeviceError,
    screen::{Capabilities, install_host},
};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[wasm_bindgen(module = "/src/screen.js")]
extern "C" {
    fn can_keep_on() -> bool;

    #[wasm_bindgen(catch)]
    async fn keep_on() -> Result<(), JsValue>;

    fn let_go();
}

pub(crate) fn install() {
    // Browsers have it only for pages that come over HTTPS or from localhost.
    let is_offered = can_keep_on();
    install_host(
        Capabilities::new(CapabilitySupport::from_supported(is_offered)),
        move |reply| {
            if !is_offered {
                return reply.send(Err(DeviceError::Unsupported));
            }
            spawn_local(async move {
                reply.send(keep_on().await.map_err(|_| DeviceError::Unavailable));
            });
        },
        let_go,
    );
}
