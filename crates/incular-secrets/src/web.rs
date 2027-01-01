//! IndexedDB, encrypted with a key that no script can read. Browsers have no
//! keychain for pages.

use crate::{SecretCapabilities, SecretRequest, Secrets, platform_error, queue};
use incular_platform::{CapabilitySupport, device::DeviceError};
use js_sys::Uint8Array;
use wasm_bindgen::{JsCast as _, JsValue, prelude::wasm_bindgen};
use wasm_bindgen_futures::spawn_local;

pub(crate) fn capabilities() -> SecretCapabilities {
    SecretCapabilities {
        store: CapabilitySupport::from_supported(is_available()),
        system_store: CapabilitySupport::Unsupported,
    }
}

#[wasm_bindgen(module = "/src/secrets.js")]
extern "C" {
    #[wasm_bindgen(js_name = isAvailable)]
    fn is_available() -> bool;
    #[wasm_bindgen(catch, js_name = get)]
    async fn read(database: &str, key: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_name = set)]
    async fn write(database: &str, key: &str, value: &[u8]) -> Result<(), JsValue>;
    #[wasm_bindgen(catch, js_name = remove)]
    async fn delete(database: &str, key: &str) -> Result<(), JsValue>;
    #[wasm_bindgen(catch, js_name = clear)]
    async fn delete_all(database: &str) -> Result<(), JsValue>;
}

pub(crate) fn answer(request: SecretRequest) {
    // Browsers encrypt only over HTTPS and on localhost.
    if !is_available() {
        request.fail(DeviceError::Unsupported);
    } else if let Some(turn) = queue::push(request) {
        spawn_local(turn.answer());
    }
}

fn database(store: &Secrets) -> String {
    format!("incular-secrets/{}/{}", store.id(), store.name())
}

pub(crate) async fn get(store: &Secrets, key: &str) -> Result<Option<Vec<u8>>, DeviceError> {
    let value = read(&database(store), key).await.map_err(browser_error)?;
    Ok(value.dyn_ref::<Uint8Array>().map(Uint8Array::to_vec))
}

pub(crate) async fn set(store: &Secrets, key: &str, value: &[u8]) -> Result<(), DeviceError> {
    write(&database(store), key, value)
        .await
        .map_err(browser_error)
}

pub(crate) async fn remove(store: &Secrets, key: &str) -> Result<(), DeviceError> {
    delete(&database(store), key).await.map_err(browser_error)
}

pub(crate) async fn clear(store: &Secrets) -> Result<(), DeviceError> {
    delete_all(&database(store)).await.map_err(browser_error)
}

fn browser_error(error: JsValue) -> DeviceError {
    let text = |property: &str| {
        js_sys::Reflect::get(&error, &property.into())
            .ok()
            .and_then(|value| value.as_string())
            .unwrap_or_default()
    };
    match text("name").as_str() {
        // The user or a private window forbids the page to save anything.
        "SecurityError" | "InvalidStateError" => DeviceError::Unavailable,
        name => platform_error(0, format!("{name}: {}", text("message"))),
    }
}
