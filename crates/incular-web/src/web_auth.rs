//! Same-origin browser popup return. No opener access by the provider.
use incular_platform::{
    device::{DeviceError, sleep},
    links::Url,
    web_auth::{self, Outcome, Session, TIMEOUT},
};
use js_sys::Reflect;
use std::time::Duration;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::spawn_local;

pub(crate) fn install() {
    web_auth::install_host(open);
}

fn open(session: Session) {
    if session.is_finished() {
        return;
    }
    let Some(window) = web_sys::window() else {
        session.finish(Err(DeviceError::Unavailable));
        return;
    };
    let redirect = session.request().redirect();
    let origin = window.location().origin().ok();
    if !matches!(redirect.scheme(), "http" | "https")
        || origin.as_deref() != Some(redirect.origin().ascii_serialization().as_str())
    {
        session.finish(Err(DeviceError::Unsupported));
        return;
    }
    let active = Reflect::get(&window.navigator(), &JsValue::from_str("userActivation"))
        .and_then(|activation| Reflect::get(&activation, &JsValue::from_str("isActive")))
        .ok()
        .and_then(|active| active.as_bool())
        .unwrap_or(true);
    if !active {
        session.finish(Err(DeviceError::NeedsUserGesture));
        return;
    }
    // Keep a WindowProxy for observing the callback, but remove the other
    // page's opener before navigating away from the initial empty page.
    let Ok(Some(popup)) = window.open_with_url_and_target_and_features(
        "about:blank",
        "_blank",
        "popup,width=520,height=720",
    ) else {
        session.finish(Err(DeviceError::NeedsUserGesture));
        return;
    };
    if Reflect::set(&popup, &JsValue::from_str("opener"), &JsValue::NULL) != Ok(true)
        || popup
            .location()
            .replace(session.request().url().as_str())
            .is_err()
    {
        let _ = popup.close();
        session.finish(Err(DeviceError::Unavailable));
        return;
    }
    spawn_local(async move {
        let start = incular_core::time::Instant::now();
        while !session.is_finished() && start.elapsed() < TIMEOUT {
            if popup.closed().unwrap_or(true) {
                break;
            }
            // Cross-origin pages throw; the actual same-origin callback can
            // be read without ever sending a credential via postMessage.
            if let Ok(address) = popup.location().href()
                && Url::parse(&address).ok().is_some_and(|url| {
                    url.origin().ascii_serialization() == origin.as_deref().unwrap_or_default()
                })
                && session.redirect(&address)
            {
                break;
            }
            if sleep(Duration::from_millis(100)).await.is_err() {
                break;
            }
        }
        let _ = popup.close();
        session.finish(Ok(Outcome::Cancelled));
    });
}
